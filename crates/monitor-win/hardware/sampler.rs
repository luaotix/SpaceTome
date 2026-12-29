//! The regular meter is the only periodic clock. Demand changes and replies
//! wake the consumer separately. Drivers run on their owner thread,
//! with one outstanding request at most. Never queue old sensor readings.
use super::{Probes, SensorPlan, Sensors};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const FAST: Duration = Duration::from_secs(2);
const DISK: Duration = Duration::from_secs(10);
const STALE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    pub at: Instant,
    pub plan: SensorPlan,
    pub disk_due: bool,
}
#[derive(Default)]
struct Schedule {
    plan: SensorPlan,
    next: Option<Instant>,
    disk: Option<Instant>,
}
impl Schedule {
    fn due(&mut self, at: Instant, plan: SensorPlan) -> Option<Request> {
        let disk_due = plan.disk && self.disk.is_none_or(|d| at >= d);
        let fast = plan.cpu || plan.gpu || plan.load;
        // In a mixed plan, fold a due disk check into the next fast read.
        // Jitter or a blocked driver must not cause back-to-back fast reads.
        let due = if fast {
            self.next.is_none_or(|d| at >= d)
        } else {
            disk_due
        };
        if plan == self.plan && !due {
            return None;
        }
        if !plan.disk {
            self.disk = None;
        } else if disk_due {
            self.disk = Some(at + DISK);
        }
        self.plan = plan;
        self.next = fast.then_some(at + FAST);
        Some(Request { at, plan, disk_due })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Meter,
    Wake,
    Stop,
}

#[derive(Default)]
pub struct Reading {
    pub values: Sensors,
    // A completed query can legitimately return no values on this computer.
    pub measured: SensorPlan,
}

struct Worker {
    tx: Option<mpsc::SyncSender<Request>>,
    rx: mpsc::Receiver<(Instant, Sensors)>,
    handle: thread::JoinHandle<()>,
    pending: bool,
    schedule: Schedule,
    latest: Option<(Instant, SensorPlan, Sensors)>,
}

impl Worker {
    fn start() -> std::io::Result<Self> {
        Self::spawn(|| {
            let mut probes = Probes::default();
            move |request| unsafe { probes.measure(request) }
        })
    }
    fn spawn<F: FnMut(Request) -> Sensors>(
        init: impl FnOnce() -> F + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, requests) = mpsc::sync_channel::<Request>(1);
        let (reply, rx) = mpsc::sync_channel(1);
        let owner = thread::current();
        let handle = thread::Builder::new()
            .name("SpaceMonitor-sensors".into())
            .spawn(move || {
                let mut measure = init();
                while let Ok(request) = requests.recv() {
                    let reading = measure(request);
                    if reply.try_send((request.at, reading)).is_err() {
                        break;
                    }
                    owner.unpark();
                }
                // Drop driver handles here before disconnecting the reply channel.
                drop(measure);
                drop(reply);
                owner.unpark(); // A new consumer may already be waiting for ownership.
            })?;
        Ok(Self {
            tx: Some(tx),
            rx,
            handle,
            pending: false,
            schedule: Schedule::default(),
            latest: None,
        })
    }
    fn retired(&self) -> bool {
        if self.tx.is_some() {
            return self.handle.is_finished();
        }
        // Ignore a final answer from the retired generation. The disconnect
        // follows driver teardown and can precede JoinHandle::is_finished.
        loop {
            match self.rx.try_recv() {
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => return true,
            }
        }
    }

