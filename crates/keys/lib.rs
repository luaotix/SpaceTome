//! Native output and editor interaction shared with the isolated test workers.
pub mod output;
pub mod pairs;

use space_core::aggregate::Moment;

pub fn now() -> Moment {
    let (date, hour, ms) = space_platform::local_time();
    Moment { date, hour, ms }
}

pub fn local_offset() -> String {
    chrono::Local::now().format("%:z").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use space_core::{
        aggregate::{Physical, Totals},
        engine::Engine,
    };
    /// Synthetic replay including both sides, modifier labels, every catalogue
    /// entry, hourly buckets and periodic drain. No hooks or external output.
    #[test]
    #[ignore = "release performance suite"]
    fn profile_decisions() {
        use space_core::bindings::BINDINGS;
        use std::{hint::black_box, time::Instant};
        let mut engine = Engine::for_split(Default::default());
        let mut counter = Totals::new("0123456789abcdef0123456789abcdef".into(), local_offset);
        let mut timings = Vec::with_capacity(500000);
        let mut flushed = 0;
        let mut expected = 0;
        let mut tick = 0u64;
        for i in 0..2048 {
            let prefix = if i % 2 == 0 { 32 } else { 124 };
            for binding in BINDINGS.iter().filter(|b| b.vk != 0) {
                let keys = [prefix, binding.leader, binding.vk];
                for (vk, down) in keys
                    .into_iter()
                    .map(|k| (k, true))
                    .chain(keys.into_iter().rev().map(|k| (k, false)))
                {
                    if vk == 0 {
                        continue;
                    }
                    let sample = Instant::now();
                    let mut t = now();
                    tick += 4;
                    t.ms = tick;
                    counter.edge(
                        t,
                        "fixture",
                        &engine,
                        Physical {
                            vk,
                            scan: 0,
                            extended: false,
                        },
                        down,
                    );
                    black_box(engine.edge(vk, down));
                    if let Some(g) = engine.gesture {
                        counter.action(t, g);
                    }
                    let ns = sample.elapsed().as_nanos();
                    if i >= 48 {
                        timings.push(ns);
                    }
                    expected += i64::from(down);
                }
            }
            for (vk, down) in [(162, true), (67, true), (67, false), (162, false)] {
                let t = Moment { ms: tick, ..now() };
                counter.edge(
                    t,
                    "second",
                    &engine,
                    Physical {
                        vk,
                        scan: 0,
                        extended: false,
                    },
                    down,
                );
                black_box(engine.edge(vk, down));
                expected += i64::from(down);
            }
            if i % 5 == 4 || i == 2047 {
                for batch in counter.drain() {
                    flushed += batch.hour_keys.iter().sum::<i64>();
                    black_box(batch);
                }
            }
        }
        assert_eq!(flushed, expected);
        timings.sort_unstable();
        let percentile = |n: usize| timings[(timings.len() - 1) * n / 100];
        println!(
            "input decision + daily aggregate events={} p50={}ns p95={}ns p99={}ns max={}ns",
            timings.len(),
            percentile(50),
            percentile(95),
            percentile(99),
            timings.last().unwrap()
        );
        assert!(percentile(99) < 1_000_000);
    }
}

#[cfg(test)]
space_core::mark_edition!();
