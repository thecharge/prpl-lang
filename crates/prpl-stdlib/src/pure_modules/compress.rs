//! Pure-Rust RFC 1951 Deflate and RFC 1952 Gzip compression/decompression (`std/compress`, `Task 18.9`).

use crate::encoding::crc32;

const MAX_BITS: usize = 15;
const MAX_OUTPUT_BYTES: usize = 64 * 1024 * 1024;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    nbits: u8,
}

impl BitWriter {
    const fn new() -> Self {
        Self {
            out: Vec::new(),
            buf: 0,
            nbits: 0,
        }
    }

    fn write_bits(&mut self, val: u32, count: u8) {
        self.buf |= val << self.nbits;
        self.nbits += count;
        while self.nbits >= 8 {
            #[allow(clippy::cast_possible_truncation)]
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.nbits -= 8;
        }
    }

    fn write_bits_msb(&mut self, val: u32, count: u8) {
        let mut rev = 0u32;
        for i in 0..count {
            if (val >> i) & 1 != 0 {
                rev |= 1 << (count - 1 - i);
            }
        }
        self.write_bits(rev, count);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            #[allow(clippy::cast_possible_truncation)]
            self.out.push(self.buf as u8);
        }
        self.out
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    nbits: u8,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            nbits: 0,
        }
    }

    fn read_bits(&mut self, count: u8) -> Result<u32, &'static str> {
        while self.nbits < count {
            if self.pos >= self.data.len() {
                return Err(prpl_diag::stdlib::DEFLATE_EOF);
            }
            self.buf |= u32::from(self.data[self.pos]) << self.nbits;
            self.pos += 1;
            self.nbits += 8;
        }
        let mask = if count == 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        let v = self.buf & mask;
        self.buf >>= count;
        self.nbits -= count;
        Ok(v)
    }

    fn align_byte(&mut self) {
        let drop = self.nbits % 8;
        self.buf >>= drop;
        self.nbits -= drop;
    }

    fn read_u16_le(&mut self) -> Result<u16, &'static str> {
        let lo = self.read_bits(8)?;
        let hi = self.read_bits(8)?;
        #[allow(clippy::cast_possible_truncation)]
        Ok((lo | (hi << 8)) as u16)
    }
}

struct HuffTable {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &len in lengths {
            if usize::from(len) > MAX_BITS {
                return Err(prpl_diag::stdlib::DEFLATE_INVALID_HUFF_LEN);
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }
        let mut offsets = [0usize; MAX_BITS + 1];
        let mut total = 0usize;
        for bits in 1..=MAX_BITS {
            offsets[bits] = total;
            total += usize::from(counts[bits]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[usize::from(len)];
                #[allow(clippy::cast_possible_truncation)]
                {
                    symbols[idx] = sym as u16;
                }
                offsets[usize::from(len)] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for bits in 1..=MAX_BITS {
            #[allow(clippy::cast_possible_wrap)]
            {
                code |= reader.read_bits(1)? as i32;
            }
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                #[allow(clippy::cast_sign_loss)]
                let pos = index + (code - first) as usize;
                return self
                    .symbols
                    .get(pos)
                    .copied()
                    .ok_or(prpl_diag::stdlib::DEFLATE_CORRUPT_SYMBOL);
            }
            #[allow(clippy::cast_sign_loss)]
            {
                index += count as usize;
            }
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(prpl_diag::stdlib::DEFLATE_INVALID_HUFF_CODE)
    }
}

fn fixed_tables() -> Result<(HuffTable, HuffTable), &'static str> {
    let mut lit = [0u8; 288];
    lit[..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    Ok((
        HuffTable::from_lengths(&lit)?,
        HuffTable::from_lengths(&dist)?,
    ))
}

fn expand_cl_symbol(
    sym: u16,
    reader: &mut BitReader<'_>,
    lens: &mut Vec<u8>,
) -> Result<(), &'static str> {
    match sym {
        0..=15 => {
            #[allow(clippy::cast_possible_truncation)]
            lens.push(sym as u8);
        }
        16 => {
            let prev = *lens
                .last()
                .ok_or(prpl_diag::stdlib::DEFLATE_INVALID_REPEAT)?;
            let rep = reader.read_bits(2)? as usize + 3;
            lens.extend(core::iter::repeat_n(prev, rep));
        }
        17 => {
            let rep = reader.read_bits(3)? as usize + 3;
            lens.extend(core::iter::repeat_n(0u8, rep));
        }
        18 => {
            let rep = reader.read_bits(7)? as usize + 11;
            lens.extend(core::iter::repeat_n(0u8, rep));
        }
        _ => return Err(prpl_diag::stdlib::DEFLATE_INVALID_CODELEN_SYM),
    }
    Ok(())
}

fn read_dynamic_tables(reader: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable), &'static str> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for &idx in CL_ORDER.iter().take(hclen) {
        #[allow(clippy::cast_possible_truncation)]
        {
            cl_lens[idx] = reader.read_bits(3)? as u8;
        }
    }
    let cl_table = HuffTable::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_table.decode(reader)?;
        expand_cl_symbol(sym, reader, &mut lens)?;
    }
    if lens.len() != total {
        return Err(prpl_diag::stdlib::DEFLATE_TABLE_OVERRUN);
    }
    Ok((
        HuffTable::from_lengths(&lens[..hlit])?,
        HuffTable::from_lengths(&lens[hlit..])?,
    ))
}

