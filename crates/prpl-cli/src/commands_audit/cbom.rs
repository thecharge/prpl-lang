//! Hypergraph- and AST-backed `CycloneDX` 1.6 CBOM asset collector (`prpl audit --cbom`, `prpl sec --cbom`).
//!
//! Uses `prpl_query::index_prpl_source` hyperedges and `prpl_syntax::AstVisitor` rather than
//! raw substring scanning, so comments never cause false positives.

use prpl_diag::{Diagnostic, Severity};
use prpl_query::HyperGraph;
use prpl_syntax::ast::{Expr, Program, StrPart};
use prpl_syntax::visitor::{self, AstVisitor};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy)]
pub(crate) enum CbomTarget<'a> {
    Stdout,
    File(&'a str),
}

pub(crate) fn parse_cbom_flag(args: &[String]) -> Option<CbomTarget<'_>> {
    let pos = args.iter().position(|a| a == "--cbom")?;
    let next = args.get(pos + 1).map(String::as_str);
    match next {
        Some(p) if !p.starts_with('-') => Some(CbomTarget::File(p)),
        _ => Some(CbomTarget::Stdout),
    }
}

struct CbomRule {
    tokens: &'static [&'static str],
    bom_ref: &'static str,
    name: &'static str,
    primitive: &'static str,
    param_set: &'static str,
    oid: &'static str,
    nist_level: u8,
    usg_status: &'static str,
}

const CBOM_RULES: &[CbomRule] = &[
    CbomRule {
        tokens: &["mlkem1024", "ml_kem_1024"],
        bom_ref: "crypto/ml-kem-1024",
        name: "ML-KEM-1024",
        primitive: "kem",
        param_set: "1024",
        oid: "2.16.840.1.101.3.4.4.3",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["mlkem768", "ml_kem_768"],
        bom_ref: "crypto/ml-kem-768",
        name: "ML-KEM-768",
        primitive: "kem",
        param_set: "768",
        oid: "2.16.840.1.101.3.4.4.2",
        nist_level: 3,
        usg_status: "nist-approved",
    },
    CbomRule {
        tokens: &["x25519_mlkem768"],
        bom_ref: "crypto/x25519-ml-kem-768",
        name: "X25519MLKEM768",
        primitive: "kem",
        param_set: "768",
        oid: "1.3.6.1.4.1.22554.5.7.1",
        nist_level: 3,
        usg_status: "hybrid-transition",
    },
    CbomRule {
        tokens: &["p384_mlkem1024"],
        bom_ref: "crypto/secp384r1-ml-kem-1024",
        name: "SecP384r1MLKEM1024",
        primitive: "kem",
        param_set: "1024",
        oid: "1.3.6.1.4.1.22554.5.7.2",
        nist_level: 5,
        usg_status: "hybrid-transition",
    },
    CbomRule {
        tokens: &["mldsa87", "ml_dsa_87"],
        bom_ref: "crypto/ml-dsa-87",
        name: "ML-DSA-87",
        primitive: "signature",
        param_set: "87",
        oid: "2.16.840.1.101.3.4.3.19",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["mldsa65", "ml_dsa_65"],
        bom_ref: "crypto/ml-dsa-65",
        name: "ML-DSA-65",
        primitive: "signature",
        param_set: "65",
        oid: "2.16.840.1.101.3.4.3.18",
        nist_level: 3,
        usg_status: "nist-approved",
    },
    CbomRule {
        tokens: &["slh_dsa_256f"],
        bom_ref: "crypto/slh-dsa-shake-256f",
        name: "SLH-DSA-SHAKE-256f",
        primitive: "signature",
        param_set: "256f",
        oid: "2.16.840.1.101.3.4.3.31",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["lms_sha256_192"],
        bom_ref: "crypto/lms-sha256-192",
        name: "LMS-SHA256/192",
        primitive: "signature",
        param_set: "192",
        oid: "1.2.840.113549.1.9.16.3.17",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["ed25519"],
        bom_ref: "crypto/ed25519",
        name: "Ed25519",
        primitive: "signature",
        param_set: "25519",
        oid: "1.3.101.112",
        nist_level: 0,
        usg_status: "deprecated-2027",
    },
    CbomRule {
        tokens: &["x25519"],
        bom_ref: "crypto/x25519",
        name: "X25519",
        primitive: "key-agree",
        param_set: "25519",
        oid: "1.3.101.110",
        nist_level: 0,
        usg_status: "deprecated-2028",
    },
    CbomRule {
        tokens: &["aes256_gcm", "aes256gcm", "aes_256_gcm"],
        bom_ref: "crypto/aes-256-gcm",
        name: "AES-256-GCM",
        primitive: "ae",
        param_set: "256",
        oid: "2.16.840.1.101.3.4.1.46",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["chacha20"],
        bom_ref: "crypto/chacha20-poly1305",
        name: "ChaCha20-Poly1305",
        primitive: "ae",
        param_set: "256",
        oid: "1.2.840.113549.1.9.16.3.18",
        nist_level: 3,
        usg_status: "nist-approved",
    },
    CbomRule {
        tokens: &["sha256", "sha_256"],
        bom_ref: "crypto/sha-256",
        name: "SHA-256",
        primitive: "hash",
        param_set: "256",
        oid: "2.16.840.1.101.3.4.2.1",
        nist_level: 2,
        usg_status: "nist-approved",
    },
    CbomRule {
        tokens: &["blake3"],
        bom_ref: "crypto/blake3",
        name: "BLAKE3",
        primitive: "hash",
        param_set: "256",
        oid: "1.3.6.1.4.1.54392.5.1636",
        nist_level: 3,
        usg_status: "modern-approved",
    },
    CbomRule {
        tokens: &["pbkdf2"],
        bom_ref: "crypto/pbkdf2",
        name: "PBKDF2",
        primitive: "kdf",
        param_set: "hmac-sha256",
        oid: "1.2.840.113549.1.5.12",
        nist_level: 2,
        usg_status: "nist-approved",
    },
    CbomRule {
        tokens: &["sha3_256"],
        bom_ref: "crypto/sha3-256",
        name: "SHA3-256",
        primitive: "hash",
        param_set: "256",
        oid: "2.16.840.1.101.3.4.2.8",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        tokens: &["sha3_512"],
        bom_ref: "crypto/sha3-512",
        name: "SHA3-512",
        primitive: "hash",
        param_set: "512",
        oid: "2.16.840.1.101.3.4.2.10",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
];

fn dotted_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => Some(format!("{}.{field}", dotted_name(value)?)),
        _ => None,
    }
}

