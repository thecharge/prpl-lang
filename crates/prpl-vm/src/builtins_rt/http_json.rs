//! Decode streamed data directly into VM values. Reject duplicate keys before dispatch.
use crate::value::Value;
use prpl_constants::http::{BAD_REQUEST, CONTAINER_BYTES, TOO_LARGE, VALUE_BYTES};
use prpl_constants::memory::STREAM_CHUNK_BYTES;
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::io::{BufReader, Read};

pub(super) fn read(
    live: &mut crate::float_row::LiveRows,
    input: impl Read,
    chunk: usize,
    length: usize,
    available: u64,
) -> Result<(Value, u64), &'static str> {
    live.reclaim();
    let mut state = Budget {
        live,
        dictionary: crate::float_row::Dictionary::default(),
        remaining: available,
        exhausted: false,
    };
    let mut bounded = Tokens {
        input,
        quoted: false,
        escaped: false,
        size: 0,
    };
    state
        .charge::<serde_json::Error>((chunk + length.min(STREAM_CHUNK_BYTES) + 1) as u64)
        .map_err(|_| TOO_LARGE)?;
    let mut parser =
        serde_json::Deserializer::from_reader(BufReader::with_capacity(chunk, &mut bounded));
    let value = (&mut state)
        .deserialize(&mut parser)
        .and_then(|value| parser.end().map(|()| value))
        .map_err(|_| {
            if state.exhausted || bounded.size > STREAM_CHUNK_BYTES {
                TOO_LARGE
            } else {
                BAD_REQUEST
            }
        })?;

    Ok((value, available - state.remaining))
}

struct Budget<'a> {
    live: &'a mut crate::float_row::LiveRows,
    dictionary: crate::float_row::Dictionary,
    remaining: u64,
    exhausted: bool,
}
impl Budget<'_> {
    fn charge<E: Error>(&mut self, n: u64) -> Result<(), E> {
        let Some(left) = self.remaining.checked_sub(n) else {
            self.exhausted = true;
            return Err(E::custom(prpl_diag::native::HTTP_INVALID_LIMITS));
        };
        self.remaining = left;
        Ok(())
    }
    fn text<E: Error>(&mut self, s: &str) -> Result<(), E> {
        if s.contains('\0') || s.len() > STREAM_CHUNK_BYTES {
            self.exhausted = s.len() > STREAM_CHUNK_BYTES;
            return Err(E::custom(prpl_diag::native::INVALID_JSON_STRING));
        }
        self.charge(s.len() as u64 * 8 + 128)
    }
}
impl<'de> DeserializeSeed<'de> for &mut Budget<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        self.charge(VALUE_BYTES)?;
        deserializer.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for &mut Budget<'_> {
    type Value = Value;
    fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str(prpl_diag::native::EXPECTED_JSON_TEXT)
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, b: bool) -> Result<Value, E> {
        Ok(Value::Bool(b))
    }
    fn visit_i64<E: Error>(self, n: i64) -> Result<Value, E> {
        Ok(Value::Int(n))
    }
    fn visit_u64<E: Error>(self, n: u64) -> Result<Value, E> {
        Ok(i64::try_from(n).map_or(Value::Unsigned(n), Value::Int))
    }
    fn visit_f64<E: Error>(self, n: f64) -> Result<Value, E> {
        Ok(Value::Float(n))
    }
    fn visit_str<E: Error>(self, s: &str) -> Result<Value, E> {
        self.text(s)?;
        Ok(Value::Text(s.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        self.charge(CONTAINER_BYTES)?;
        let mut floats = Vec::new();
        let mut mixed = Vec::new();
        while let Some(item) = seq.next_element_seed(&mut *self)? {
            if mixed.is_empty()
                && let Value::Float(number) = item
            {
                floats.push(number);
                continue;
            }
            if !floats.is_empty() {
                mixed.extend(std::mem::take(&mut floats).into_iter().map(Value::Float));
            }
            mixed.push(item);
        }
        if floats.is_empty() && mixed.len() > 8 {
            Ok(Value::InputList(mixed.into()))
        } else if floats.is_empty() {
            Ok(Value::List(mixed))
        } else {
            Ok(Value::FloatList(
                self.live.share(self.dictionary.encode(floats)),
            ))
        }
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        self.charge(CONTAINER_BYTES)?;
        let mut record = indexmap::IndexMap::new();
        while let Some(key) = map.next_key::<String>()? {
            self.text(&key)?;
            if record.contains_key(&key) {
                return Err(A::Error::custom(prpl_diag::native::INVALID_JSON_KEY));
            }
            record.insert(key, map.next_value_seed(&mut *self)?);
        }
        Ok(Value::Record(record))
    }
}

// Limit the parser's scratch space before serde can grow a string across reads.
struct Tokens<R> {
    input: R,
    quoted: bool,
    escaped: bool,
    size: usize,
}

impl<R: Read> Read for Tokens<R> {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let n = self.input.read(bytes)?;
        for &byte in &bytes[..n] {
            if !self.quoted
                && matches!(
                    byte,
                    b' ' | b'\r' | b'\n' | b'\t' | b'[' | b']' | b'{' | b'}' | b',' | b':'
                )
            {
                self.size = 0;
                continue;
            }
            self.size += 1;
            if self.size > STREAM_CHUNK_BYTES {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            if byte == b'"' && !self.escaped {
                self.quoted = !self.quoted;
            }
            self.escaped = !self.escaped && byte == b'\\';
        }
        Ok(n)
    }
}

#[test]
fn streamed_rows_share_storage_without_converting_mixed_values() {
    let source = b"[[1.5,-2.0],[1.5,18446744073709551615,2.0],[]]";
    let (value, _) = read(
        &mut crate::float_row::LiveRows::default(),
        &source[..],
        1,
        source.len(),
        1 << 20,
    )
    .unwrap();
    let Value::List(rows) = value else {
        panic!("expected rows")
    };
    let Value::FloatList(first) = &rows[0] else {
        panic!("expected packed values")
    };
    let Value::FloatList(copy) = rows[0].clone() else {
        panic!("expected packed copy")
    };
    assert!(std::sync::Arc::ptr_eq(first, &copy));
    assert_eq!(
        rows[0],
        Value::List(vec![Value::Float(1.5), Value::Float(-2.0)])
    );
    assert_eq!(
        rows[1],
        Value::List(vec![
            Value::Float(1.5),
            Value::Unsigned(u64::MAX),
            Value::Float(2.0)
        ])
    );
    assert_eq!(rows[2], Value::List(Vec::new()));
}

#[test]
fn streamed_coordinates_retain_their_bits_across_json_replay() {
    let source = b"[0.46858689980581403,0.9656509277410805,0.11022819671779871]";
    let (row, _) = read(
        &mut crate::float_row::LiveRows::default(),
        &source[..],
        1,
        source.len(),
        1 << 20,
    )
    .unwrap();
    let expected = [
        0.468_586_899_805_814_03_f64,
        0.965_650_927_741_080_5,
        0.110_228_196_717_798_71,
    ];
    let Value::FloatList(values) = row else {
        panic!()
    };
    assert_eq!(values.iter().copied().collect::<Vec<_>>(), expected);
    let bytes = serde_json::to_vec(values.as_ref()).unwrap();
    let restored: Vec<f64> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored, expected);
}
