//! Typed 5-state evidence lattice, receipts, and deterministic Merkle snapshot roots (Task 6.2).

use sha2::{Digest, Sha256};

/// Fail-closed 5-state verification evidence lattice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(not(target_arch = "wasm32"), serde(rename_all = "snake_case"))]
pub enum EvidenceLevel {
    /// Formally proved or exhaustively verified with zero gaps.
    Proved,
    /// Verified within explicit finite bounds (e.g. bounded model check or budget).
    Bounded,
    /// Verified by empirical test suites / gates, with remaining unproved surface.
    Tested,
    /// No verification evidence available; fails closed for any positive requirement.
    Unknown,
    /// Verification failed; fails closed for every requirement.
    Failed,
}

impl EvidenceLevel {
    /// Fail-closed gate dominance check: returns `true` iff `self` satisfies `required`.
    ///
    /// - `Proved` requires `Proved`.
    /// - `Bounded` accepts `Proved | Bounded`.
    /// - `Tested` accepts `Proved | Bounded | Tested`.
    /// - `Unknown` and `Failed` never satisfy `Tested`, `Bounded`, or `Proved`.
    #[must_use]
    pub const fn satisfies(self, required: Self) -> bool {
        match required {
            Self::Proved => matches!(self, Self::Proved),
            Self::Bounded => matches!(self, Self::Proved | Self::Bounded),
            Self::Tested => matches!(self, Self::Proved | Self::Bounded | Self::Tested),
            Self::Unknown => matches!(
                self,
                Self::Proved | Self::Bounded | Self::Tested | Self::Unknown
            ),
            Self::Failed => false,
        }
    }
}

/// Content-addressed verification receipt binding an [`EvidenceLevel`] to all 7 provenance fields.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct EvidenceReceipt {
    /// Logical kind of check or gate (e.g. `release_plan`, `formal_smt`, `snapshot`).
    pub kind: String,
    /// Achieved evidence level.
    pub evidence: EvidenceLevel,
    /// Digest of the verified input artifact or transitive closure (field 1/7).
    pub input_digest: String,
    /// Digest of the verifier implementation binary or script (field 2/7).
    pub verifier_digest: String,
    /// Digest of the verification policy or rule configuration (field 3/7).
    pub policy_digest: String,
    /// Digest of the compiler binary (field 4/7).
    pub compiler_digest: String,
    /// Target triple (e.g. `x86_64-unknown-linux-gnu`) (field 5/7).
    pub target_triple: String,
    /// Digest of the toolchain version/environment (field 6/7).
    pub toolchain_digest: String,
    /// Digest of the resolved environment variables (field 7/7).
    pub env_digest: String,
}

impl EvidenceReceipt {
    /// Compute a canonical SHA-256 digest over `kind`, `evidence`, and all 7 provenance fields.
    #[must_use]
    pub fn canonical_digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"receipt:v2:");
        for part in [
            self.kind.as_str(),
            evidence_tag(self.evidence),
            self.input_digest.as_str(),
            self.verifier_digest.as_str(),
            self.policy_digest.as_str(),
            self.compiler_digest.as_str(),
            self.target_triple.as_str(),
            self.toolchain_digest.as_str(),
            self.env_digest.as_str(),
        ] {
            h.update((part.len() as u64).to_le_bytes());
            h.update(part.as_bytes());
        }
        format!("{:x}", h.finalize())
    }
}

/// Typed fail-closed error returned by canonical [`EvidenceReceipt`] parsing and verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiptError {
    /// Input JSON could not be parsed or is not a JSON object.
    InvalidJson,
    /// Input file could not be read.
    IoRead,
    /// Required provenance or identity field is missing.
    MissingField(&'static str),
    /// Evidence level string is not in the 5-state lattice.
    InvalidEvidence,
    /// Evidence level does not satisfy the minimum `Tested` gate requirement.
    InsufficientEvidence(EvidenceLevel),
    /// Neither embedded `receipt_digest` nor explicit `expected_digest` was provided.
    MissingDigest,
    /// Embedded or expected digest does not match canonical `EvidenceReceipt::canonical_digest()`.
    DigestMismatch,
}