struct AstCryptoCollector {
    callees: BTreeSet<String>,
    uses_tls: bool,
}

impl AstVisitor for AstCryptoCollector {
    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Call { callee, .. } => {
                if let Some(name) = dotted_name(callee) {
                    let lower = name.to_ascii_lowercase();
                    if lower.contains("serve_tls") || lower.contains("tls_") {
                        self.uses_tls = true;
                    }
                    self.callees.insert(lower);
                }
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Literal(lit) = part {
                        let lower = lit.to_ascii_lowercase();
                        if lower.contains("https://")
                            || lower.contains("sslmode=require")
                            || lower.contains("sslmode=verify-ca")
                            || lower.contains("sslmode=verify-full")
                        {
                            self.uses_tls = true;
                        }
                    }
                }
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
        visitor::walk_expr(self, expr);
    }
}

fn extract_hypergraph_callees(graph: &HyperGraph) -> BTreeSet<String> {
    let mut callees = BTreeSet::new();
    for edge in graph.edges() {
        let mut is_call = false;
        for nid in &edge.nodes {
            let Some(key) = graph
                .node_key(nid)
                .and_then(|b| std::str::from_utf8(b).ok())
            else {
                continue;
            };
            if key == "idx:call" {
                is_call = true;
            } else if is_call && let Some(callee) = key.strip_prefix("callee:") {
                callees.insert(callee.to_ascii_lowercase());
            }
        }
    }
    callees
}

fn rule_matches_callee(rule: &CbomRule, callee: &str) -> bool {
    if rule.bom_ref == "crypto/x25519" && callee.contains("mlkem") {
        return false;
    }
    if rule.bom_ref == "crypto/sha-256" && callee.contains("lms_sha256") {
        return false;
    }
    rule.tokens.iter().any(|tok| callee.contains(tok))
}

fn scan_prpl_file(
    path: &Path,
    found: &mut BTreeMap<&'static str, (BTreeSet<String>, &'static CbomRule)>,
    tls_files: &mut BTreeSet<String>,
) {
    let Ok(src) = fs::read_to_string(path) else {
        return;
    };
    let label = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("src.prpl");
    let mut graph = HyperGraph::new();
    let _ = prpl_query::index_prpl_source(&mut graph, label, &src);

    let parsed = prpl_syntax::parse(&src, label);
    let mut collector = AstCryptoCollector {
        callees: extract_hypergraph_callees(&graph),
        uses_tls: false,
    };
    collect_from_program(&parsed.program, &mut collector);

    for rule in CBOM_RULES {
        if collector
            .callees
            .iter()
            .any(|c| rule_matches_callee(rule, c))
        {
            found
                .entry(rule.bom_ref)
                .or_insert_with(|| (BTreeSet::new(), rule))
                .0
                .insert(label.to_owned());
        }
    }
    if collector.uses_tls
        || collector
            .callees
            .iter()
            .any(|c| c.contains("serve_tls") || c.contains("tls_"))
    {
        tls_files.insert(label.to_owned());
    }
}

