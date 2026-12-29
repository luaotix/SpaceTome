//! SpaceMonitor has no database handle or HTTP listener. Anonymous pipes are
//! inherited only from the supervising SpaceData process.
#![windows_subsystem = "windows"]
use anyhow::{ensure, Context, Result};
use space_monitor_core::book;
use space_monitor_win::{buttons, hardware, process_network};
use std::{
    io::{Read, Write},
    mem::zeroed,
    ptr::null,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use windows_sys::Win32::{
    Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};
mod config;
mod layout;
mod meter;
mod paint;
mod runtime;
use config::Settings;
use layout::Slot;
mod display;
#[cfg(test)]
use display::BAR_RAISED;
use display::{wide, Display};
#[cfg(test)]
use space_platform::interactive;
space_core::mark_edition!();

#[derive(Default)]
struct Flags {
    stop: AtomicBool,
    sampling: AtomicBool,
    saving_failed: AtomicBool,
    settings_ready: AtomicBool,
    apps: Mutex<space_monitor_core::apps::Status>,
}
#[derive(Clone, Default)]
struct Control(Arc<Flags>);
fn call<T: serde::de::DeserializeOwned>(msg: book::Request) -> Result<T> {
    static LINK: Mutex<()> = Mutex::new(());
    let _guard = LINK.lock().unwrap();
    let bytes = serde_json::to_vec(&msg)?;
    let mut output = std::io::stdout().lock();
    output.write_all(&(bytes.len() as u32).to_le_bytes())?;
    output.write_all(&bytes)?;
    output.flush()?;
    let mut input = std::io::stdin().lock();
    let mut size = [0u8; 4];
    input.read_exact(&mut size)?;
    let n = u32::from_le_bytes(size);
    ensure!(n <= 8 * 1024 * 1024);
    let mut data = vec![0; n as usize];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn run() -> Result<()> {
    use space_storage::install::Module;
    let args: Vec<_> = std::env::args().collect();
    ensure!(args.len() == 3 && args[1] == "--daily");
    let exe = std::env::current_exe()?;
    let root = space_storage::install::root_for(&exe).context("未安装")?;
    let parent = Module::SpaceData.checked(root)?;
    let _parent = space_platform::process::Process::running_at(
        args[2].parse()?,
        &parent.to_string_lossy().to_lowercase(),
    )
    .context("SpaceData 未启动")?;
    let profile = space_storage::workspace(exe.parent().unwrap())?;

    let seed: book::Seed = call(book::Request::Start)?;
    let mut book = book::Book::new(seed, |op| {
        let sequence = op.sequence();
        call::<book::SaveAck>(book::Request::Save(op))
            .context("机况写入结果未知")?
            .check(sequence)
    });
    if space_storage::isolated_station() {
        ensure!(std::env::var("SPACE_TEST_MONITOR").as_deref() == Ok("synthetic"));
        let mut sample = config::Live::default();
        sample.sample.ms = 1000;
        sample.sample.speed = Some([11., 22.]);
        sample.sample.delta = [11, 22];
        let traffic = space_monitor_core::apps::Totals::from([(
            "1122334455667788".into(),
            space_monitor_core::apps::Counts {
                name: "Sample".into(),
                relay: false,
                bytes: [7, 13],
            },
        )]);
        book.record_with_apps(chrono::Local::now().naive_local(), &sample, Some(&traffic));
        // The recovery fixture keeps one delivery sequence across all samples.
        if std::env::var("SPACE_TEST_HTTP").as_deref() != Ok("recovery") {
            book::Delivery::default().flush_book(&mut book)?;
        }
    }
    let ctrl = Control::default();
    let state = ctrl.0.clone();
    if space_storage::isolated_station() {
        state.sampling.store(true, Ordering::Release);
    }
    unsafe {
        let _class = Display::register()?;
        runtime::run(ctrl, book, profile)
    }
}
fn main() {
    if run().is_err() {
        std::process::exit(2);
    }
}

// Explicit PE contract for packagers, independent of linker string pooling.
#[used]
#[link_section = ".layout"]
static LAYOUT_DIGEST: [u8; 64] = match space_monitor_win::xaml::LAYOUT_ID {
    Some(id) => *id.as_bytes().first_chunk::<64>().unwrap(),
    None => [0; 64],
};
