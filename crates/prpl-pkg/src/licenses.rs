//! Transitive SPDX `[licenses]` policy evaluator (`E052`),
//! deterministic `THIRD_PARTY_LICENSES.txt` generator, and `CycloneDX` 1.5 SBOM exporter.

use crate::manifest::{Author, LicenseException, LicensePolicy, check_plain_english_sentences};
use prpl_diag::Diagnostic;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// One resolved dependency node checked against the active license policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseSubject {
    /// Package major-version identity (e.g. `"tls@1"`).
    pub identity: String,
    /// Exact `SemVer` version string.
    pub version: String,
    /// Explicit package owner if declared.
    pub owner: Option<String>,
    /// Declared SPDX license expression (None if unlicensed).
    pub license: Option<String>,
    /// Structured package authors.
    pub authors: Vec<Author>,
    /// Transitive dependency chain from root to this package (e.g. `["app", "net@1", "tls@1"]`).
    pub chain: Vec<String>,
    /// Optional freeze audit note if frozen.
    pub freeze_reason: Option<String>,
}

/// Audit record for an applied license exception.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppliedLicenseException {
    /// Package identity.
    pub package: String,
    /// License expression allowed by exception.
    pub license: String,
    /// Plain-English audit reason.
    pub reason: String,
}

/// Merge a workspace `[workspace.licenses]` policy with a member's `[licenses]`
/// policy without allowing the member to loosen workspace rules (`S-PKG-25`).
pub fn merge_non_loosening_license_policy(
    workspace: &LicensePolicy,
    member: &LicensePolicy,
) -> LicensePolicy {
    let allow = if workspace.allow.is_empty() {
        member.allow.clone()
    } else if member.allow.is_empty() {
        workspace.allow.clone()
    } else {
        let member_set: BTreeSet<&str> = member.allow.iter().map(String::as_str).collect();
        workspace
            .allow
            .iter()
            .filter(|lic| member_set.contains(lic.as_str()))
            .cloned()
            .collect()
    };

    let mut deny_set: BTreeSet<String> = workspace.deny.iter().cloned().collect();
    deny_set.extend(member.deny.iter().cloned());

    // Member cannot set allow_unlicensed = true if workspace forbids it.
    let allow_unlicensed = workspace.allow_unlicensed && member.allow_unlicensed;

    // Only workspace-approved exceptions (plus member exceptions when workspace has no allow/deny).
    let mut exceptions = workspace.exceptions.clone();
    if workspace.allow.is_empty() && workspace.deny.is_empty() {
        exceptions.extend(member.exceptions.iter().cloned());
    }

    LicensePolicy {
        allow,
        deny: deny_set.into_iter().collect(),
        allow_unlicensed,
        exceptions,
    }
}

/// Evaluate `[licenses]` across every direct and transitive dependency (`E052`).
/// Returns `(applied_exceptions, diagnostics)`.
pub fn evaluate_license_policy(
    policy: &LicensePolicy,
    subjects: &[LicenseSubject],
    file: &str,
) -> (Vec<AppliedLicenseException>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut applied = Vec::new();

    // Validate exception reasons first.
    let mut valid_exceptions: BTreeMap<(&str, &str), &LicenseException> = BTreeMap::new();
    for exc in &policy.exceptions {
        if exc.reason.trim().is_empty() || check_plain_english_sentences(&exc.reason).is_err() {
            diags.push(Diagnostic::error(
                "E052",
                file,
                1,
                format!("invalid license exception reason for '{}'", exc.package),
                "Each license exception requires a plain-English reason of 20 words or fewer.",
                "Write a clear reason under 20 words for this exception.",
            ));
            continue;
        }
        valid_exceptions.insert((exc.package.as_str(), exc.license.as_str()), exc);
    }

    let deny_set: BTreeSet<&str> = policy.deny.iter().map(String::as_str).collect();
    let allow_set: BTreeSet<&str> = policy.allow.iter().map(String::as_str).collect();

    for subj in subjects {
        let chain_text = subj.chain.join(" -> ");
        let Some(raw_lic) = subj.license.as_deref().filter(|s| !s.trim().is_empty()) else {
            if !policy.allow_unlicensed {
                diags.push(Diagnostic::error(
                    "E052",
                    file,
                    1,
                    format!("unlicensed dependency '{}' ({chain_text})", subj.identity),
                    "This package omits license and allow_unlicensed is false.",
                    "Replace the dependency or add an explicit SPDX license.",
                ));
            }
            continue;
        };

        if let Some(exc) = valid_exceptions.get(&(subj.identity.as_str(), raw_lic)) {
            applied.push(AppliedLicenseException {
                package: subj.identity.clone(),
                license: raw_lic.to_owned(),
                reason: exc.reason.clone(),
            });
            continue;
        }

        let Ok(expr) = spdx::Expression::parse(raw_lic) else {
            diags.push(Diagnostic::error(
                "E052",
                file,
                1,
                format!("invalid SPDX license '{raw_lic}' on '{}'", subj.identity),
                format!("Dependency chain {chain_text} has an invalid SPDX expression."),
                "Replace the dependency or fix its SPDX license field.",
            ));
            continue;
        };

        let satisfied = evaluate_spdx_expr(&expr, &allow_set, &deny_set);

        if !satisfied {
            diags.push(Diagnostic::error(
                "E052",
                file,
                1,
                format!(
                    "disallowed license '{raw_lic}' on '{}' ({chain_text})",
                    subj.identity
                ),
                "This license violates the active [licenses] allow or deny policy.",
                "Replace the package or add an audited [licenses] exception with reason.",
            ));
        }
    }

    (applied, diags)
}

