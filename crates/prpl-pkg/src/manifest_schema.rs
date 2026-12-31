//! Strict `pkg.toml` schema validation with spelling suggestions (`PKG1`, `PKG2`, `PKG3`).

use semver::{Version, VersionReq};

const TOP_KEYS: &[&str] = &[
    "auth",
    "build",
    "capabilities",
    "compliance",
    "dependencies",
    "freeze",
    "graph",
    "licenses",
    "lsp",
    "memory",
    "mirrors",
    "mutation",
    "ntp",
    "package",
    "policy",
    "quality",
    "registries",
    "release",
    "security",
    "spell",
    "ui",
    "workspace",
];

const PACKAGE_KEYS: &[&str] = &[
    "authors",
    "categories",
    "deprecated",
    "description",
    "edition",
    "entry",
    "exclude",
    "homepage",
    "include",
    "keywords",
    "level",
    "license",
    "license_file",
    "maintainers",
    "name",
    "owner",
    "provenance",
    "prpl",
    "readme",
    "repository",
    "version",
];

const AUTHOR_KEYS: &[&str] = &["email", "name", "role", "url"];
const PROVENANCE_KEYS: &[&str] = &["require_clean_git", "signing"];
const RELEASE_KEYS: &[&str] = &[
    "auto_version",
    "changelog",
    "channels",
    "default_branch",
    "prerelease_branches",
    "release_branches",
    "sign_tags",
    "tag_format",
];
const LICENSES_KEYS: &[&str] = &["allow", "allow_unlicensed", "deny", "exceptions"];
const EXCEPTION_KEYS: &[&str] = &["license", "package", "reason"];
const MEMORY_KEYS: &[&str] = &[
    "isolation",
    "limit",
    "pointer_bits",
    "preferred",
    "spill_policy",
    "supported",
    "zero_storage_safe",
];
const CAPABILITIES_KEYS: &[&str] = &["env", "exec", "ffi", "fs", "gpu", "net", "stage"];
const NTP_KEYS: &[&str] = &["deadline_ms", "host", "port", "retries"];
const COMPLIANCE_KEYS: &[&str] = &[
    "format",
    "max_complexity",
    "max_escape_hatches",
    "max_file_lines",
    "max_fn_lines",
    "max_nesting",
    "max_params",
    "min_coverage",
    "min_mutation_score",
    "secrets",
    "taint",
    "weak_crypto",
];
const DEP_KEYS: &[&str] = &[
    "branch",
    "capabilities",
    "freeze",
    "git",
    "issue",
    "package",
    "path",
    "reason",
    "registry",
    "release",
    "rev",
    "subdir",
    "tag",
    "version",
    "workspace",
];
const FREEZE_KEYS: &[&str] = &["issue", "package", "reason", "version"];
const AUTH_KEYS: &[&str] = &[
    "ssh_key_env",
    "tls_ca_env",
    "tls_cert_env",
    "tls_key_env",
    "token_env",
];
const REGISTRY_KEYS: &[&str] = &[
    "keyring_service",
    "mirror_tarball",
    "rekor_url",
    "rekor_verify",
    "require_signature",
    "scope",
    "tls_ca_env",
    "tls_cert_env",
    "tls_key_env",
    "token_env",
    "trusted_pubkeys",
    "url",
];
const QUALITY_KEYS: &[&str] = &[
    "architecture",
    "max_cognitive_complexity",
    "max_cyclomatic_complexity",
    "max_dead_exports",
    "max_duplication_pct",
    "max_escape_hatch_density",
    "max_nesting",
    "max_sqale_rating",
    "max_unused_deps",
    "min_maintainability_index",
    "pedantic_lints",
    "profile",
];
const ARCH_KEYS: &[&str] = &["deny_cycles", "layers", "rules"];
const ARCH_RULE_KEYS: &[&str] = &["allow", "deny", "from", "reason"];
const BUILD_KEYS: &[&str] = &["backend", "board", "drivers"];
const SECURITY_KEYS: &[&str] = &["crypto_profile"];
const POLICY_KEYS: &[&str] = &["baseline_file", "dir", "overlays", "strict_ratchet"];
const SPELL_KEYS: &[&str] = &[
    "check_comments",
    "check_docs",
    "check_identifiers",
    "dictionary_file",
    "enabled",
    "exclude_paths",
    "extra_words",
    "forbidden_words",
    "ignore",
    "max_depth",
];
const MUTATION_KEYS: &[&str] = &["exclude"];
const MUTATION_EXCLUDE_KEYS: &[&str] = &["file", "line", "reason"];
const UI_KEYS: &[&str] = &["assets_dir", "contrast", "refresh_sec", "theme", "tokens"];
const WORKSPACE_KEYS: &[&str] = &[
    "compliance",
    "dependencies",
    "freeze",
    "licenses",
    "members",
];

