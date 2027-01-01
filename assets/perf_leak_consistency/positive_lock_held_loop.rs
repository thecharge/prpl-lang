// Positive fixture: mutex guard acquired and held across the entire loop.
use std::sync::Mutex;

pub struct WriterPool {
    writer: Mutex<Vec<u64>>,
}

impl WriterPool {
    pub fn flush_while_locked(&self, limit: usize) -> usize {
        let _guard = self.writer.lock().unwrap();
        let mut done = 0usize;
        while done < limit {
            done += 1;
        }
        done
    }
}
