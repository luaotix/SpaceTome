//! One periodic meter, plus demand and completion notifications. Waking for
//! a sensor must never sample traffic, advance its clock or write history.
use super::*;
use config::SensorPlan;
use hardware::{Reading, Trigger};
use tokio::sync::oneshot;

const DASHBOARD: Duration = Duration::from_secs(6);
const FIRST_REPLY: Duration = Duration::from_millis(600);

impl State {
    pub(super) fn sensor_plan(&self, now: Instant) -> SensorPlan {
        self.settings.sensor_plan(
            !self.hidden,
            self.dashboard_until.is_some_and(|end| now < end),
        )
    }

    pub(super) fn demand_changed(&mut self, previous: SensorPlan, interval_changed: bool) {
        let plan = self.sensor_plan(Instant::now());
        if previous != plan || interval_changed {
            self.live.sensors.retain(plan);
            if let Some(thread) = &self.sampler {
                thread.unpark();
            }
        }
    }

    // A renewal extends the existing deadline without waking the sampler.
    // Only additional channels need a first reply. The caller can wait for
    // that result independently of the serial settings commands.
    pub(super) fn open_dashboard(&mut self, now: Instant) -> Option<oneshot::Receiver<()>> {
        let before = self.sensor_plan(now);
        self.dashboard_until = Some(now + DASHBOARD);
        if self.sensor_plan(now) == before {
            return None;
        }
        let sampler = self.sampler.as_ref()?;
        let (tx, rx) = oneshot::channel();
        self.dashboard_ready = Some(tx);
        sampler.unpark();
        Some(rx)
    }

    pub(super) fn expire(&mut self, now: Instant) {
        if self.dashboard_until.is_some_and(|end| now >= end) {
            self.dashboard_until = None;
            self.dashboard_ready = None;
            self.live.sensors.retain(self.sensor_plan(now));
        }
    }

    fn publish(&mut self, now: Instant, mut reading: Reading, meter_due: bool) {
        let wanted = self.sensor_plan(now);
        reading.values.retain(wanted);
        let previous = std::mem::replace(&mut self.live.sensors, reading.values);
        if !meter_due && !self.hidden {
            let shown = self.settings.taskbar_sensors();
            let current = &self.live.sensors;
            if (shown.cpu && current.cpu != previous.cpu)
                || (shown.gpu && current.gpu != previous.gpu)
                || (shown.load && current.load != previous.load)
                || (shown.disk && current.disk != previous.disk)
            {
                self.changed();
            }
        }
        if reading.measured == wanted {
            if let Some(tx) = self.dashboard_ready.take() {
                let _ = tx.send(());
            }
        }
    }
}

pub(super) async fn wait_first(ready: oneshot::Receiver<()>) {
    // A slow or missing driver cannot hold up even the dashboard indefinitely.
    let _ = tokio::time::timeout(FIRST_REPLY, ready).await;
}

