//! The preview owns a bounded receiver. Closing it cancels decoding and
//! wakes a producer blocked on a full queue, without joining on the UI thread.
use super::*;
use image::{
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::LoopCount,
    AnimationDecoder, ImageDecoder, ImageFormat, Limits,
};
use std::{
    io::Cursor,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc, Mutex,
    },
    time::Duration,
};

const CACHE: usize = 64 * 1024 * 1024;
const PREFETCH: usize = 3;
// At most a still, the active frame and its transparent composite remain
// on the UI side. Include the source-sized working frame when deciding
// whether to start an animation. Leave a full-size still available on error.
const DISPLAY_COPIES: usize = 3;
fn fits_cache(w: u32, h: u32) -> bool {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return false;
    }
    let source = w as usize * h as usize * 4;
    let preview = w.min(1600) as usize * h.min(1200) as usize * 4;
    source + (PREFETCH + DISPLAY_COPIES) * preview <= CACHE
}
// At most one decoder and one replaceable request, including during a
// burst of hover changes while a previous large frame is still decoding.
struct Request {
    owner: HWND,
    bytes: Arc<Vec<u8>>,
    stop: Arc<AtomicBool>,
    tx: mpsc::SyncSender<Update>,
}
struct Decoder {
    running: bool,
    pending: Option<Request>,
}
static DECODER: Mutex<Decoder> = Mutex::new(Decoder {
    running: false,
    pending: None,
});

impl Decoder {
    fn submit(request: Request) -> bool {
        let mut state = DECODER.lock().unwrap_or_else(|e| e.into_inner());
        state.pending = Some(request);
        if !state.running {
            state.running = std::thread::Builder::new()
                .name("clip-preview".into())
                .spawn(Self::run)
                .is_ok();
            if !state.running {
                state.pending = None;
            }
        }
        state.running
    }
    fn run() {
        loop {
            let request = {
                let mut state = DECODER.lock().unwrap_or_else(|e| e.into_inner());
                let Some(pending) = state.pending.take() else {
                    state.running = false;
                    return;
                };
                pending
            };
            let Request {
                owner,
                bytes,
                stop,
                tx,
            } = request;
            let post = |update| {
                tx.send(update).is_ok()
                    && unsafe { PostMessageW(owner, window::FRAME_READY, 0, 0) != 0 }
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                render(&bytes, &stop, &post)
            }));
            if !matches!(result, Ok(Some(()))) && !stop.load(Ordering::Acquire) {
                post(Update::Limited);
            }
        }
    }
}

enum Update {
    Next(Pixels, Duration),
    Finished,
    Limited,
}