fn collect_from_program(prog: &Program, collector: &mut AstCryptoCollector) {
    visitor::walk_program(collector, prog);
}

fn collect_cbom_assets(
    target: &Path,
    found: &mut BTreeMap<&'static str, (BTreeSet<String>, &'static CbomRule)>,
    tls_files: &mut BTreeSet<String>,
) {
    if target.is_file() {
        if target.extension().and_then(|s| s.to_str()) == Some("prpl") {
            scan_prpl_file(target, found, tls_files);
        }
        return;
    }
    let Ok(entries) = fs::read_dir(target) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(name, "target" | ".git" | ".prpl") {
                collect_cbom_assets(&path, found, tls_files);
            }
        } else if path.extension().and_then(|s| s.to_str()) == Some("prpl") {
            scan_prpl_file(&path, found, tls_files);
        }
    }
}

fn build_cbom_components(target: &Path, profile: &str) -> Vec<serde_json::Value> {
    let mut found = BTreeMap::new();
    let mut tls_files = BTreeSet::new();
    collect_cbom_assets(target, &mut found, &mut tls_files);
    let mut components: Vec<serde_json::Value> = found
        .values()
        .map(|(files, rule)| {
            let file_list: Vec<&str> = files.iter().map(String::as_str).collect();
            serde_json::json!({
                "type": "cryptographic-asset",
                "bom-ref": rule.bom_ref,
                "name": rule.name,
                "cryptoProperties": {
                    "assetType": "algorithm",
                    "oid": rule.oid,
                    "algorithmProperties": {
                        "primitive": rule.primitive,
                        "parameterSetIdentifier": rule.param_set,
                        "nistQuantumSecurityLevel": rule.nist_level,
                    }
                },
                "properties": [
                    { "name": "prpl:usg_2026_status", "value": rule.usg_status },
                    { "name": "prpl:source_files", "value": file_list.join(",") }
                ]
            })
        })
        .collect();
    if !tls_files.is_empty() {
        let tls_ver = if profile == "pqc-cnsa2" {
            "1.3"
        } else {
            "1.2+"
        };
        let kem_group = if profile == "pqc-cnsa2" {
            "MLKEM1024:SecP384r1MLKEM1024"
        } else {
            "X25519MLKEM768:SecP256r1MLKEM768:SecP384r1MLKEM1024:MLKEM1024"
        };
        let usg_tls = if profile == "pqc-cnsa2" {
            "cnsa2-approved"
        } else {
            "hybrid-transition"
        };
        components.push(serde_json::json!({
            "type": "cryptographic-asset",
            "bom-ref": "protocol/tls",
            "name": format!("TLS {tls_ver}"),
            "cryptoProperties": {
                "assetType": "protocol",
                "protocolProperties": {
                    "type": "tls",
                    "version": tls_ver,
                    "cryptoRefArray": [kem_group]
                }
            },
            "properties": [
                { "name": "prpl:usg_2026_status", "value": usg_tls }
            ]
        }));
    }
    components
}

/// Emit a `CycloneDX` 1.6 CBOM document and fail closed if `findings` contains any error.
pub(crate) fn emit_cbom_document(
    target: &Path,
    root_name: &str,
    root_ver: &str,
    profile: &str,
    out_target: CbomTarget<'_>,
    findings: &[Diagnostic],
) -> u8 {
    let doc = serde_json::json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": root_name,
                "version": root_ver,
            },
            "properties": [
                { "name": "prpl:crypto_profile", "value": profile }
            ]
        },
        "components": build_cbom_components(target, profile),
    });
    let rendered = serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_owned());
    match out_target {
        CbomTarget::File(path) => {
            if fs::write(path, format!("{rendered}\n")).is_err() {
                return 3;
            }
        }
        CbomTarget::Stdout => println!("{rendered}"),
    }
    u8::from(
        findings
            .iter()
            .any(|f| f.severity == Severity::Error || f.code.starts_with('E')),
    )
}

#[cfg(test)]
#[path = "cbom_tests.rs"]
mod tests;