fn toml_error_line(source: &str, err: &toml::de::Error) -> usize {
    err.span().map_or(1, |span| {
        let prefix = source.get(..span.start).unwrap_or(source);
        let prefix = if span.start == source.len() {
            prefix.trim_end()
        } else {
            prefix
        };
        prefix.as_bytes().split(|&b| b == b'\n').count().max(1)
    })
}

fn find_key_line(source: &str, section: &str, key: &str) -> usize {
    let mut in_section = section.is_empty();
    let header = format!("[{section}]");
    let array_header = format!("[[{section}]]");
    for (idx, raw) in source.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == header || trimmed == array_header;
            if section.is_empty()
                && (trimmed == format!("[{key}]") || trimmed == format!("[[{key}]]"))
            {
                return idx + 1;
            }
            continue;
        }
        if in_section
            && let Some(lhs) = trimmed.split('=').next()
            && lhs.trim() == key
        {
            return idx + 1;
        }
    }
    1
}

/// Validate raw `pkg.toml` structure against documented sections and keys (`PKG1`).
pub fn validate_raw_schema(toml_src: &str, file: &str) -> crate::PkgResult<()> {
    let val: toml::Value = toml::from_str(toml_src).map_err(|err| {
        let line = toml_error_line(toml_src, &err);
        Box::new(prpl_diag::manifest::invalid_manifest(file, line, &err))
    })?;
    let Some(root) = val.as_table() else {
        return Ok(());
    };
    check_keys(toml_src, file, "", root, TOP_KEYS)?;
    check_sections(toml_src, file, root)
}

/// Validate raw `pkg.toml` structure and core value constraints (`PKG1`, `PKG2`, `PKG3`).
pub fn validate_raw_manifest(toml_src: &str, file: &str) -> crate::PkgResult<()> {
    let val: toml::Value = toml::from_str(toml_src).map_err(|err| {
        let line = toml_error_line(toml_src, &err);
        Box::new(prpl_diag::manifest::invalid_manifest(file, line, &err))
    })?;
    let Some(root) = val.as_table() else {
        return Ok(());
    };
    check_keys(toml_src, file, "", root, TOP_KEYS)?;
    check_sections(toml_src, file, root)?;
    check_core_values(file, root)
}

fn check_sections(
    src: &str,
    file: &str,
    root: &toml::map::Map<String, toml::Value>,
) -> crate::PkgResult<()> {
    const SIMPLE_TABLES: &[(&str, &[&str])] = &[
        ("package", PACKAGE_KEYS),
        ("release", RELEASE_KEYS),
        ("licenses", LICENSES_KEYS),
        ("memory", MEMORY_KEYS),
        ("capabilities", CAPABILITIES_KEYS),
        ("ntp", NTP_KEYS),
        ("ui", UI_KEYS),
        ("compliance", COMPLIANCE_KEYS),
        ("security", SECURITY_KEYS),
        ("policy", POLICY_KEYS),
        ("build", BUILD_KEYS),
        ("spell", SPELL_KEYS),
        ("mutation", MUTATION_KEYS),
    ];
    for &(name, keys) in SIMPLE_TABLES {
        check_opt_table(src, file, root, name, keys)?;
    }
    check_nested_subtables(src, file, root)?;
    check_opt_array_tables(src, file, root, "freeze", "freeze", FREEZE_KEYS)?;
    check_dep_map(src, file, root.get("dependencies"), "dependencies")?;
    check_auth_map(src, file, root.get("auth"))?;
    check_registries_map(src, file, root.get("registries"))?;
    check_quality_section(src, file, root.get("quality"))?;
    check_workspace_section(src, file, root.get("workspace"))
}

fn check_nested_subtables(
    src: &str,
    file: &str,
    root: &toml::map::Map<String, toml::Value>,
) -> crate::PkgResult<()> {
    if let Some(pkg) = root.get("package").and_then(toml::Value::as_table) {
        check_opt_table(src, file, pkg, "provenance", PROVENANCE_KEYS)?;
        check_opt_array_tables(src, file, pkg, "authors", "package.authors", AUTHOR_KEYS)?;
        check_opt_array_tables(
            src,
            file,
            pkg,
            "maintainers",
            "package.maintainers",
            AUTHOR_KEYS,
        )?;
    }
    if let Some(lic) = root.get("licenses").and_then(toml::Value::as_table) {
        check_opt_array_tables(
            src,
            file,
            lic,
            "exceptions",
            "licenses.exceptions",
            EXCEPTION_KEYS,
        )?;
    }
    if let Some(mut_tbl) = root.get("mutation").and_then(toml::Value::as_table) {
        check_opt_array_tables(
            src,
            file,
            mut_tbl,
            "exclude",
            "mutation.exclude",
            MUTATION_EXCLUDE_KEYS,
        )?;
    }
    Ok(())
}