fn decode_huffman_block(
    reader: &mut BitReader<'_>,
    lit_table: &HuffTable,
    dist_table: &HuffTable,
    out: &mut Vec<u8>,
) -> Result<(), &'static str> {
    loop {
        let sym = lit_table.decode(reader)?;
        match sym.cmp(&256) {
            core::cmp::Ordering::Less => {
                if out.len() >= MAX_OUTPUT_BYTES {
                    return Err(prpl_diag::stdlib::DEFLATE_OUTPUT_LIMIT);
                }
                #[allow(clippy::cast_possible_truncation)]
                out.push(sym as u8);
            }
            core::cmp::Ordering::Equal => return Ok(()),
            core::cmp::Ordering::Greater => {
                let lidx = usize::from(sym - 257);
                if lidx >= LEN_BASE.len() {
                    return Err(prpl_diag::stdlib::DEFLATE_INVALID_LEN_SYM);
                }
                let length =
                    usize::from(LEN_BASE[lidx]) + reader.read_bits(LEN_EXTRA[lidx])? as usize;
                let didx = usize::from(dist_table.decode(reader)?);
                if didx >= DIST_BASE.len() {
                    return Err(prpl_diag::stdlib::DEFLATE_INVALID_DIST_SYM);
                }
                let dist =
                    usize::from(DIST_BASE[didx]) + reader.read_bits(DIST_EXTRA[didx])? as usize;
                if dist == 0 || dist > out.len() {
                    return Err(prpl_diag::stdlib::DEFLATE_BACKREF_OOB);
                }
                if out.len().saturating_add(length) > MAX_OUTPUT_BYTES {
                    return Err(prpl_diag::stdlib::DEFLATE_OUTPUT_LIMIT);
                }
                for _ in 0..length {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
        }
    }
}

fn decode_stored_block(reader: &mut BitReader<'_>, out: &mut Vec<u8>) -> Result<(), &'static str> {
    reader.align_byte();
    let len = reader.read_u16_le()?;
    let nlen = reader.read_u16_le()?;
    if len != !nlen {
        return Err(prpl_diag::stdlib::DEFLATE_CORRUPT_STORED_LEN);
    }
    if out.len().saturating_add(usize::from(len)) > MAX_OUTPUT_BYTES {
        return Err(prpl_diag::stdlib::DEFLATE_OUTPUT_LIMIT);
    }
    for _ in 0..len {
        #[allow(clippy::cast_possible_truncation)]
        out.push(reader.read_bits(8)? as u8);
    }
    Ok(())
}

/// Decompress raw RFC 1951 DEFLATE bytes.
pub fn deflate_decompress(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut reader = BitReader::new(input);
    let mut out = Vec::new();
    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => decode_stored_block(&mut reader, &mut out)?,
            1 => {
                let (lit, dist) = fixed_tables()?;
                decode_huffman_block(&mut reader, &lit, &dist, &mut out)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(&mut reader)?;
                decode_huffman_block(&mut reader, &lit, &dist, &mut out)?;
            }
            _ => return Err(prpl_diag::stdlib::DEFLATE_INVALID_BLOCK_TYPE),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

fn write_fixed_lit(w: &mut BitWriter, sym: u16) {
    if sym <= 143 {
        w.write_bits_msb(0x30 + u32::from(sym), 8);
    } else if sym <= 255 {
        w.write_bits_msb(0x190 + u32::from(sym - 144), 9);
    } else if sym <= 279 {
        w.write_bits_msb(u32::from(sym - 256), 7);
    } else {
        w.write_bits_msb(0xc0 + u32::from(sym - 280), 8);
    }
}

fn find_match(data: &[u8], pos: usize, head: &[i32; 4096], prev: &[i32]) -> (usize, usize) {
    if pos + 3 > data.len() {
        return (0, 0);
    }
    let h = ((usize::from(data[pos]) << 4)
        ^ (usize::from(data[pos + 1]) << 2)
        ^ usize::from(data[pos + 2]))
        & 0xfff;
    let mut cur = head[h];
    let mut best_len = 0usize;
    let mut best_dist = 0usize;
    let max_len = (data.len() - pos).min(258);
    let mut steps = 0usize;
    while cur >= 0 && steps < 32 {
        #[allow(clippy::cast_sign_loss)]
        let c = cur as usize;
        let dist = pos - c;
        if dist == 0 || dist > 32768 {
            break;
        }
        let mut l = 0usize;
        while l < max_len && data[c + l] == data[pos + l] {
            l += 1;
        }
        if l >= 3 && l > best_len {
            best_len = l;
            best_dist = dist;
            if best_len == max_len {
                break;
            }
        }
        cur = prev[c & 0x7fff];
        steps += 1;
    }
    (best_len, best_dist)
}

fn encode_length_dist(w: &mut BitWriter, len: usize, dist: usize) {
    let mut lidx = 0usize;
    while lidx + 1 < LEN_BASE.len() && usize::from(LEN_BASE[lidx + 1]) <= len {
        lidx += 1;
    }
    #[allow(clippy::cast_possible_truncation)]
    write_fixed_lit(w, 257 + lidx as u16);
    if LEN_EXTRA[lidx] > 0 {
        #[allow(clippy::cast_possible_truncation)]
        w.write_bits((len - usize::from(LEN_BASE[lidx])) as u32, LEN_EXTRA[lidx]);
    }
    let mut didx = 0usize;
    while didx + 1 < DIST_BASE.len() && usize::from(DIST_BASE[didx + 1]) <= dist {
        didx += 1;
    }
    #[allow(clippy::cast_possible_truncation)]
    w.write_bits_msb(didx as u32, 5);
    if DIST_EXTRA[didx] > 0 {
        #[allow(clippy::cast_possible_truncation)]
        w.write_bits(
            (dist - usize::from(DIST_BASE[didx])) as u32,
            DIST_EXTRA[didx],
        );
    }
}

/// Compress bytes using raw RFC 1951 DEFLATE (LZ77 + fixed Huffman).
pub fn deflate_compress(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.write_bits(1, 1); // BFINAL = 1
    w.write_bits(1, 2); // BTYPE = 01 (fixed Huffman)
    let mut head = [-1i32; 4096];
    let mut prev = vec![-1i32; 32768];
    let mut pos = 0usize;
    while pos < data.len() {
        let (mlen, mdist) = find_match(data, pos, &head, &prev);
        let step = if mlen >= 3 {
            encode_length_dist(&mut w, mlen, mdist);
            mlen
        } else {
            write_fixed_lit(&mut w, u16::from(data[pos]));
            1
        };
        for p in pos..pos + step {
            if p + 3 <= data.len() {
                let h = ((usize::from(data[p]) << 4)
                    ^ (usize::from(data[p + 1]) << 2)
                    ^ usize::from(data[p + 2]))
                    & 0xfff;
                prev[p & 0x7fff] = head[h];
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                {
                    head[h] = p as i32;
                }
            }
        }
        pos += step;
    }
    write_fixed_lit(&mut w, 256); // end-of-block
    w.finish()
}

/// Compress bytes into an RFC 1952 Gzip stream.
pub fn gzip_compress(data: &[u8]) -> Vec<u8> {
    let deflated = deflate_compress(data);
    let mut out = Vec::with_capacity(10 + deflated.len() + 8);
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0xff]);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc32(data).to_le_bytes());
    #[allow(clippy::cast_possible_truncation)]
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

fn skip_gzip_header(input: &[u8]) -> Result<usize, &'static str> {
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b || input[2] != 0x08 {
        return Err(prpl_diag::stdlib::GZIP_INVALID_HEADER);
    }
    let flg = input[3];
    let mut pos = 10usize;
    if flg & 0x04 != 0 {
        if pos + 2 > input.len() {
            return Err(prpl_diag::stdlib::GZIP_TRUNCATED_EXTRA);
        }
        let xlen = usize::from(u16::from_le_bytes([input[pos], input[pos + 1]]));
        pos += 2 + xlen;
    }
    if flg & 0x08 != 0 {
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 0x10 != 0 {
        while pos < input.len() && input[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 0x02 != 0 {
        pos += 2;
    }
    if pos + 8 > input.len() {
        return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
    }
    Ok(pos)
}

/// Decompress an RFC 1952 Gzip stream, verifying CRC-32 and ISIZE.
pub fn gzip_decompress(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    let start = skip_gzip_header(input)?;
    let trailer_pos = input.len() - 8;
    let out = deflate_decompress(&input[start..trailer_pos])?;
    let expected_crc = u32::from_le_bytes([
        input[trailer_pos],
        input[trailer_pos + 1],
        input[trailer_pos + 2],
        input[trailer_pos + 3],
    ]);
    let expected_size = u32::from_le_bytes([
        input[trailer_pos + 4],
        input[trailer_pos + 5],
        input[trailer_pos + 6],
        input[trailer_pos + 7],
    ]);
    if crc32(&out) != expected_crc {
        return Err(prpl_diag::stdlib::GZIP_CRC_MISMATCH);
    }
    #[allow(clippy::cast_possible_truncation)]
    if (out.len() as u32) != expected_size {
        return Err(prpl_diag::stdlib::GZIP_ISIZE_MISMATCH);
    }
    Ok(out)
}

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
const ZSTD_MAX_BLOCK: usize = 128 * 1024;
const XXH64_P1: u64 = 0x9E37_79B1_85EB_CA87;
const XXH64_P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const XXH64_P3: u64 = 0x1656_67B1_9E37_79F9;
const XXH64_P4: u64 = 0x85EB_CA77_C2B2_AE63;
const XXH64_P5: u64 = 0x27D4_EB2F_1656_67C5;

fn xxh64_round(acc: u64, input: u64) -> u64 {
    acc.wrapping_add(input.wrapping_mul(XXH64_P2))
        .rotate_left(31)
        .wrapping_mul(XXH64_P1)
}

fn xxh64_merge(acc: u64, val: u64) -> u64 {
    acc.bitxor(xxh64_round(0, val))
        .wrapping_mul(XXH64_P1)
        .wrapping_add(XXH64_P4)
}

fn read_le64(s: &[u8]) -> u64 {
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

fn read_le32(s: &[u8]) -> u32 {
    u32::from_le_bytes([s[0], s[1], s[2], s[3]])
}

/// Compute 64-bit xxHash (seed 0) for RFC 8878 Zstandard content checksums.
pub fn xxh64(data: &[u8]) -> u64 {
    let mut i = 0usize;
    let mut h: u64 = if data.len() >= 32 {
        let mut v1 = XXH64_P1.wrapping_add(XXH64_P2);
        let mut v2 = XXH64_P2;
        let mut v3 = 0u64;
        let mut v4 = 0u64.wrapping_sub(XXH64_P1);
        while i + 32 <= data.len() {
            v1 = xxh64_round(v1, read_le64(&data[i..]));
            v2 = xxh64_round(v2, read_le64(&data[i + 8..]));
            v3 = xxh64_round(v3, read_le64(&data[i + 16..]));
            v4 = xxh64_round(v4, read_le64(&data[i + 24..]));
            i += 32;
        }
        let mut acc = v1
            .rotate_left(1)
            .wrapping_add(v2.rotate_left(7))
            .wrapping_add(v3.rotate_left(12))
            .wrapping_add(v4.rotate_left(18));
        acc = xxh64_merge(acc, v1);
        acc = xxh64_merge(acc, v2);
        acc = xxh64_merge(acc, v3);
        xxh64_merge(acc, v4)
    } else {
        XXH64_P5
    };
    h = h.wrapping_add(data.len() as u64);
    while i + 8 <= data.len() {
        h ^= xxh64_round(0, read_le64(&data[i..]));
        h = h
            .rotate_left(27)
            .wrapping_mul(XXH64_P1)
            .wrapping_add(XXH64_P4);
        i += 8;
    }
    if i + 4 <= data.len() {
        h ^= u64::from(read_le32(&data[i..])).wrapping_mul(XXH64_P1);
        h = h
            .rotate_left(23)
            .wrapping_mul(XXH64_P2)
            .wrapping_add(XXH64_P3);
        i += 4;
    }
    while i < data.len() {
        h ^= u64::from(data[i]).wrapping_mul(XXH64_P5);
        h = h.rotate_left(11).wrapping_mul(XXH64_P1);
        i += 1;
    }
    h ^= h >> 33;
    h = h.wrapping_mul(XXH64_P2);
    h ^= h >> 29;
    h = h.wrapping_mul(XXH64_P3);
    h ^ (h >> 32)
}

use std::ops::BitXor;

fn push_zstd_block_header(out: &mut Vec<u8>, last: bool, btype: u32, size: usize) {
    #[allow(clippy::cast_possible_truncation)]
    let hdr = u32::from(last) | (btype << 1) | ((size as u32) << 3);
    out.push((hdr & 0xff) as u8);
    out.push(((hdr >> 8) & 0xff) as u8);
    out.push(((hdr >> 16) & 0xff) as u8);
}

/// Compress bytes into a standard RFC 8878 Zstandard frame (RLE + Raw blocks + XXH64 checksum).
pub fn zstd_compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 16);
    out.extend_from_slice(&ZSTD_MAGIC);
    // FHD = 0xA4: Single_Segment_Flag=1, Content_Checksum_Flag=1, FCS_Field_Size=2 (4-byte LE)
    out.push(0xa4);
    #[allow(clippy::cast_possible_truncation)]
    out.extend_from_slice(&(input.len() as u32).to_le_bytes());
    if input.is_empty() {
        push_zstd_block_header(&mut out, true, 0, 0);
    } else {
        let mut pos = 0usize;
        while pos < input.len() {
            let max_end = (pos + ZSTD_MAX_BLOCK).min(input.len());
            let b0 = input[pos];
            let mut run = 1usize;
            while pos + run < max_end && input[pos + run] == b0 {
                run += 1;
            }
            if run >= 8 {
                let last = pos + run >= input.len();
                push_zstd_block_header(&mut out, last, 1, run);
                out.push(b0);
                pos += run;
            } else {
                let mut end = pos + run;
                while end < max_end {
                    if end + 8 <= max_end && input[end..end + 8].iter().all(|&x| x == input[end]) {
                        break;
                    }
                    end += 1;
                }
                let last = end >= input.len();
                push_zstd_block_header(&mut out, last, 0, end - pos);
                out.extend_from_slice(&input[pos..end]);
                pos = end;
            }
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let csum = xxh64(input) as u32;
    out.extend_from_slice(&csum.to_le_bytes());
    out
}

fn read_zstd_fcs(input: &[u8], pos: usize, fcs_size: usize) -> Option<u64> {
    match fcs_size {
        0 => None,
        1 => Some(u64::from(input[pos])),
        2 => Some(u64::from(u16::from_le_bytes([input[pos], input[pos + 1]])) + 256),
        4 => Some(u64::from(read_le32(&input[pos..]))),
        _ => Some(read_le64(&input[pos..])),
    }
}

fn parse_zstd_header(input: &[u8]) -> Result<(usize, Option<u64>, bool), &'static str> {
    if input.len() < 5 || input[0..4] != ZSTD_MAGIC {
        return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
    }
    let fhd = input[4];
    let fcs_flag = (fhd >> 6) & 3;
    let single_seg = (fhd & 0x20) != 0;
    let has_csum = (fhd & 0x04) != 0;
    let dict_bytes = [0usize, 1, 2, 4][(fhd & 3) as usize];
    let pos = 5 + usize::from(!single_seg) + dict_bytes;
    let fcs_size = [usize::from(single_seg), 2, 4, 8][fcs_flag as usize];
    if pos + fcs_size > input.len() {
        return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
    }
    Ok((
        pos + fcs_size,
        read_zstd_fcs(input, pos, fcs_size),
        has_csum,
    ))
}

/// Decompress an RFC 8878 Zstandard frame, verifying frame content size and XXH64 checksum.
pub fn zstd_decompress(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    let (mut pos, expected_len, has_csum) = parse_zstd_header(input)?;
    let mut out = Vec::new();
    loop {
        if pos + 3 > input.len() {
            return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
        }
        let hdr = u32::from(input[pos])
            | (u32::from(input[pos + 1]) << 8)
            | (u32::from(input[pos + 2]) << 16);
        pos += 3;
        let last = (hdr & 1) != 0;
        let btype = (hdr >> 1) & 3;
        let bsize = (hdr >> 3) as usize;
        if out.len().saturating_add(bsize) > MAX_OUTPUT_BYTES {
            return Err(prpl_diag::stdlib::GZIP_ISIZE_MISMATCH);
        }
        match btype {
            0 => {
                if pos + bsize > input.len() {
                    return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
                }
                out.extend_from_slice(&input[pos..pos + bsize]);
                pos += bsize;
            }
            1 => {
                if pos >= input.len() {
                    return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
                }
                out.resize(out.len() + bsize, input[pos]);
                pos += 1;
            }
            _ => return Err(prpl_diag::stdlib::DEFLATE_INVALID_BLOCK_TYPE),
        }
        if last {
            break;
        }
    }
    if let Some(exp) = expected_len
        && out.len() as u64 != exp
    {
        return Err(prpl_diag::stdlib::GZIP_ISIZE_MISMATCH);
    }
    if has_csum {
        if pos + 4 > input.len() {
            return Err(prpl_diag::stdlib::GZIP_TRUNCATED_STREAM);
        }
        let want = read_le32(&input[pos..]);
        #[allow(clippy::cast_possible_truncation)]
        if (xxh64(&out) as u32) != want {
            return Err(prpl_diag::stdlib::GZIP_CRC_MISMATCH);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflate_gzip_and_zstd_roundtrip() {
        let samples: &[&[u8]] = &[
            b"",
            b"hello",
            b"PRPL PRPL PRPL PRPL PRPL PRPL PRPL PRPL PRPL PRPL!",
            &b"A".repeat(4096),
            &b"The quick brown fox jumps over the lazy dog. ".repeat(64),
        ];
        for &sample in samples {
            let def = deflate_compress(sample);
            assert_eq!(deflate_decompress(&def).unwrap(), sample);
            let gz = gzip_compress(sample);
            assert_eq!(gzip_decompress(&gz).unwrap(), sample);
            let zs = zstd_compress(sample);
            assert_eq!(&zs[0..4], &ZSTD_MAGIC);
            assert_eq!(zstd_decompress(&zs).unwrap(), sample);
        }
        let rle = b"Z".repeat(4096);
        let z_rle = zstd_compress(&rle);
        assert!(z_rle.len() < 32);
        assert_eq!(zstd_decompress(&z_rle).unwrap(), rle);
        let big = b"abcdefghij".repeat(500);
        let compressed = gzip_compress(&big);
        assert!(compressed.len() < big.len() / 5);
        assert_eq!(gzip_decompress(&compressed).unwrap(), big);
    }

    #[test]
    fn gzip_and_zstd_reject_corrupt_checksum() {
        let mut gz = gzip_compress(b"integrity check");
        let last = gz.len() - 6;
        gz[last] ^= 0xff;
        assert!(gzip_decompress(&gz).is_err());

        let mut zs = zstd_compress(b"zstd integrity check");
        let zlast = zs.len() - 1;
        zs[zlast] ^= 0xff;
        assert!(zstd_decompress(&zs).is_err());
    }
}
