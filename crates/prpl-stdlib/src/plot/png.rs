//! RGBA8 PNG. Fixed prefix codes with four-byte back references within each row.
use super::raster::Rgb;

const LIMIT: usize = 4_194_304;
const LENGTHS: [u32; 28] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227,
];

struct Stream {
    bytes: Vec<u8>,
    pending: u32,
    bits: u32,
    a: u32,
    b: u32,
}
impl Stream {
    fn push(&mut self, value: u32, n: u32) {
        self.pending |= value << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.bytes.push(self.pending.to_le_bytes()[0]);
            self.pending >>= 8;
            self.bits -= 8;
        }
    }
    fn code(&mut self, id: u32) {
        let (value, n) = match id {
            0..=143 => (48 + id, 8),
            144..=255 => (256 + id, 9),
            256..=279 => (id - 256, 7),
            _ => (192 + id - 280, 8),
        };
        self.push(value.reverse_bits() >> (32 - n), n);
    }
    fn checksum(&mut self, byte: u8) {
        self.a = (self.a + u32::from(byte)) % 65521;
        self.b = (self.b + self.a) % 65521;
    }
    fn repeat(&mut self, count: u32) -> Option<()> {
        let len = count * 4;
        let slot = LENGTHS.partition_point(|&n| n <= len) - 1;
        let offset = u32::try_from(slot).ok()?;
        self.code(257 + offset);
        self.push(len - LENGTHS[slot], (offset / 4).saturating_sub(1));
        self.push(24, 5);
        Some(())
    }
    fn row(&mut self, row: &[Rgb]) -> Option<()> {
        self.code(0);
        self.checksum(0);
        let mut i = 0;
        while i < row.len() {
            let pixel = row[i];
            let mut count = 1;
            if i > 0 && row[i - 1] == pixel {
                while count < 64 && i + count < row.len() && row[i + count] == pixel {
                    count += 1;
                }
                self.repeat(u32::try_from(count).ok()?)?;
            } else {
                for byte in pixel {
                    self.code(u32::from(byte));
                }
            }
            for _ in 0..count {
                for byte in pixel {
                    self.checksum(byte);
                }
            }
            i += count;
        }
        (self.bytes.len() <= LIMIT).then_some(())
    }
    fn finish(mut self) -> Vec<u8> {
        self.code(256);
        if self.bits != 0 {
            self.bytes.push(self.pending.to_le_bytes()[0]);
        }
        self.bytes
            .extend_from_slice(&((self.b << 16) | self.a).to_be_bytes());
        self.bytes
    }
}
fn chunk(out: &mut Vec<u8>, name: [u8; 4], body: &[u8]) -> Option<()> {
    out.extend_from_slice(&u32::try_from(body.len()).ok()?.to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&name);
    out.extend_from_slice(body);
    out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
    Some(())
}
use crate::encoding::crc32;
pub(super) fn encode(w: u32, h: u32, pixels: &[Rgb]) -> Option<Vec<u8>> {
    let mut stream = Stream {
        bytes: vec![0x78, 1],
        pending: 0,
        bits: 0,
        a: 1,
        b: 0,
    };
    stream.push(3, 3);
    for row in pixels.chunks_exact(usize::try_from(w).ok()?) {
        stream.row(row)?;
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = w.to_be_bytes().to_vec();
    header.extend_from_slice(&h.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, *b"IHDR", &header)?;
    chunk(&mut out, *b"IDAT", &stream.finish())?;
    chunk(&mut out, *b"IEND", &[])?;
    (out.len() <= LIMIT).then_some(out)
}
