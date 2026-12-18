//! Check declarations in their source package before checking the linked program.
use crate::commands_core::{
    load_dir_cluster_and_compliance, read_checked_entry, resolve_effective_level,
};
use prpl_check::compliance::{check_declarations, check_linked_security, file_length_diagnostic};
use prpl_check::{check_level_gates, check_memory_boundaries, check_program_with_soundness};
use prpl_diag::{Diagnostic, Severity};
use prpl_expand::{DecoratorBudget, expand_decorators};
use prpl_pkg::{BundleSource, ComplianceConfig, load_manifest};
use prpl_syntax::ast::Program;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct PackagePolicy {
    config: ComplianceConfig,
    capabilities: Option<prpl_config::manifest::Capabilities>,
    level: u8,
    hatches: Vec<(PathBuf, usize)>,
}

struct SourceChecks {
    policies: BTreeMap<PathBuf, PackagePolicy>,
    entry: PathBuf,
    diags: Vec<Diagnostic>,
    expand: bool,
}

impl SourceChecks {
    fn check(&mut self, source: BundleSource<'_>) {
        self.diags.extend_from_slice(source.diagnostics);
        let dir = source.path.parent().unwrap_or(Path::new("."));
        let absolute = dir.canonicalize().unwrap_or_else(|_| self.entry.clone());
        let owner = absolute
            .ancestors()
            .find(|ancestor| {
                *ancestor == self.entry || ancestor.join(prpl_constants::MANIFEST_FILE).is_file()
            })
            .unwrap_or(&self.entry);
        let policy = self.policies.entry(owner.to_path_buf()).or_insert_with(|| {
            let level = resolve_effective_level(&[], owner);
            let manifest = load_manifest(owner).ok();
            let config = manifest
                .as_ref()
                .map(|manifest| manifest.compliance.clone())
                .unwrap_or_default()
                .resolve(level);
            PackagePolicy {
                config,
                capabilities: manifest.map(|m| m.capabilities),
                level,
                hatches: Vec::new(),
            }
        });
        let file = source.path.display().to_string();
        self.diags
            .extend(file_length_diagnostic(source.text, &policy.config, &file));
        self.diags
            .extend(check_level_gates(source.program, policy.level, &file));
        let expanded;
        let declarations = if self.expand {
            expanded = expand_decorators(source.program, DecoratorBudget::default(), &file);
            &expanded.program
        } else {
            source.program
        };
        if let Some(grants) = &policy.capabilities {
            self.diags.extend(crate::package_capabilities::check(
                declarations,
                Some(grants),
                &file,
            ));
        }
        let (meta, issues) = check_declarations(declarations, &policy.config, policy.level, &file);
        self.diags.extend(issues);
        policy.hatches.extend(
            meta.escape_hatches
                .into_iter()
                .map(|h| (source.path.to_path_buf(), h.line)),
        );
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for policy in self.policies.into_values() {
            let max = policy.config.max_escape_hatches;
            if let Some((path, line)) = policy.hatches.get(max) {
                self.diags.push(prpl_diag::compliance::escape_limit(
                    path.display().to_string(),
                    *line,
                    policy.hatches.len(),
                    max,
                ));
            }
        }
        self.diags
    }
}

pub(crate) struct CheckedPackage {
    pub source: String,
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}

impl CheckedPackage {
    pub fn into_valid(self) -> Result<(String, Program), Vec<Diagnostic>> {
        let errors: Vec<_> = self
            .diagnostics
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        if errors.is_empty() {
            Ok((self.source, self.program))
        } else {
            Err(errors)
        }
    }
}

pub(crate) fn check_package(
    path: &Path,
    level: u8,
    expand: bool,
) -> Result<CheckedPackage, Vec<Diagnostic>> {
    check_package_with_cache(path, level, expand, None)
}

pub(crate) fn check_package_with_cache(
    path: &Path,
    level: u8,
    expand: bool,
    offline_cache: Option<&Path>,
) -> Result<CheckedPackage, Vec<Diagnostic>> {
    let (source, mut entry_program) = read_checked_entry(path)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = path.display().to_string();
    let mut diags = Vec::new();
    let (cluster, compliance) = load_dir_cluster_and_compliance(dir, &mut diags);
    let config = compliance.resolve(level);
    let entry = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let capabilities = load_manifest(dir).ok().map(|m| m.capabilities);
    if capabilities.as_ref().is_some_and(|caps| !caps.env) {
        prpl_pkg::bundle::use_environment_defaults(&mut entry_program);
    }
    let policy = PackagePolicy {
        level,
        config: config.clone(),
        capabilities,
        hatches: Vec::new(),
    };
    let mut checks = SourceChecks {
        policies: BTreeMap::from([(entry.clone(), policy)]),
        entry,
        diags,
        expand,
    };
    let bundled = prpl_pkg::bundle::bundle_with_cache(
        &entry_program,
        dir,
        Some(path),
        None,
        offline_cache,
        &mut |unit| {
            checks.check(unit);
        },
    );
    checks.check(BundleSource {
        path,
        text: &source,
        program: &entry_program,
        diagnostics: &[],
    });
    let mut diags = checks.finish();
    let program = if expand {
        let expanded = expand_decorators(&bundled, DecoratorBudget::default(), &file);
        diags.extend(expanded.diags);
        expanded.program
    } else {
        prpl_expand::decorators::lower_http_routes(&bundled).into_owned()
    };
    diags.extend(check_program_with_soundness(&program, &file).diags);
    diags.extend(check_linked_security(&program, &config, &file));
    diags.extend(check_memory_boundaries(&program, &cluster, &BTreeMap::new(), &file).diags);
    Ok(CheckedPackage {
        source,
        program,
        diagnostics: diags,
    })
}
