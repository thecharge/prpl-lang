// Negative fixture: pre-built O(1) lookup set outside loop.
use std::collections::HashSet;

pub fn scan_sessions_fast(keys: &[String], active: &[String]) -> usize {
    let active_set: HashSet<&str> = active.iter().map(String::as_str).collect();
    let mut hits = 0usize;
    for key in keys {
        if active_set.get(key.as_str()).is_some() {
            hits += 1;
        }
    }
    hits
}
