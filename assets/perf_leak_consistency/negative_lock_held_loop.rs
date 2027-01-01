// Negative fixture: lock scoped to a short critical section before the loop.
use std::sync::Mutex;

pub struct ScopedWriterPool {
    writer: Mutex<Vec<u64>>,
}

impl ScopedWriterPool {
    pub fn flush_after_unlock(&self) -> usize {
        let count = {
            let guard = self.writer.lock().unwrap();
            guard.len()
        };
        let mut done = 0usize;
        while done < count {
            done += 1;
        }
        done
    }
}