fn evaluate_spdx_expr(
    expr: &spdx::Expression,
    allow_set: &BTreeSet<&str>,
    deny_set: &BTreeSet<&str>,
) -> bool {
    expr.evaluate(|req| {
        if let Some(lic_id) = req.license.id() {
            let id = lic_id.name;
            !deny_set.contains(id) && (allow_set.is_empty() || allow_set.contains(id))
        } else {
            // Non-standard LicenseRef-* must be explicitly allowlisted (and not denied).
            let custom = req.license.to_string();
            !deny_set.contains(custom.as_str()) && allow_set.contains(custom.as_str())
        }
    })
}

/// Generate deterministic `THIRD_PARTY_LICENSES.txt` attribution text.
pub fn render_third_party_licenses(
    subjects: &[LicenseSubject],
    applied_exceptions: &[AppliedLicenseException],
) -> String {
    let mut sorted: Vec<&LicenseSubject> = subjects.iter().collect();
    sorted.sort_by(|a, b| a.identity.cmp(&b.identity).then(a.version.cmp(&b.version)));

    let exc_map: BTreeMap<&str, &str> = applied_exceptions
        .iter()
        .map(|e| (e.package.as_str(), e.reason.as_str()))
        .collect();

    let mut out = String::from("PRPL Third-Party Licenses\n=========================\n");
    for s in sorted {
        let lic = s.license.as_deref().unwrap_or("UNLICENSED");
        let owner = s.owner.as_deref().unwrap_or("unknown");
        let _ = writeln!(
            out,
            "\n- {} {} | license: {} | owner: {}",
            s.identity, s.version, lic, owner
        );
        if let Some(reason) = exc_map.get(s.identity.as_str()) {
            let _ = writeln!(out, "  exception-reason: {reason}");
        }
        if let Some(reason) = &s.freeze_reason {
            let _ = writeln!(out, "  freeze-reason: {reason}");
        }
    }
    out
}

/// Generate a deterministic `CycloneDX` 1.5 JSON SBOM covering licenses, owners,
/// authors, and audited freeze/exception properties.
pub fn render_cyclonedx_sbom(
    root_name: &str,
    root_version: &str,
    subjects: &[LicenseSubject],
    applied_exceptions: &[AppliedLicenseException],
) -> String {
    let exc_map: BTreeMap<&str, &str> = applied_exceptions
        .iter()
        .map(|e| (e.package.as_str(), e.reason.as_str()))
        .collect();

    let mut sorted: Vec<&LicenseSubject> = subjects.iter().collect();
    sorted.sort_by(|a, b| a.identity.cmp(&b.identity).then(a.version.cmp(&b.version)));

    let components: Vec<serde_json::Value> = sorted
        .into_iter()
        .map(|s| {
            let mut props = Vec::new();
            if let Some(owner) = &s.owner {
                props.push(serde_json::json!({"name": "prpl:owner", "value": owner}));
            }
            if let Some(reason) = exc_map.get(s.identity.as_str()) {
                props.push(serde_json::json!({"name": "prpl:license_exception", "value": reason}));
            }
            if let Some(reason) = &s.freeze_reason {
                props.push(serde_json::json!({"name": "prpl:freeze_reason", "value": reason}));
            }
            let licenses = s.license.as_ref().map_or_else(Vec::new, |expr| {
                vec![serde_json::json!({"expression": expr})]
            });
            let author = s
                .authors
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            serde_json::json!({
                "type": "library",
                "name": s.identity,
                "version": s.version,
                "author": author,
                "licenses": licenses,
                "properties": props
            })
        })
        .collect();

    let sbom = serde_json::json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": root_name,
                "version": root_version
            }
        },
        "components": components
    });
    serde_json::to_string_pretty(&sbom).unwrap_or_else(|_| "{}".to_owned())
}