    fn read(&mut self, at: Instant, wanted: SensorPlan, trigger: Trigger) -> Option<Reading> {
        let tx = self.tx.as_ref()?;
        let changed = self.schedule.plan != wanted;
        if let Ok((started, values)) = self.rx.try_recv() {
            self.pending = false;
            self.latest = Some((started, self.schedule.plan, values));
        } else if !changed && trigger == Trigger::Wake {
            return None;
        }
        // A slow answer must not become a new periodic clock. Only the meter
        // or a change of demand (possibly while busy) can order another read.
        if !self.pending && trigger != Trigger::Stop && (changed || trigger == Trigger::Meter) {
            if let Some(request) = self.schedule.due(at, wanted) {
                self.pending = tx.try_send(request).is_ok();
            }
        }
        let Some((_, measured, sample)) = self
            .latest
            .as_mut()
            .filter(|(start, _, _)| at.saturating_duration_since(*start) <= STALE)
        else {
            return Some(Reading::default());
        };
        sample.retain(wanted);
        if *measured != wanted {
            // Never label a previously withdrawn channel as freshly probed.
            measured.cpu &= wanted.cpu;
            measured.gpu &= wanted.gpu;
            measured.load &= wanted.load;
            measured.disk &= wanted.disk;
        }
        Some(Reading {
            values: sample.clone(),
            measured: *measured,
        })
    }
}

