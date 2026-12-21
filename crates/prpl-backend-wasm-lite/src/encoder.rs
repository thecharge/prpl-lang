//! Pure-Rust WebAssembly 1.0 binary encoder (`Task 9.5`).
//!
//! Emits spec-compliant `\0asm\x01\0\0\0` binaries with zero external dependencies
//! and zero `unsafe` code.

/// WebAssembly value types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ValType {
    /// 32-bit integer (`0x7F`).
    I32 = 0x7F,
    /// 64-bit integer (`0x7E`).
    I64 = 0x7E,
}

/// Append unsigned LEB128 encoding of `val`.
pub fn push_uleb128(buf: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = u8::try_from(val & 0x7F).unwrap_or(0);
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

/// Append signed LEB128 encoding of 64-bit integer `val`.
pub fn push_sleb128_i64(buf: &mut Vec<u8>, mut val: i64) {
    loop {
        let byte = u8::try_from(val & 0x7F).unwrap_or(0);
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if done {
            buf.push(byte);
            break;
        }
        buf.push(byte | 0x80);
    }
}

/// Append signed LEB128 encoding of 32-bit integer `val`.
pub fn push_sleb128_i32(buf: &mut Vec<u8>, val: i32) {
    push_sleb128_i64(buf, i64::from(val));
}

/// Append a length-prefixed UTF-8 string.
pub fn push_name(buf: &mut Vec<u8>, s: &str) {
    let Ok(len) = u32::try_from(s.len()) else {
        unreachable!("WASM name exceeds u32::MAX bytes");
    };
    push_uleb128(buf, len);
    buf.extend_from_slice(s.as_bytes());
}

/// Append a binary WebAssembly section (`id` + LEB128 byte length + payload) with overflow check (W4).
pub fn try_push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) -> Result<(), String> {
    let len = u32::try_from(payload.len())
        .map_err(|_| prpl_diag::error_text!(wasm_section_too_large).to_string())?;
    out.push(id);
    push_uleb128(out, len);
    out.extend_from_slice(payload);
    Ok(())
}

/// Append a binary WebAssembly section (`id` + LEB128 byte length + payload).
pub fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    if try_push_section(out, id, payload).is_err() {
        unreachable!("WASM section exceeds u32::MAX bytes");
    }
}

/// Instruction encoder for one WebAssembly function body (emits binary + WAT in a single pass).
#[derive(Debug, Default)]
pub struct FuncBody {
    /// Raw bytecode stream (without leading local declarations or trailing `end`).
    pub code: Vec<u8>,
    /// Synchronized WAT instruction lines emitted alongside binary opcodes.
    pub wat: Vec<String>,
}

impl FuncBody {
    /// Emit `unreachable` (`0x00`).
    pub fn unreachable(&mut self) {
        self.code.push(0x00);
        self.wat.push("unreachable".to_owned());
    }

    /// Emit `block (void)` (`0x02 0x40`).
    pub fn block_void(&mut self) {
        self.code.extend_from_slice(&[0x02, 0x40]);
        self.wat.push("block".to_owned());
    }

    /// Emit `loop (void)` (`0x03 0x40`).
    pub fn loop_void(&mut self) {
        self.code.extend_from_slice(&[0x03, 0x40]);
        self.wat.push("loop".to_owned());
    }

    /// Emit `if (void)` (`0x04 0x40`).
    pub fn if_void(&mut self) {
        self.code.extend_from_slice(&[0x04, 0x40]);
        self.wat.push("if".to_owned());
    }

    /// Emit `if (result i64)` (`0x04 0x7E`).
    pub fn if_i64(&mut self) {
        self.code.extend_from_slice(&[0x04, ValType::I64 as u8]);
        self.wat.push("if (result i64)".to_owned());
    }

    /// Emit `else` (`0x05`).
    pub fn else_op(&mut self) {
        self.code.push(0x05);
        self.wat.push("else".to_owned());
    }

    /// Emit `end` (`0x0B`).
    pub fn end(&mut self) {
        self.code.push(0x0B);
        self.wat.push("end".to_owned());
    }

    /// Emit `br depth` (`0x0C`).
    pub fn br(&mut self, depth: u32) {
        self.code.push(0x0C);
        push_uleb128(&mut self.code, depth);
        self.wat.push(format!("br {depth}"));
    }

    /// Emit `br_if depth` (`0x0D`).
    pub fn br_if(&mut self, depth: u32) {
        self.code.push(0x0D);
        push_uleb128(&mut self.code, depth);
        self.wat.push(format!("br_if {depth}"));
    }

