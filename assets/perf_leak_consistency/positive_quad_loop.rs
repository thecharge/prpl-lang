// Positive fixture: quadratic hot calls inside a loop.
pub fn scan_sessions(keys: &[String], active: &[String]) -> usize {
    let mut hits = 0usize;
    for key in keys {
        let snapshot = active.to_vec();
        if snapshot.contains(key) {
            hits += 1;
        }
    }
    hits
}