#[derive(Default)]
pub struct Collector(Option<Worker>);
impl Collector {
    /// Call from the meter thread, which owns the unpark token.
    pub fn update(&mut self, at: Instant, wanted: SensorPlan, trigger: Trigger) -> Option<Reading> {
        if self.0.as_ref().is_some_and(Worker::retired) {
            if let Some(worker) = self.0.take() {
                let _ = worker.handle.join();
            }
        }
        if wanted == SensorPlan::default() {
            if let Some(worker) = &mut self.0 {
                worker.tx.take();
            }
            return None;
        }
        if self.0.is_none() && trigger != Trigger::Stop {
            self.0 = Worker::start().ok();
        }
        // A driver still finishing a previous shutdown owns its handles.
        // Never replace it with a second blocked worker.
        self.0.as_mut()?.read(at, wanted, trigger)
    }
}
impl Drop for Collector {
    fn drop(&mut self) {
        let Some(mut worker) = self.0.take() else {
            return;
        };
        worker.tx.take();
        // Normal exit waits for nvmlShutdown. Bound the wait if an external
        // driver is hung so the journal writer can still finish the handoff.
        let until = Instant::now() + Duration::from_millis(400);
        loop {
            match worker
                .rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = worker.handle.join();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_clock_and_no_background_queries_between_requests() {
        let mut schedule = Schedule::default();
        let plan = SensorPlan {
            cpu: true,
            disk: true,
            ..Default::default()
        };
        let mut fast = 0;
        let mut disk = 0;
        let now = Instant::now();
        for step in 0..120 {
            if let Some(request) = schedule.due(now + Duration::from_millis(step * 500), plan) {
                fast += 1;
                disk += usize::from(request.disk_due);
            }
        }
        assert_eq!((fast, disk), (30, 6));
        let mut schedule = Schedule::default();
        let disk_only = SensorPlan {
            disk: true,
            ..Default::default()
        };
        assert!(schedule.due(now, disk_only).unwrap().disk_due);
        assert!(schedule.due(now + FAST, disk_only).is_none());
        assert!(schedule.due(now + DISK, disk_only).unwrap().disk_due);
    }

    #[test]
    fn a_late_sample_neither_queues_work_nor_keeps_a_stale_value_alive() {
        let now = Instant::now();
        let plan = SensorPlan {
            cpu: true,
            ..Default::default()
        };
        let (entered, seen) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut worker = Worker::spawn(move || {
            move |request| {
                entered.send(request.at).unwrap();
                gate.recv_timeout(FAST).unwrap();
                Sensors::default()
            }
        })
        .unwrap();
        worker.latest = Some((
            now,
            plan,
            Sensors {
                cpu: Some(58.0),
                gpu: Some(42.0),
                ..Default::default()
            },
        ));
        let mut owner = Collector(Some(worker));
        let value = owner
            .update(now + FAST, plan, Trigger::Meter)
            .unwrap()
            .values;
        assert_eq!(value.cpu, Some(58.0));
        assert!(value.gpu.is_none());
        assert_eq!(seen.recv_timeout(FAST).unwrap(), now + FAST);
        for n in 1..=32 {
            assert!(owner
                .update(now + STALE + FAST * n, plan, Trigger::Meter)
                .unwrap()
                .values
                .cpu
                .is_none());
        }
        owner.update(
            now + STALE + FAST * 33,
            SensorPlan::default(),
            Trigger::Meter,
        );
        // Re-enabling before the old owner stops must not create a second worker.
        owner.update(now + STALE + FAST * 34, plan, Trigger::Meter);
        assert!(owner.0.as_ref().unwrap().tx.is_none());
        release.send(()).unwrap();
        drop(owner);
        assert!(matches!(
            seen.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn disk_deadline_cannot_trigger_a_second_quick_read_after_a_delay() {
        let mut clock = Schedule::default();
        let now = Instant::now();
        let plan = SensorPlan {
            cpu: true,
            disk: true,
            ..Default::default()
        };
        assert!(clock.due(now, plan).unwrap().disk_due);
        assert!(
            !clock
                .due(now + Duration::from_secs(9), plan)
                .unwrap()
                .disk_due
        );
        assert!(clock.due(now + DISK, plan).is_none());
        assert!(
            clock
                .due(now + Duration::from_secs(11), plan)
                .unwrap()
                .disk_due
        );
    }

    #[test]
    fn completion_wakes_owner_and_only_a_changed_plan_can_chain_a_request() {
        let (tx, requests) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut worker = Worker::spawn(move || {
            move |request| {
                tx.send(request.plan).unwrap();
                gate.recv_timeout(FAST).unwrap();
                Sensors {
                    cpu: Some(51.),
                    gpu: request.plan.gpu.then_some(41.),
                    ..Default::default()
                }
            }
        })
        .unwrap();
        let t = Instant::now();
        let cpu = SensorPlan {
            cpu: true,
            ..Default::default()
        };
        let both = SensorPlan { gpu: true, ..cpu };
        worker.read(t, cpu, Trigger::Meter);
        assert_eq!(requests.recv_timeout(FAST).unwrap(), cpu);
        worker.read(t, both, Trigger::Wake);
        assert!(requests.try_recv().is_err());

        // Delivery can precede the first park. No meter ticks while either
        // response is in flight, even after a simulated long driver call.
        let collect = |worker: &mut Worker, at, measured| {
            release.send(()).unwrap();
            let end = Instant::now() + FAST;
            loop {
                let wait = end.saturating_duration_since(Instant::now());
                assert!(!wait.is_zero(), "missing completion wake");
                thread::park_timeout(wait);
                assert!(Instant::now() < end, "reply was only noticed on timeout");
                let result = worker.read(at, both, Trigger::Wake);
                if let Some(reading) = result.filter(|r| r.measured == measured) {
                    break reading.values;
                }
            }
        };
        let first = collect(&mut worker, t + FAST, cpu);
        assert_eq!((first.cpu, first.gpu), (Some(51.), None));
        assert_eq!(requests.recv_timeout(FAST).unwrap(), both);
        let complete = collect(&mut worker, t + FAST * 3, both);
        assert_eq!((complete.cpu, complete.gpu), (Some(51.), Some(41.)));
        assert!(!worker.pending);
        assert!(worker.read(t + FAST * 4, both, Trigger::Wake).is_none());
        assert!(requests.try_recv().is_err());
        drop(Collector(Some(worker)));
    }

    #[test]
    fn no_consumers_no_thread_and_shutdown_releases_the_owner() {
        let mut c = Collector::default();
        let at = Instant::now();
        c.update(at, SensorPlan::default(), Trigger::Meter);
        assert!(c.0.is_none());
        let (sent, recv) = mpsc::channel();
        c.0 = Some(
            Worker::spawn(move || {
                move |_| {
                    sent.send(()).unwrap();
                    Sensors::default()
                }
            })
            .unwrap(),
        );
        let plan = SensorPlan {
            cpu: true,
            ..Default::default()
        };
        c.update(at, plan, Trigger::Meter);
        recv.recv_timeout(FAST).unwrap();
        c.update(at, plan, Trigger::Meter);
        c.update(at, SensorPlan::default(), Trigger::Meter);
        assert!(matches!(
            recv.recv_timeout(FAST),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        drop(c);
    }
}