impl std::fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson => f.write_str("invalid receipt JSON"),
            Self::IoRead => f.write_str("failed to read receipt input"),
            Self::MissingField(field) => write!(f, "missing required receipt field: {field}"),
            Self::InvalidEvidence => f.write_str("invalid evidence level"),
            Self::InsufficientEvidence(ev) => {
                write!(
                    f,
                    "evidence '{}' does not satisfy tested",
                    evidence_tag(*ev)
                )
            }
            Self::MissingDigest => f.write_str("missing receipt_digest to verify"),
            Self::DigestMismatch => f.write_str("receipt_digest mismatch"),
        }
    }
}

impl std::error::Error for ReceiptError {}

/// Compute the canonical SHA-256 receipt key for an [`EvidenceReceipt`].
#[must_use]
pub fn compute_receipt_key(receipt: &EvidenceReceipt) -> String {
    receipt.canonical_digest()
}

/// Parse an [`EvidenceLevel`] from a case-insensitive string, failing closed on unknown values.
pub fn parse_evidence_level(raw: &str) -> Result<EvidenceLevel, ReceiptError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "proved" => Ok(EvidenceLevel::Proved),
        "bounded" => Ok(EvidenceLevel::Bounded),
        "tested" => Ok(EvidenceLevel::Tested),
        "unknown" => Ok(EvidenceLevel::Unknown),
        "failed" => Ok(EvidenceLevel::Failed),
        _ => Err(ReceiptError::InvalidEvidence),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn json_str_first(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> String {
    for &key in keys {
        if let Some(val) = obj.get(key).and_then(serde_json::Value::as_str) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
impl EvidenceReceipt {
    /// Construct a canonical [`EvidenceReceipt`] from a JSON object (canonical, task, or pipeline schema).
    pub fn from_json_value(val: &serde_json::Value) -> Result<Self, ReceiptError> {
        let obj = val.as_object().ok_or(ReceiptError::InvalidJson)?;
        let kind = json_str_first(obj, &["kind", "task", "purpose"]);
        if kind.is_empty() {
            return Err(ReceiptError::MissingField("kind"));
        }
        let raw_ev = json_str_first(obj, &["evidence"]);
        if raw_ev.is_empty() {
            return Err(ReceiptError::MissingField("evidence"));
        }
        let evidence = parse_evidence_level(&raw_ev)?;
        let input_digest = json_str_first(
            obj,
            &[
                "input_digest",
                "closure_digest",
                "input_closure_sha256",
                "inputs",
            ],
        );
        if input_digest.is_empty() {
            return Err(ReceiptError::MissingField("input_digest"));
        }
        let toolchain_digest = json_str_first(obj, &["toolchain_digest"]);
        let compiler_digest = json_str_first(obj, &["compiler_digest", "compiler_sha256"]);
        let compiler_digest = if compiler_digest.is_empty() {
            toolchain_digest.clone()
        } else {
            compiler_digest
        };
        Ok(Self {
            kind,
            evidence,
            input_digest,
            verifier_digest: json_str_first(obj, &["verifier_digest", "archive"]),
            policy_digest: json_str_first(obj, &["policy_digest", "method"]),
            compiler_digest,
            target_triple: json_str_first(obj, &["target_triple", "target"]),
            toolchain_digest,
            env_digest: json_str_first(obj, &["env_digest"]),
        })
    }
}

/// Compute the canonical [`EvidenceReceipt`] SHA-256 key from a JSON string.
#[cfg(not(target_arch = "wasm32"))]
pub fn compute_receipt_key_from_json(raw_json: &str) -> Result<String, ReceiptError> {
    let val: serde_json::Value =
        serde_json::from_str(raw_json).map_err(|_| ReceiptError::InvalidJson)?;
    let receipt = EvidenceReceipt::from_json_value(&val)?;
    Ok(compute_receipt_key(&receipt))
}

/// Verify a JSON receipt against its embedded `receipt_digest` and/or an explicit `expected_digest`.
///
/// Fails closed if JSON is malformed, required fields are missing, `evidence` does not satisfy
/// `Tested`, no digest is available to verify, or the recomputed canonical digest differs.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_receipt_json(
    raw_json: &str,
    expected_digest: Option<&str>,
) -> Result<String, ReceiptError> {
    let val: serde_json::Value =
        serde_json::from_str(raw_json).map_err(|_| ReceiptError::InvalidJson)?;
    let receipt = EvidenceReceipt::from_json_value(&val)?;
    if !receipt.evidence.satisfies(EvidenceLevel::Tested) {
        return Err(ReceiptError::InsufficientEvidence(receipt.evidence));
    }
    let actual = compute_receipt_key(&receipt);
    let embedded = val
        .as_object()
        .and_then(|o| o.get("receipt_digest"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if embedded.is_none() && expected_digest.is_none() {
        return Err(ReceiptError::MissingDigest);
    }
    if let Some(emb) = embedded
        && emb != actual
    {
        return Err(ReceiptError::DigestMismatch);
    }
    if let Some(exp) = expected_digest
        && exp.trim() != actual
    {
        return Err(ReceiptError::DigestMismatch);
    }
    Ok(actual)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_json_input(arg: &str) -> Result<String, ReceiptError> {
    let trimmed = arg.trim();
    if trimmed.starts_with('{') {
        return Ok(trimmed.to_string());
    }
    let path = trimmed.strip_prefix('@').unwrap_or(trimmed);
    std::fs::read_to_string(path).map_err(|_| ReceiptError::IoRead)
}

/// Compute the canonical receipt key from inline JSON or a file path (`@path` or `path`).
#[cfg(not(target_arch = "wasm32"))]
pub fn compute_receipt_key_from_input(arg: &str) -> Result<String, ReceiptError> {
    let raw = read_json_input(arg)?;
    compute_receipt_key_from_json(&raw)
}

/// Verify a receipt from inline JSON or a file path (`@path` or `path`).
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_receipt_input(
    arg: &str,
    expected_digest: Option<&str>,
) -> Result<String, ReceiptError> {
    let raw = read_json_input(arg)?;
    verify_receipt_json(&raw, expected_digest)
}

/// Compute a deterministic SHA-256 binary Merkle tree root over sorted canonical leaf strings.
#[must_use]
pub fn merkle_root(leaves: &[String]) -> String {
    if leaves.is_empty() {
        return hex_digest(Sha256::digest(b"prpl-merkle-empty-v1"));
    }
    let mut sorted: Vec<&str> = leaves.iter().map(String::as_str).collect();
    sorted.sort_unstable();

    let mut level: Vec<[u8; 32]> = sorted
        .into_iter()
        .map(|leaf| {
            let mut h = Sha256::new();
            h.update(b"leaf:");
            h.update(leaf.as_bytes());
            h.finalize().into()
        })
        .collect();

    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut i = 0;
        while i < level.len() {
            let left = level[i];
            let right = if i + 1 < level.len() {
                level[i + 1]
            } else {
                left
            };
            let mut h = Sha256::new();
            h.update(b"node:");
            h.update(left);
            h.update(right);
            next.push(h.finalize().into());
            i += 2;
        }
        level = next;
    }
    hex_digest(level[0])
}

const fn evidence_tag(level: EvidenceLevel) -> &'static str {
    match level {
        EvidenceLevel::Proved => "proved",
        EvidenceLevel::Bounded => "bounded",
        EvidenceLevel::Tested => "tested",
        EvidenceLevel::Unknown => "unknown",
        EvidenceLevel::Failed => "failed",
    }
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