    /// Emit `return` (`0x0F`).
    pub fn ret(&mut self) {
        self.code.push(0x0F);
        self.wat.push("return".to_owned());
    }

    /// Emit `call func_idx` (`0x10`).
    pub fn call(&mut self, idx: u32) {
        self.code.push(0x10);
        push_uleb128(&mut self.code, idx);
        self.wat.push(format!("call {idx}"));
    }

    /// Emit `drop` (`0x1A`).
    pub fn drop_val(&mut self) {
        self.code.push(0x1A);
        self.wat.push("drop".to_owned());
    }

    /// Emit `local.get idx` (`0x20`).
    pub fn local_get(&mut self, idx: u32) {
        self.code.push(0x20);
        push_uleb128(&mut self.code, idx);
        self.wat.push(format!("local.get {idx}"));
    }

    /// Emit `local.set idx` (`0x21`).
    pub fn local_set(&mut self, idx: u32) {
        self.code.push(0x21);
        push_uleb128(&mut self.code, idx);
        self.wat.push(format!("local.set {idx}"));
    }

    /// Emit `global.get idx` (`0x23`).
    pub fn global_get(&mut self, idx: u32) {
        self.code.push(0x23);
        push_uleb128(&mut self.code, idx);
        self.wat.push(format!("global.get {idx}"));
    }

    /// Emit `global.set idx` (`0x24`).
    pub fn global_set(&mut self, idx: u32) {
        self.code.push(0x24);
        push_uleb128(&mut self.code, idx);
        self.wat.push(format!("global.set {idx}"));
    }

    /// Emit `i32.const v` (`0x41`).
    pub fn i32_const(&mut self, v: i32) {
        self.code.push(0x41);
        push_sleb128_i32(&mut self.code, v);
        self.wat.push(format!("i32.const {v}"));
    }

    /// Emit `i64.const v` (`0x42`).
    pub fn i64_const(&mut self, v: i64) {
        self.code.push(0x42);
        push_sleb128_i64(&mut self.code, v);
        self.wat.push(format!("i64.const {v}"));
    }

    const OPCODES: &[(u8, &str)] = &[
        (0x45, "i32.eqz"),
        (0x50, "i64.eqz"),
        (0x51, "i64.eq"),
        (0x52, "i64.ne"),
        (0x53, "i64.lt_s"),
        (0x55, "i64.gt_s"),
        (0x57, "i64.le_s"),
        (0x59, "i64.ge_s"),
        (0x71, "i32.and"),
        (0x7C, "i64.add"),
        (0x7D, "i64.sub"),
        (0x7E, "i64.mul"),
        (0x7F, "i64.div_s"),
        (0x81, "i64.rem_s"),
        (0x83, "i64.and"),
        (0x84, "i64.or"),
        (0x85, "i64.xor"),
        (0xAC, "i64.extend_i32_s"),
    ];

    /// Emit single-byte opcode.
    pub fn op(&mut self, opcode: u8) {
        self.code.push(opcode);
        let mnem = Self::OPCODES
            .binary_search_by_key(&opcode, |(byte, _)| *byte)
            .map_or("op", |index| Self::OPCODES[index].1);
        self.wat.push(mnem.to_owned());
    }

    /// Encode this function body prefixed by `extra_i64_locals` i64 local declarations.
    pub fn finish(&self, extra_i64_locals: u32) -> Vec<u8> {
        let mut body = Vec::new();
        if extra_i64_locals > 0 {
            push_uleb128(&mut body, 1); // 1 local group
            push_uleb128(&mut body, extra_i64_locals);
            body.push(ValType::I64 as u8);
        } else {
            push_uleb128(&mut body, 0);
        }
        body.extend_from_slice(&self.code);
        body.push(0x0B); // function end
        let mut out = Vec::new();
        push_uleb128(&mut out, u32::try_from(body.len()).unwrap_or(0));
        out.extend_from_slice(&body);
        out
    }
}

#[test]
fn checked_sections_append_id_leb_length_and_payload() {
    let mut buffer = vec![0x61];
    let payload = [0x55; 128];
    try_push_section(&mut buffer, 11, &payload).unwrap();
    assert_eq!(buffer[..4], [0x61, 11, 0x80, 0x01]);
    assert_eq!(buffer[4..], payload);
    try_push_section(&mut buffer, 0, &[]).unwrap();
    assert_eq!(buffer[132..], [0, 0]);
}
