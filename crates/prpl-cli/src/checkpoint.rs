//! Closed-value task checkpoint verification, `@checkpoint` persistence,
//! `prpl resume` (`S-EXE-5`), and live cross-node task migration (`Task 12.3`, `R-DST-2`).

use crate::commands_core::{find_flag_value, find_positional};
use prpl_diag::cli_message;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

const PRPL_CKPT_MAGIC: u32 = 0x5052_434B; // "PRCK"
const PRPL_CKPT_MAX_REGION: usize = 4096;

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn checkpoint_key() -> Option<std::ffi::OsString> {
    std::env::var_os(prpl_constants::env::CHECKPOINT_KEY).filter(|k| !k.is_empty())
}

// Match prpl_ckpt_mac in runtime/c11/prpl_cluster.c, including the zeroed checksum
// and the trace context. The C writer caps configured keys at 32 bytes.
fn binary_checksum(frame: &[u8]) -> u32 {
    const PRIME: u64 = 0x0100_0000_01b3;
    let configured = checkpoint_key();
    let key = configured.as_deref().map_or(
        &b"prpl-cluster-mac-key-v1-default!"[..],
        std::ffi::OsStr::as_encoded_bytes,
    );
    let mut inner = 0x6a09_e667_f3bc_c908_u64 ^ (0x434b_5054_u64 << 32);
    let mut outer = 0xbb67_ae85_84ca_a73b_u64 ^ frame.len() as u64;
    for &byte in key.iter().take(32) {
        inner = (inner ^ u64::from(byte ^ 0x36)).wrapping_mul(PRIME);
        outer = (outer ^ u64::from(byte ^ 0x5c)).wrapping_mul(PRIME);
    }
    for &byte in frame[..88].iter().chain(&[0; 4]).chain(&frame[92..]) {
        inner = (inner ^ u64::from(byte)).wrapping_mul(PRIME);
        inner ^= inner >> 33;
    }
    let mut tag = (outer ^ inner).wrapping_mul(0xff51_afd7_ed55_8ccd);
    tag ^= tag >> 33;
    let [lo0, lo1, lo2, lo3, hi0, hi1, hi2, hi3] = tag.to_le_bytes();
    u32::from_le_bytes([lo0 ^ hi0, lo1 ^ hi1, lo2 ^ hi2, lo3 ^ hi3])
}

fn resume_binary_prck(bytes: &[u8], path: &str, min_epoch: u64, expect_sha: Option<&str>) -> u8 {
    // Layout of `prpl_task_checkpoint_t` in `runtime/c11/prpl_cluster.c`:
    //   0: magic (u32), 4: fn_id (u32), 8: state_id (u32), 12: epoch (u32),
    //  16: region_len (u32), 20: parent_sha256[32], 56: trace_ctx (32B aligned to 8),
    //  88: checksum (u32), 92: region_data[4096]
    let (Some(fn_id), Some(state_id), Some(epoch), Some(region_len)) = (
        read_u32_le(bytes, 4),
        read_u32_le(bytes, 8),
        read_u32_le(bytes, 12),
        read_u32_le(bytes, 16),
    ) else {
        eprintln!(cli_message!(checkpoint_header), path);
        return 3;
    };
    let rlen = region_len as usize;
    if rlen > PRPL_CKPT_MAX_REGION || bytes.len() < 92 + rlen {
        eprintln!(cli_message!(checkpoint_region), rlen, path);
        return 3;
    }
    if u64::from(epoch) < min_epoch {
        eprintln!(cli_message!(stale_epoch), epoch, min_epoch);
        return 2;
    }
    let parent_sha_bytes = &bytes[20..52];
    let mut sha_hex = String::with_capacity(64);
    for b in parent_sha_bytes {
        use std::fmt::Write as _;
        let _ = write!(sha_hex, "{b:02x}");
    }
    if let Some(want) = expect_sha
        && want != sha_hex
    {
        eprintln!(cli_message!(checkpoint_parent), path);
        return 3;
    }
    let Some(stored_crc) = read_u32_le(bytes, 88) else {
        eprintln!(cli_message!(missing_checksum), path);
        return 3;
    };
    let expected_crc = binary_checksum(&bytes[..92 + rlen]);
    if stored_crc != expected_crc {
        eprintln!(cli_message!(checksum_mismatch), path);
        return 3;
    }
    println!(
        "Resumed PRCK checkpoint fn_id={fn_id} state_id={state_id} epoch={epoch} region_bytes={rlen} parent_sha256={}",
        &sha_hex[..12]
    );
    0
}