fn check_workspace_section(
    src: &str,
    file: &str,
    value: Option<&toml::Value>,
) -> crate::PkgResult<()> {
    let Some(ws) = value.and_then(toml::Value::as_table) else {
        return Ok(());
    };
    check_keys(src, file, "workspace", ws, WORKSPACE_KEYS)?;
    check_opt_table(src, file, ws, "compliance", COMPLIANCE_KEYS)?;
    check_opt_table(src, file, ws, "licenses", LICENSES_KEYS)?;
    check_opt_array_tables(src, file, ws, "freeze", "workspace.freeze", FREEZE_KEYS)?;
    check_dep_map(src, file, ws.get("dependencies"), "workspace.dependencies")
}

fn check_dep_map(
    src: &str,
    file: &str,
    value: Option<&toml::Value>,
    section: &str,
) -> crate::PkgResult<()> {
    let Some(deps) = value.and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for (name, spec) in deps {
        let Some(tbl) = spec.as_table() else {
            continue;
        };
        let sub = format!("{section}.{name}");
        check_keys(src, file, &sub, tbl, DEP_KEYS)?;
        if let Some(caps) = tbl.get("capabilities").and_then(toml::Value::as_table) {
            check_keys(
                src,
                file,
                &format!("{sub}.capabilities"),
                caps,
                CAPABILITIES_KEYS,
            )?;
        }
    }
    Ok(())
}

fn check_auth_map(src: &str, file: &str, value: Option<&toml::Value>) -> crate::PkgResult<()> {
    let Some(auth) = value.and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for (name, spec) in auth {
        if let Some(tbl) = spec.as_table() {
            check_keys(src, file, &format!("auth.{name}"), tbl, AUTH_KEYS)?;
        }
    }
    Ok(())
}

fn check_registries_map(
    src: &str,
    file: &str,
    value: Option<&toml::Value>,
) -> crate::PkgResult<()> {
    let Some(regs) = value.and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for (name, spec) in regs {
        if let Some(tbl) = spec.as_table() {
            check_keys(src, file, &format!("registries.{name}"), tbl, REGISTRY_KEYS)?;
        }
    }
    Ok(())
}

fn check_quality_section(
    src: &str,
    file: &str,
    value: Option<&toml::Value>,
) -> crate::PkgResult<()> {
    let Some(q) = value.and_then(toml::Value::as_table) else {
        return Ok(());
    };
    check_keys(src, file, "quality", q, QUALITY_KEYS)?;
    if let Some(arch) = q.get("architecture").and_then(toml::Value::as_table) {
        check_keys(src, file, "quality.architecture", arch, ARCH_KEYS)?;
        check_opt_array_tables(
            src,
            file,
            arch,
            "rules",
            "quality.architecture.rules",
            ARCH_RULE_KEYS,
        )?;
    }
    Ok(())
}

fn check_opt_table(
    src: &str,
    file: &str,
    parent: &toml::map::Map<String, toml::Value>,
    key: &str,
    allowed: &[&str],
) -> crate::PkgResult<()> {
    if let Some(tbl) = parent.get(key).and_then(toml::Value::as_table) {
        check_keys(src, file, key, tbl, allowed)?;
    }
    Ok(())
}

fn check_opt_array_tables(
    src: &str,
    file: &str,
    parent: &toml::map::Map<String, toml::Value>,
    key: &str,
    section: &str,
    allowed: &[&str],
) -> crate::PkgResult<()> {
    let Some(arr) = parent.get(key).and_then(toml::Value::as_array) else {
        return Ok(());
    };
    for item in arr {
        if let Some(tbl) = item.as_table() {
            check_keys(src, file, section, tbl, allowed)?;
        }
    }
    Ok(())
}

fn check_keys(
    src: &str,
    file: &str,
    section: &str,
    table: &toml::map::Map<String, toml::Value>,
    allowed: &[&str],
) -> crate::PkgResult<()> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            let suggestion = suggest_key(key, allowed);
            let line = find_key_line(src, section, key);
            return Err(Box::new(prpl_diag::manifest::unknown_key(
                file, line, section, key, suggestion,
            )));
        }
    }
    Ok(())
}

