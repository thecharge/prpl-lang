//! Independent, isolated cases inside long-running test binaries.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

fn worker_slots(count: usize, host: usize, configured: Option<&str>) -> std::ops::Range<usize> {
    let limit = configured
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(host);
    0..count.min(limit).min(host).min(4)
}

/// Collect results in the input order, even when a later case finishes first.
/// A panicking worker fails the whole test through the scoped join.
pub fn collect<T: Send + Sync>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let host = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let configured = std::env::var(prpl_constants::env::NEXTEST_TEST_THREADS).ok();
    let workers = worker_slots(count, host, configured.as_deref());
    let next = AtomicUsize::new(0);
    let results: Vec<OnceLock<T>> = (0..count).map(|_| OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in workers {
            scope.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    let Some(slot) = results.get(idx) else { break };
                    assert!(slot.set(work(idx)).is_ok(), "duplicate case {idx}");
                }
            });
        }
    });
    results
        .into_iter()
        .map(|slot| slot.into_inner().expect("missing case"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_respect_input_size_host_and_thread_budget() {
        for (count, host, configured, slots) in [
            (0, 8, None, 0),
            (1, 8, Some("3"), 1),
            (20, 2, Some("8"), 2),
            (20, 8, Some("2"), 2),
            (20, 8, Some("0"), 4),
            (20, 8, Some("invalid"), 4),
            (20, 8, None, 4),
        ] {
            assert_eq!(worker_slots(count, host, configured), 0..slots);
        }
    }

    #[test]
    fn exact_order_after_worker_failure() {
        let failed = std::panic::catch_unwind(|| collect(13, |i| assert_ne!(i, 5)));
        assert!(failed.is_err());
        let visits = AtomicUsize::new(0);
        let got = collect(13, |i| {
            visits.fetch_add(1, Ordering::Relaxed);
            i
        });
        assert_eq!(got, (0..13).collect::<Vec<_>>());
        assert_eq!(visits.into_inner(), 13);
        assert!(collect(0, |_| unreachable!()).is_empty());
    }
}