struct Stream {
    frames: Receiver<Update>,
    cancelled: Arc<AtomicBool>,
    due: Option<Instant>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn frames(bytes: &[u8]) -> Option<(Option<u32>, image::Frames<'_>)> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let cursor = Cursor::new(bytes);
    let f = crate::clip::original::sniff(bytes)?.format;
    macro_rules! open {
        ($decoder:expr) => {{
            let mut decoder = $decoder;
            let (w, h) = decoder.dimensions();
            if !fits_cache(w, h) || u64::from(w) * u64::from(h) > MAX_PIXELS {
                return None;
            }
            decoder.set_limits(limits).ok()?;
            decoder
        }};
    }
    fn count(n: LoopCount) -> Option<u32> {
        match n {
            LoopCount::Infinite => None,
            LoopCount::Finite(n) => Some(n.get()),
        }
    }
    match f {
        ImageFormat::Gif => {
            let decoder = open!(GifDecoder::new(cursor).ok()?);
            // GIF counts additional repeats. Missing loop extension plays once.
            let repeat = crate::clip::original::gif_plays(bytes);
            Some((repeat, decoder.into_frames()))
        }
        ImageFormat::WebP => {
            let decoder = open!(WebPDecoder::new(cursor).ok()?);
            Some((count(decoder.loop_count()), decoder.into_frames()))
        }
        ImageFormat::Png => {
            let decoder = open!(PngDecoder::new(cursor).ok()?).apng().ok()?;
            Some((count(decoder.loop_count()), decoder.into_frames()))
        }
        _ => None,
    }
}

fn render(bytes: &[u8], stop: &AtomicBool, mut send: impl FnMut(Update) -> bool) -> Option<()> {
    let mut pass = 0u32;
    while !stop.load(Ordering::Acquire) {
        let (plays, mut frames) = frames(bytes)?;
        let mut shown = false;
        loop {
            if stop.load(Ordering::Acquire) {
                return Some(());
            }
            let Some(next) = frames.next() else { break };
            let frame = next.ok()?;
            if stop.load(Ordering::Acquire) {
                return Some(());
            }
            let delay = Duration::from(frame.delay());
            let delay = if delay.is_zero() {
                Duration::from_millis(100)
            } else {
                delay
            };
            let pixels = Pixels::resize(
                image::DynamicImage::ImageRgba8(frame.into_buffer()),
                1600,
                1200,
            );
            // A decoder cannot grow the total prefetch/display cache even
            // if its output dimensions disagree with its header.
            if pixels.bgra.len() > CACHE / (PREFETCH + DISPLAY_COPIES) {
                return None;
            }
            if stop.load(Ordering::Acquire) || !send(Update::Next(pixels, delay)) {
                return Some(());
            }
            shown = true;
        }
        if !shown {
            return None;
        }
        pass = pass.saturating_add(1);
        if plays.is_some_and(|n| pass >= n) {
            send(Update::Finished);
            break;
        }
    }
    Some(())
}

#[derive(Default)]
pub(in crate::clip::ui) struct Playback {
    pub source: Option<Arc<Vec<u8>>>,
    stream: Option<Stream>,
    pub frame: Option<Pixels>,
    pub limited: bool,
    finished: bool,
}
impl Playback {
    pub(super) fn stop(&mut self, owner: HWND) {
        unsafe {
            KillTimer(owner, window::ANIMATION);
        }
        self.stream = None;
        self.frame = None;
        self.finished = false;
    }
    pub(super) fn start(&mut self, owner: HWND) {
        if self.stream.is_some() || self.limited || self.finished {
            return;
        }
        let Some(bytes) = self.source.clone() else {
            return;
        };
        // Two queued frames plus the one being produced.
        let (tx, frames) = mpsc::sync_channel(PREFETCH - 1);
        let cancelled = Arc::new(AtomicBool::new(false));
        if Decoder::submit(Request {
            owner,
            bytes,
            stop: cancelled.clone(),
            tx,
        }) {
            self.stream = Some(Stream {
                frames,
                cancelled,
                due: None,
            });
        } else {
            self.limited = true;
        }
    }
    pub(in crate::clip::ui) fn running(&self) -> bool {
        self.stream.is_some()
    }
}

impl State {
    pub(in crate::clip::ui) fn frame_ready(&mut self, tick: bool) {
        let owner = self.hwnd();
        if tick {
            unsafe {
                KillTimer(owner, window::ANIMATION);
            }
        }
        if self.lens.id == 0 || self.lens.plain() || !visible() {
            return;
        }
        let playback = &mut self.lens.playback;
        let Some(stream) = &mut playback.stream else {
            return;
        };
        let now = Instant::now();
        if let Some(due) = stream.due.filter(|d| *d > now) {
            if tick {
                unsafe {
                    SetTimer(
                        owner,
                        window::ANIMATION,
                        (due - now).as_millis().max(1) as u32,
                        None,
                    );
                }
            }
            return;
        }
        if !tick && stream.due.is_some() {
            unsafe {
                KillTimer(owner, window::ANIMATION);
            }
        }
        stream.due = None;
        match stream.frames.try_recv() {
            Ok(Update::Next(pixels, delay)) => {
                playback.frame = Some(pixels);
                let ms = delay.as_millis().clamp(10, 0x7fffffff) as u32;
                if unsafe { SetTimer(owner, window::ANIMATION, ms, None) } != 0 {
                    stream.due = Some(now + Duration::from_millis(ms.into()));
                } else {
                    playback.stop(owner);
                    playback.limited = true;
                }
            }
            Ok(Update::Finished) => {
                playback.stream = None;
                playback.finished = true;
                return;
            }
            Err(TryRecvError::Empty) => return,
            _ => {
                playback.stop(owner);
                playback.limited = true;
            }
        }
        self.lens.paper = None;
        self.present_preview();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delays_transparency_and_loop_counts_come_from_the_original() {
        for (key, cycles) in [
            ("animated.gif", Some(2)),
            ("animated.webp", None),
            ("apng", Some(2)),
        ] {
            let bytes = crate::clip::sample(key);
            assert_eq!(frames(&bytes).unwrap().0, cycles, "{key}");
            let mut events = vec![];
            let mut done = false;
            render(&bytes, &AtomicBool::new(false), |event| {
                match event {
                    Update::Next(p, d) => {
                        assert_eq!(p.bgra[3], 0, "{key}");
                        let color = &p.bgra[(12 * 32 + 16) * 4..][..4];
                        events.push((d.as_millis(), color[0] > color[2]));
                    }
                    Update::Finished => done = true,
                    Update::Limited => panic!(),
                }
                events.len() < 5
            })
            .unwrap();
            assert_eq!(done, cycles.is_some());
            assert_eq!(
                &events[..4],
                &[(120, false), (240, true), (120, false), (240, true)],
                "{key}"
            );
        }
    }
    #[test]
    fn animation_budget_includes_working_frame_and_prefetch() {
        assert!(fits_cache(1920, 1080));
        assert!(fits_cache(2560, 1440));
        assert!(!fits_cache(6000, 4000));
        assert!(!fits_cache(0, 0));
        assert!(!fits_cache(u32::MAX, 1));
        // A GIF logical screen can be much larger than its first image.
        // Reject before allocating the canvas even if the data is tiny.
        let mut gif = crate::clip::sample("animated.gif");
        gif[6..8].copy_from_slice(&6000u16.to_le_bytes());
        gif[8..10].copy_from_slice(&4000u16.to_le_bytes());
        assert!(frames(&gif).is_none());
    }

    #[test]
    fn cancellation_precedes_decode_and_bad_frames_fail_closed() {
        assert!(render(b"broken", &AtomicBool::new(true), |_| panic!()).is_some());
        assert!(render(b"broken", &AtomicBool::new(false), |_| panic!()).is_none());
        let mut data = crate::clip::sample("animated.webp");
        data.truncate(95);
        assert!(render(&data, &AtomicBool::new(false), |_| true).is_none());
    }
}
