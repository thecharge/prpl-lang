//! Derive invocation counts from the catalog at compile time. Punctuation inside
//! a callback, an array dimension, or a record field belongs to its parameter.

/// Required and permitted positional argument counts for a callable member.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Arity {
    minimum: usize,
    maximum: usize,
}

impl Arity {
    /// Whether this many arguments can be passed without an argument spread.
    #[must_use]
    pub const fn accepts(self, count: usize) -> bool {
        count >= self.minimum && count <= self.maximum
    }

    pub(super) const fn of(signature: &str) -> Option<Self> {
        let bytes = signature.as_bytes();
        let mut i = 0;
        while i < bytes.len() && bytes[i] != b'(' {
            i += 1;
        }
        if i == bytes.len() {
            return None;
        }
        let mut arity = Self {
            minimum: 0,
            maximum: 0,
        };
        i += 1;
        while bytes[i] != b')' {
            let (end, optional, rest) = parameter(bytes, i);
            if rest {
                assert!(bytes[end] == b')', "rest parameter must be last");
                arity.maximum = usize::MAX;
            } else {
                arity.maximum += 1;
                if !optional {
                    arity.minimum += 1;
                }
            }
            i = if bytes[end] == b',' { end + 1 } else { end };
        }
        Some(arity)
    }
}

const fn parameter(bytes: &[u8], mut i: usize) -> (usize, bool, bool) {
    let mut depth = 0usize;
    let mut optional = false;
    let mut rest = false;
    while i < bytes.len() {
        match bytes[i] {
            b',' | b')' if depth == 0 => return (i, optional, rest),
            b'(' | b'<' | b'[' | b'{' => depth += 1,
            b')' | b'>' | b']' | b'}' => depth -= 1,
            b'?' if depth == 0 && bytes[i + 1] == b':' => optional = true,
            b'.' if depth == 0 && bytes[i + 1] == b'.' && bytes[i + 2] == b'.' => rest = true,
            _ => {}
        }
        i += 1;
    }
    panic!("unterminated catalog signature")
}

#[cfg(test)]
mod tests {
    use super::Arity;

    #[test]
    fn member_arguments_ignore_nested_signatures() {
        for (signature, min, max) in [
            ("fn(): void", 0, 0),
            ("fn(m: float[M,N], f: fn(int, T): T): U", 2, 2),
            (
                "serve(tls: {cert?: text, key?: text}, cb: fn(): int, n?: int)",
                2,
                3,
            ),
            ("fn(title?: text, version?: text): text", 0, 2),
            ("fn(kernel, n: int, ...args): void", 2, usize::MAX),
        ] {
            let arity = Arity::of(signature).unwrap();
            assert!(arity.accepts(min) && arity.accepts(max));
            assert!(min == 0 || !arity.accepts(min - 1));
            assert!(max == usize::MAX || !arity.accepts(max + 1));
        }
        assert!(Arity::of("MemoryError").is_none());
    }
}