// Each unpark re-evaluates demand and the absolute meter deadline. The
// token also covers a change between unlocking and parking.
pub(super) fn next_sample(
    shared: &Shared,
    control: &Control,
    last: Option<Instant>,
    mut hardware: impl FnMut(Instant, SensorPlan, Trigger) -> Option<Reading>,
) -> (Settings, u64, bool, Instant) {
    loop {
        let mut st = shared.lock().unwrap();
        let at = Instant::now();
        st.expire(at);
        let ending = control.0.stop.load(Ordering::Acquire);
        let due = last.map_or(at, |t| {
            t + Duration::from_millis(st.settings.millis() as u64)
        });
        let plan = st.sensor_plan(at);
        let job = (ending || at >= due).then(|| (st.settings.clone(), st.app_epoch, ending, at));
        let trigger = if ending {
            Trigger::Stop
        } else if job.is_some() {
            Trigger::Meter
        } else {
            Trigger::Wake
        };
        let until = st
            .dashboard_until
            .filter(|end| *end < due && st.sensor_plan(*end) != plan)
            .unwrap_or(due);
        drop(st);

        if let Some(reading) = hardware(at, plan, trigger) {
            let mut st = shared.lock().unwrap();
            st.publish(Instant::now(), reading, job.is_some());
        }
        if let Some(job) = job {
            return job;
        }
        std::thread::park_timeout(until.saturating_duration_since(Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use book::Sensors;
    use std::{sync::mpsc, thread};

    fn idle(interval: usize) -> Shared {
        let state = test_state(Book::new(
            book::Seed {
                app_day: Default::default(),
                apps: Default::default(),
                days: Default::default(),
                settings: None,
                notified: None,
            },
            |_| panic!("hardware overview must not write"),
        ));
        {
            let mut st = state.lock().unwrap();
            st.settings.interval = interval;
            st.settings.sensor_history = [false; 3];
            assert_eq!(st.sensor_plan(Instant::now()), SensorPlan::default());
        }
        state
    }

    fn first_read(interval: usize, real: bool) {
        let state = idle(interval);
        let control = Control::default();
        let (parked, start) = mpsc::sync_channel(1);
        let sampler = {
            let shared = state.clone();
            let ctrl = control.clone();
            thread::spawn(move || {
                let mut sensors = hardware::Collector::default();
                shared.lock().unwrap().sampler = Some(thread::current());
                let mut waiting = Some(parked);
                let (_, _, ending, _) =
                    next_sample(&shared, &ctrl, Some(Instant::now()), |at, plan, trigger| {
                        if let Some(tx) = waiting.take() {
                            assert_eq!(plan, SensorPlan::default());
                            tx.send(()).unwrap();
                        }
                        if real {
                            return sensors.update(at, plan, trigger);
                        }
                        assert!(trigger != Trigger::Meter);
                        plan.disk.then_some(Reading {
                            values: Sensors {
                                gpu: Some(43.),
                                ..Default::default()
                            },
                            measured: plan,
                        })
                    });
                assert!(
                    ending,
                    "an overview wake must not start another traffic sample"
                );
            })
        };
        start.recv_timeout(Duration::from_secs(2)).unwrap();
        let start = Instant::now();
        let Response::FirstDashboard(ready) =
            prepare_request(&state, Path::new(""), config::Action::Dashboard).unwrap()
        else {
            panic!("the first dashboard must request a reading");
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(wait_first(ready));
        let took = start.elapsed();
        let snapshot = editor_request(&state, Path::new(""), config::Action::Live).unwrap();
        let completed = state.lock().unwrap().dashboard_ready.is_none();
        let renewed = prepare_request(&state, Path::new(""), config::Action::Dashboard).unwrap();
        control.0.stop.store(true, Ordering::Release);
        sampler.thread().unpark();
        sampler.join().unwrap();
        assert!(matches!(renewed, Response::Now(_)));
        assert!(
            completed,
            "first query has not completed by the reply deadline"
        );
        assert_eq!(
            state.lock().unwrap().stamp,
            0,
            "dashboard-only data invalidated the taskbar"
        );
        if real {
            let available = snapshot.values[4..=7]
                .iter()
                .filter(|v| v.as_str() != "—")
                .count();
            println!("PASS cold dashboard {} ms meter, first answer in {:?}, {available} available readings", state.lock().unwrap().settings.millis(), took);
        } else {
            assert_eq!(snapshot.values[6], "43°");
        }
    }

    #[test]
    fn cold_dashboard_wakes_both_slow_intervals_without_accounting() {
        for interval in [2, 3] {
            first_read(interval, false);
        }
    }

    #[test]
    #[ignore = "manual read-only probe of local hardware, no daily data or windows"]
    fn cold_dashboard_with_real_drivers() {
        for interval in [2, 3] {
            first_read(interval, true);
        }
    }

    #[test]
    fn slow_dashboard_releases_the_reply_without_blocking_settings_or_losing_late_values() {
        let shared = idle(3);
        shared.lock().unwrap().sampler = Some(thread::current());
        let Response::FirstDashboard(ready) =
            prepare_request(&shared, Path::new(""), config::Action::Dashboard).unwrap()
        else {
            panic!("expected a pending reply");
        };
        let concurrent =
            prepare_request(&shared, Path::new(""), config::Action::Display(Some(true))).unwrap();
        assert!(matches!(concurrent, Response::Now(_)));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let start = Instant::now();
        rt.block_on(wait_first(ready));
        assert!(start.elapsed() >= FIRST_REPLY && start.elapsed() < Duration::from_secs(2));
        {
            let mut st = shared.lock().unwrap();
            assert!(st.dashboard_ready.as_ref().unwrap().is_closed());
            let now = Instant::now();
            let measured = st.sensor_plan(now);
            st.publish(
                now,
                Reading {
                    values: Sensors {
                        gpu: Some(49.),
                        ..Default::default()
                    },
                    measured,
                },
                false,
            );
        }
        let snapshot = editor_request(&shared, Path::new(""), config::Action::Live).unwrap();
        assert_eq!(snapshot.values[6], "49°");
    }

    #[test]
    fn expiration_and_plan_races_only_remove_unwanted_channels() {
        let shared = idle(3);
        let mut st = shared.lock().unwrap();
        st.settings.order = vec![5, 7];
        let t = Instant::now();
        st.open_dashboard(t);
        let all = st.sensor_plan(t);
        let values = Sensors {
            cpu: Some(55.),
            gpu: Some(43.),
            load: Some(4.),
            disk: Some(38.),
            disks: vec![0],
        };
        st.publish(
            t,
            Reading {
                values: values.clone(),
                measured: all,
            },
            false,
        );
        let stamp = st.stamp;
        assert_eq!(stamp, 1);
        st.expire(t + DASHBOARD);
        assert_eq!(st.live.sensors.cpu, Some(55.));
        assert_eq!(st.live.sensors.disk, Some(38.));
        assert_eq!(st.live.sensors.disks, [0]);
        assert_eq!(st.live.sensors.gpu, None);
        assert_eq!(st.live.sensors.load, None);
        let mut next = st.settings.clone();
        next.order = vec![5, 4];
        st.apply_settings(next);
        assert!(st.live.sensors.disks.is_empty());
        st.publish(
            t + DASHBOARD,
            Reading {
                values,
                measured: all,
            },
            false,
        );
        assert_eq!(st.live.sensors.cpu, Some(55.));
        assert_eq!(st.live.sensors.load, Some(4.));
        assert_eq!(st.live.sensors.disk, None);
        assert_eq!(st.live.sensors.gpu, None);
        assert!(st.live.sensors.disks.is_empty());
    }
}
