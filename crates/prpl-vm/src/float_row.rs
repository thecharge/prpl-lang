//! Lossless storage for streamed numeric columns. Keep one bounded dictionary per decoder.
#[cfg(any(test, not(target_arch = "wasm32")))]
use std::collections::BTreeMap;
use std::{ops::Index, sync::Arc};

/// An immutable float sequence. The representation never changes numeric precision.
#[derive(Debug)]
pub struct FloatRow {
    values: Arc<Vec<f64>>,
    codes: Option<Box<[u8]>>,
}

#[cfg(any(test, not(target_arch = "wasm32")))]
#[derive(Default)]
pub(crate) struct Dictionary {
    keys: BTreeMap<u64, u8>,
    values: Arc<Vec<f64>>,
}

#[cfg(any(test, not(target_arch = "wasm32")))]
impl Dictionary {
    pub(crate) fn encode(&mut self, values: Vec<f64>) -> FloatRow {
        // Only try a byte dictionary if even a full dictionary fits within the raw size.
        let capacity = usize::from(u8::MAX) + 1;
        if values.len() * 7 < capacity * size_of::<f64>() {
            return FloatRow::plain(values);
        }
        let mut codes = Vec::with_capacity(values.len());
        for &value in &values {
            let bits = value.to_bits();
            if let Some(code) = self.keys.get(&bits) {
                codes.push(*code);
            } else if let Ok(code) = u8::try_from(self.keys.len()) {
                Arc::make_mut(&mut self.values).push(value);
                self.keys.insert(bits, code);
                codes.push(code);
            } else {
                return FloatRow::plain(values);
            }
        }
        FloatRow {
            values: self.values.clone(),
            codes: Some(codes.into_boxed_slice()),
        }
    }
}

impl FloatRow {
    pub(crate) fn data_capacity(&self) -> usize {
        self.values.capacity() * size_of::<f64>()
            + self.codes.as_ref().map_or(0, |codes| codes.len())
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(crate) fn plain(values: Vec<f64>) -> Self {
        Self {
            values: Arc::new(values),
            codes: None,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.codes
            .as_ref()
            .map_or(self.values.len(), |codes| codes.len())
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &f64> + ExactSizeIterator {
        (0..self.len()).map(|i| &self[i])
    }
}

impl Index<usize> for FloatRow {
    type Output = f64;

    fn index(&self, index: usize) -> &f64 {
        let slot = self
            .codes
            .as_ref()
            .map_or(index, |codes| usize::from(codes[index]));
        let value = &self.values[slot];
        #[cfg(test)]
        tests::READS.with(|count| count.set(count.get() + 1));
        value
    }
}

impl serde::Serialize for FloatRow {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

/// Only weakly index live dictionary rows. Hash matches require bitwise equality.
#[cfg(any(test, not(target_arch = "wasm32")))]
#[derive(Default)]
pub(crate) struct LiveRows {
    rows: std::collections::HashMap<u64, std::sync::Weak<FloatRow>>,
}

#[cfg(any(test, not(target_arch = "wasm32")))]
impl LiveRows {
    pub(crate) fn share(&mut self, row: FloatRow) -> Arc<FloatRow> {
        use std::hash::{BuildHasher, Hasher};
        if row.codes.is_none() {
            return Arc::new(row);
        }
        let mut hash = self.rows.hasher().build_hasher();
        for value in row.iter() {
            hash.write_u64(value.to_bits());
        }
        let key = hash.finish();
        if let Some(old) = self.rows.get(&key).and_then(std::sync::Weak::upgrade)
            && old.len() == row.len()
            && old
                .iter()
                .zip(row.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        {
            return old;
        }
        let row = Arc::new(row);
        let capacity = prpl_constants::memory::STREAM_CHUNK_BYTES
            / size_of::<(u64, std::sync::Weak<FloatRow>)>();
        if self.rows.len() < capacity {
            self.rows.insert(key, Arc::downgrade(&row));
        }
        row
    }

    pub(crate) fn reclaim(&mut self) {
        self.rows.retain(|_, row| row.strong_count() > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        pub(super) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn packed_equality_stops_at_the_first_difference() {
        use crate::Value;
        let row = |values| Value::FloatList(Arc::new(FloatRow::plain(values)));
        let a = row(vec![1.0, 2.0, 3.0]);
        let b = row(vec![4.0, 2.0, 3.0]);
        READS.with(|count| {
            count.set(0);
            assert_ne!(a, row(vec![1.0]));
            assert_eq!(count.get(), 0);
            assert_ne!(a, b);
            assert_eq!(count.get(), 2);
            assert_eq!(a, row(vec![1.0, 2.0, 3.0]));
            assert_eq!(count.get(), 8);
        });
    }

    #[test]
    fn sharing_does_not_extend_a_loan() {
        let mut pool = LiveRows::default();
        let mut dict = Dictionary::default();
        let a = pool.share(dict.encode(vec![-0.0; 512]));
        let b = pool.share(dict.encode(vec![-0.0; 512]));
        let c = pool.share(dict.encode(vec![0.0; 512]));
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &c));
        drop((a, b, c));
        pool.reclaim();
        assert!(pool.rows.is_empty());
    }

    #[test]
    fn rows_keep_exact_bits_after_dictionary_growth_and_fallback() {
        let mut dictionary = Dictionary::default();
        let data = [1.1, -0.0, 0.0, f64::MIN_POSITIVE].repeat(128);
        let row = dictionary.encode(data.clone());
        let next = dictionary.encode(data.clone());
        assert!(row.codes.is_some() && Arc::ptr_eq(&row.values, &next.values));
        let wide = dictionary.encode((0..600).map(f64::from).collect());
        assert!(wide.codes.is_none());
        assert_eq!(wide[599].to_bits(), 599.0_f64.to_bits());
        assert!(
            row.iter()
                .zip(data)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}