fn resume_json_checkpoint(raw: &str, path: &str, min_epoch: u64, expect_sha: Option<&str>) -> u8 {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        eprintln!(cli_message!(checkpoint_json), path);
        return 3;
    };
    let fn_id = val["fn_id"].as_u64().unwrap_or(0);
    let state_id = val["state_id"].as_u64().unwrap_or(0);
    let epoch = val["epoch"].as_u64().unwrap_or(0);
    let sha = val["parent_sha256"].as_str().unwrap_or("");
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        eprintln!(cli_message!(invalid_parent), path);
        return 3;
    }
    if epoch < min_epoch {
        eprintln!(cli_message!(stale_epoch), epoch, min_epoch);
        return 2;
    }
    if let Some(want) = expect_sha
        && want != sha
    {
        eprintln!(cli_message!(checkpoint_parent), path);
        return 3;
    }
    if !verified_region(&val, path, fn_id, state_id, epoch, sha) {
        return 3;
    }
    if let Some(prog_rel) = val.get("program_path").and_then(serde_json::Value::as_str) {
        return execute_resumed_program(path, prog_rel, &val, sha, state_id);
    }

    println!(
        "Resumed checkpoint fn_id={fn_id} state_id={state_id} epoch={epoch} parent_sha256={}",
        &sha[..12]
    );
    0
}

fn verified_region(
    val: &serde_json::Value,
    path: &str,
    fn_id: u64,
    state_id: u64,
    epoch: u64,
    sha: &str,
) -> bool {
    if let Some(state) = val.get("state_json")
        && val.get("region_pages") != Some(state)
    {
        eprintln!(cli_message!(checkpoint_state_mismatch), path);
        return false;
    }
    if let Some(stored_crc) = val.get("checksum") {
        let region_canon = val["region_pages"].to_string();
        #[allow(clippy::cast_possible_truncation)]
        let calc = u64::from(
            fnv1a_32(region_canon.as_bytes()) ^ (fn_id as u32) ^ (state_id as u32) ^ (epoch as u32),
        );
        if Some(calc) != stored_crc.as_u64() {
            eprintln!(cli_message!(region_checksum), path);
            return false;
        }
    }
    let key = checkpoint_key();
    if let Some(digest) = val.get("integrity_sha256") {
        let key = key.as_deref().map(std::ffi::OsStr::as_encoded_bytes);
        let calc = compute_checkpoint_integrity(fn_id, state_id, epoch, sha, val, key);
        if digest.as_str() != Some(calc.as_str()) {
            eprintln!(cli_message!(integrity_checksum), path);
            return false;
        }
    } else if val.get("program_path").is_some() && (key.is_some() || val.get("checksum").is_none())
    {
        eprintln!(cli_message!(missing_digest), path);
        return false;
    }
    true
}

fn is_safe_prpl_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let mut h = Sha256::new();
        h.update(key);
        k[..32].copy_from_slice(&h.finalize());
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let digest = outer.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn compute_checkpoint_integrity(
    fn_id: u64,
    state_id: u64,
    epoch: u64,
    parent_sha: &str,
    val: &serde_json::Value,
    key: Option<&[u8]>,
) -> String {
    let prog = val
        .get("program_path")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let rfn = val
        .get("resume_fn")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("resume_stage");
    let canonical = format!(
        "{fn_id}:{state_id}:{epoch}:{parent_sha}:{prog}:{rfn}:{}",
        val["region_pages"]
    );
    if let Some(key) = key {
        return hmac_sha256_hex(key, canonical.as_bytes());
    }
    sha256_hex(canonical.as_bytes())
}

fn json_val_to_prpl_expr(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => Some("null".to_owned()),
        serde_json::Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::String(s) => {
            let escaped = s
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
                .replace('{', "\\{")
                .replace('}', "\\}");
            Some(format!("\"{escaped}\""))
        }
        serde_json::Value::Array(arr) => {
            let mut items = Vec::with_capacity(arr.len());
            for it in arr {
                items.push(json_val_to_prpl_expr(it)?);
            }
            Some(format!("[{}]", items.join(", ")))
        }
        serde_json::Value::Object(map) => {
            let mut fields = Vec::with_capacity(map.len());
            for (k, val) in map {
                if !is_safe_prpl_ident(k) {
                    return None;
                }
                fields.push(format!("{k}: {}", json_val_to_prpl_expr(val)?));
            }
            Some(format!("{{ {} }}", fields.join(", ")))
        }
    }
}

