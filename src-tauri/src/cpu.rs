use std::time::Duration;

/// Pick a worker-thread count from this computer's logical CPU count and current load.
///
/// The upper bound is `std::thread::available_parallelism()` (all logical cores the OS
/// reports for this machine) — there is no fixed cap. Global CPU usage is sampled twice
/// about 120 ms apart; idle machines get all cores, busy machines get proportionally fewer
/// (never less than 1).
pub fn recommend_threads() -> usize {
    let total = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .max(1);
    if total == 1 {
        return 1;
    }
    let mut sys = sysinfo::System::new();
    sys.refresh_cpu_usage();
    std::thread::sleep(Duration::from_millis(120));
    sys.refresh_cpu_usage();
    let load = (sys.global_cpu_usage() / 100.0).clamp(0.0, 1.0) as f64;
    // Idle: all logical cores. 50% load: ~60% of cores. 90% load: ~28% (at least 1).
    let factor = (1.0 - load * 0.8).clamp(0.2, 1.0);
    let threads = (total as f64 * factor).round() as usize;
    threads.clamp(1, total)
}
