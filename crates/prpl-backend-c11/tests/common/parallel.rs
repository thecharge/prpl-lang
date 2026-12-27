//! Bound concurrent native compiles. Each test case has a private output file.

pub(super) fn run_parallel<F: Fn(usize) + Sync>(len: usize, f: F) {
    let cap = std::env::var("NEXTEST_TEST_THREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get)
        });
    let workers = cap.min(len.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= len {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}