fn load_verified_resume_source(
    ckpt_dir: &Path,
    prog_rel: &str,
    expected_sha: &str,
) -> Result<(std::path::PathBuf, String), u8> {
    let rel_p = Path::new(prog_rel);
    if rel_p.is_absolute()
        || rel_p
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        eprintln!(cli_message!(unsafe_program_path), prog_rel);
        return Err(3);
    }
    let prog_path = ckpt_dir.join(rel_p);
    if let (Ok(canon_dir), Ok(canon_prog)) =
        (fs::canonicalize(ckpt_dir), fs::canonicalize(&prog_path))
        && !canon_prog.starts_with(&canon_dir)
    {
        eprintln!(cli_message!(program_path_escape), prog_rel);
        return Err(3);
    }
    let Ok(src) = fs::read_to_string(&prog_path) else {
        eprintln!(cli_message!(checkpoint_program_read), prog_path.display());
        return Err(3);
    };
    let actual_sha = sha256_hex(src.as_bytes());
    if actual_sha != expected_sha {
        eprintln!(
            cli_message!(program_digest),
            prog_path.display(),
            &expected_sha[..12],
            &actual_sha[..12]
        );
        return Err(3);
    }
    Ok((prog_path, src))
}

fn execute_resumed_program(
    ckpt_path: &str,
    prog_rel: &str,
    val: &serde_json::Value,
    expected_sha: &str,
    state_id: u64,
) -> u8 {
    let ckpt_dir = Path::new(ckpt_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (prog_path, src) = match load_verified_resume_source(ckpt_dir, prog_rel, expected_sha) {
        Ok(ok) => ok,
        Err(code) => return code,
    };
    let resume_fn = val
        .get("resume_fn")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("resume_stage");
    if !is_safe_prpl_ident(resume_fn) {
        eprintln!(cli_message!(unsafe_resume_function), resume_fn, ckpt_path);
        return 3;
    }
    let driver = if val.get("state_json").is_some() {
        let Some(state_expr) = json_val_to_prpl_expr(&val["region_pages"]) else {
            eprintln!(cli_message!(checkpoint_state), ckpt_path);
            return 3;
        };
        format!("{src}\nprint({resume_fn}({state_expr}))\n")
    } else {
        let acc = val["region_pages"]["acc"].as_i64().unwrap_or(0);
        format!("{src}\nprint({resume_fn}({state_id}, {acc}))\n")
    };
    let parsed = parse(&driver, &prog_path.display().to_string());
    if !parsed.diags.is_empty() {
        eprintln!("{}", parsed.diags[0]);
        return 3;
    }
    let out = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: ckpt_dir.to_path_buf(),
            ..VmConfig::default()
        },
    );
    if out.exit_code != 0 {
        if let Some(f) = out.fault {
            eprintln!(
                prpl_diag::error_text!(error_with_context),
                f.code, f.message
            );
        }
        return u8::try_from(out.exit_code).unwrap_or(2);
    }
    print!("{}", out.stdout);
    0
}

pub(crate) fn cmd_resume(args: &[String]) -> u8 {
    let Some(path) = find_positional(args) else {
        eprintln!(cli_message!(resume_usage));
        return 3;
    };
    let min_epoch: u64 = find_flag_value(args, "--min-epoch")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let expect_sha = find_flag_value(args, "--expect-sha256");

    let Ok(bytes) = fs::read(path) else {
        eprintln!(cli_message!(checkpoint_read), path);
        return 3;
    };
    if read_u32_le(&bytes, 0) == Some(PRPL_CKPT_MAGIC) {
        return resume_binary_prck(&bytes, path, min_epoch, expect_sha);
    }
    let Ok(raw) = String::from_utf8(bytes) else {
        eprintln!(cli_message!(checkpoint_binary), path);
        return 3;
    };
    resume_json_checkpoint(&raw, path, min_epoch, expect_sha)
}
