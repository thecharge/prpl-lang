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
    push_uleb128(buf, u32::try_from(s.len()).unwrap_or(0));
    buf.extend_from_slice(s.as_bytes());
}

/// Append a binary WebAssembly section (`id` + LEB128 byte length + payload).
pub fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_uleb128(out, u32::try_from(payload.len()).unwrap_or(0));
    out.extend_from_slice(payload);
}

/// Instruction encoder for one WebAssembly function body.
#[derive(Debug, Default)]
pub struct FuncBody {
    /// Raw bytecode stream (without leading local declarations or trailing `end`).
    pub code: Vec<u8>,
}

impl FuncBody {
    /// Emit `unreachable` (`0x00`).
    pub fn unreachable(&mut self) {
        self.code.push(0x00);
    }

    /// Emit `block (void)` (`0x02 0x40`).
    pub fn block_void(&mut self) {
        self.code.extend_from_slice(&[0x02, 0x40]);
    }

    /// Emit `loop (void)` (`0x03 0x40`).
    pub fn loop_void(&mut self) {
        self.code.extend_from_slice(&[0x03, 0x40]);
    }

    /// Emit `if (void)` (`0x04 0x40`).
    pub fn if_void(&mut self) {
        self.code.extend_from_slice(&[0x04, 0x40]);
    }

    /// Emit `else` (`0x05`).
    pub fn else_op(&mut self) {
        self.code.push(0x05);
    }

    /// Emit `end` (`0x0B`).
    pub fn end(&mut self) {
        self.code.push(0x0B);
    }

    /// Emit `br depth` (`0x0C`).
    pub fn br(&mut self, depth: u32) {
        self.code.push(0x0C);
        push_uleb128(&mut self.code, depth);
    }

    /// Emit `br_if depth` (`0x0D`).
    pub fn br_if(&mut self, depth: u32) {
        self.code.push(0x0D);
        push_uleb128(&mut self.code, depth);
    }

    /// Emit `return` (`0x0F`).
    pub fn ret(&mut self) {
        self.code.push(0x0F);
    }

    /// Emit `call func_idx` (`0x10`).
    pub fn call(&mut self, idx: u32) {
        self.code.push(0x10);
        push_uleb128(&mut self.code, idx);
    }

    /// Emit `drop` (`0x1A`).
    pub fn drop_val(&mut self) {
        self.code.push(0x1A);
    }

    /// Emit `local.get idx` (`0x20`).
    pub fn local_get(&mut self, idx: u32) {
        self.code.push(0x20);
        push_uleb128(&mut self.code, idx);
    }

    /// Emit `local.set idx` (`0x21`).
    pub fn local_set(&mut self, idx: u32) {
        self.code.push(0x21);
        push_uleb128(&mut self.code, idx);
    }

    /// Emit `i32.const v` (`0x41`).
    pub fn i32_const(&mut self, v: i32) {
        self.code.push(0x41);
        push_sleb128_i32(&mut self.code, v);
    }

    /// Emit `i64.const v` (`0x42`).
    pub fn i64_const(&mut self, v: i64) {
        self.code.push(0x42);
        push_sleb128_i64(&mut self.code, v);
    }

    /// Emit single-byte opcode.
    pub fn op(&mut self, opcode: u8) {
        self.code.push(opcode);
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
