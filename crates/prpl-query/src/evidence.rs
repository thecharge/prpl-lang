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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_lattice_strict_dominance_fail_closed() {
        use EvidenceLevel::{Bounded, Failed, Proved, Tested, Unknown};

        let cases = [
            (Proved, Proved, true),
            (Bounded, Proved, false),
            (Tested, Proved, false),
            (Unknown, Proved, false),
            (Failed, Proved, false),
            (Proved, Bounded, true),
            (Bounded, Bounded, true),
            (Tested, Bounded, false),
            (Unknown, Bounded, false),
            (Failed, Bounded, false),
            (Proved, Tested, true),
            (Bounded, Tested, true),
            (Tested, Tested, true),
            (Unknown, Tested, false),
            (Failed, Tested, false),
            (Proved, Unknown, true),
            (Unknown, Unknown, true),
            (Failed, Unknown, false),
            (Proved, Failed, false),
            (Failed, Failed, false),
        ];
        for (actual, required, expected) in cases {
            assert_eq!(actual.satisfies(required), expected);
        }
    }

    #[test]
    fn merkle_root_is_deterministic_and_order_independent() {
        let a = vec![
            "edge:idx:dep|file:a|file:b".to_string(),
            "edge:idx:fn|file:a|fn:main".to_string(),
            "vec:fn:main:[1,2,3]".to_string(),
        ];
        let mut b = a.clone();
        b.reverse();
        let root_a = merkle_root(&a);
        let root_b = merkle_root(&b);
        assert_eq!(root_a.len(), 64);
        assert_eq!(root_a, root_b);

        let mut c = a.clone();
        c.push("edge:idx:dep|file:b|file:c".to_string());
        assert_ne!(root_a, merkle_root(&c));
        assert_ne!(merkle_root(&[]), root_a);
        assert_eq!(merkle_root(&[]), merkle_root(&[]));
    }

    #[test]
    fn receipt_canonical_digest_changes_on_any_of_7_provenance_fields() {
        let base = EvidenceReceipt {
            kind: "gate".to_string(),
            evidence: EvidenceLevel::Proved,
            input_digest: "in_1".to_string(),
            verifier_digest: "ver_1".to_string(),
            policy_digest: "pol_1".to_string(),
            compiler_digest: "comp_1".to_string(),
            target_triple: "x86_64-unknown-linux-gnu".to_string(),
            toolchain_digest: "tool_1".to_string(),
            env_digest: "env_1".to_string(),
        };
        let d0 = base.canonical_digest();
        assert_eq!(d0.len(), 64);

        let mutations: Vec<EvidenceReceipt> = vec![
            {
                let mut r = base.clone();
                r.evidence = EvidenceLevel::Bounded;
                r
            },
            {
                let mut r = base.clone();
                r.input_digest = "in_2".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.verifier_digest = "ver_2".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.policy_digest = "pol_2".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.compiler_digest = "comp_2".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.target_triple = "aarch64-unknown-linux-musl".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.toolchain_digest = "tool_2".to_string();
                r
            },
            {
                let mut r = base.clone();
                r.env_digest = "env_2".to_string();
                r
            },
        ];
        for mutated in mutations {
            assert_ne!(d0, mutated.canonical_digest());
        }
    }
}