fn check_core_values(
    file: &str,
    root: &toml::map::Map<String, toml::Value>,
) -> crate::PkgResult<()> {
    if let Some(pkg) = root.get("package").and_then(toml::Value::as_table) {
        check_package_values(file, pkg)?;
    }
    if let Some(comp) = root.get("compliance").and_then(toml::Value::as_table) {
        check_security_gates(file, comp)?;
    }
    if let Some(sec) = root.get("security").and_then(toml::Value::as_table)
        && let Some(prof) = sec.get("crypto_profile").and_then(toml::Value::as_str)
        && !matches!(prof, "standard" | "pqc-hybrid" | "pqc-cnsa2")
    {
        return Err(Box::new(prpl_diag::manifest::weak_crypto_policy(
            file, prof,
        )));
    }
    if let Some(ws_comp) = root
        .get("workspace")
        .and_then(toml::Value::as_table)
        .and_then(|w| w.get("compliance"))
        .and_then(toml::Value::as_table)
    {
        check_security_gates(file, ws_comp)?;
    }
    if let Some(limit) = root
        .get("memory")
        .and_then(toml::Value::as_table)
        .and_then(|m| m.get("limit"))
        .and_then(toml::Value::as_str)
        && !is_valid_budget_size(limit)
    {
        return Err(Box::new(prpl_diag::manifest::invalid_memory_limit(
            file, limit,
        )));
    }
    Ok(())
}

fn check_package_values(
    file: &str,
    pkg: &toml::map::Map<String, toml::Value>,
) -> crate::PkgResult<()> {
    if let Some(lvl_val) = pkg.get("level") {
        let Some(lvl) = lvl_val.as_integer().and_then(|n| u8::try_from(n).ok()) else {
            return Err(Box::new(prpl_diag::manifest::invalid_level(file, 0)));
        };
        if !(1..=3).contains(&lvl) {
            return Err(Box::new(prpl_diag::manifest::invalid_level(file, lvl)));
        }
    }
    if let Some(ver) = pkg.get("version").and_then(toml::Value::as_str)
        && Version::parse(ver).is_err()
    {
        return Err(Box::new(prpl_diag::manifest::invalid_version(file, ver)));
    }
    if let Some(ed) = pkg.get("edition").and_then(toml::Value::as_str)
        && ed != "2026"
    {
        return Err(Box::new(prpl_diag::manifest::invalid_edition(file, ed)));
    }
    if let Some(req) = pkg.get("prpl").and_then(toml::Value::as_str)
        && VersionReq::parse(req).is_err()
    {
        return Err(Box::new(prpl_diag::manifest::spec_range(file, req)));
    }
    Ok(())
}

fn check_security_gates(
    file: &str,
    comp: &toml::map::Map<String, toml::Value>,
) -> crate::PkgResult<()> {
    if let Some(s) = comp.get("secrets").and_then(toml::Value::as_str)
        && s != "error"
    {
        return Err(Box::new(prpl_diag::manifest::secret_policy(file, s)));
    }
    if let Some(w) = comp.get("weak_crypto").and_then(toml::Value::as_str)
        && w != "error"
    {
        return Err(Box::new(prpl_diag::manifest::weak_crypto_policy(file, w)));
    }
    if let Some(t) = comp.get("taint").and_then(toml::Value::as_str)
        && !matches!(t, "error" | "warn")
    {
        return Err(Box::new(crate::manifest::taint_policy_diag(file, t)));
    }
    Ok(())
}

fn is_valid_budget_size(raw: &str) -> bool {
    let trimmed = raw.trim();
    let split = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    let (num, unit) = trimmed.split_at(split);
    let Ok(n) = num.parse::<u64>() else {
        return false;
    };
    if n == 0 {
        return false;
    }
    matches!(
        unit.trim().to_ascii_uppercase().as_str(),
        "" | "B" | "KB" | "KIB" | "MB" | "MIB" | "GB" | "GIB"
    )
}

fn suggest_key<'a>(unknown: &str, allowed: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    let mut tied = false;
    for &candidate in allowed {
        let dist = edit_distance(unknown, candidate);
        if dist > 2 {
            continue;
        }
        match best {
            None => best = Some((candidate, dist)),
            Some((_, d)) if dist < d => {
                best = Some((candidate, dist));
                tied = false;
            }
            Some((_, d)) if dist == d => tied = true,
            _ => {}
        }
    }
    if tied { None } else { best.map(|(k, _)| k) }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}
