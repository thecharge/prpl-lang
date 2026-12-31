//! Check declarations in their source package before checking the linked program.
use crate::commands_core::{
    load_dir_cluster_and_compliance, read_checked_entry, resolve_effective_level,
};
use prpl_check::compliance::{
    check_declarations, check_security_with_sources, file_length_diagnostic,
};
use prpl_check::{check_level_gates, check_linked_program, check_memory_boundaries};
use prpl_diag::{Diagnostic, Severity};
use prpl_expand::{DecoratorBudget, expand_decorators};
use prpl_pkg::manifest::{has_manifest, load_runtime_settings};
use prpl_pkg::{BundleSource, ComplianceConfig};
use prpl_syntax::ast::Program;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct PackagePolicy {
    config: ComplianceConfig,
    memory: Option<(String, prpl_pkg::MemoryContract)>,
    level: u8,
    hatches: Vec<(PathBuf, usize)>,
    mutation_hatches: Vec<(PathBuf, usize)>,
}

struct SourceChecks {
    permissions: prpl_pkg::permissions::Policies,
    policies: BTreeMap<PathBuf, PackagePolicy>,
    visited: std::collections::BTreeSet<PathBuf>,
    entry: PathBuf,
    diags: Vec<Diagnostic>,
    expand: bool,
}

fn memory_contract(
    manifest: &prpl_config::manifest::RuntimeSettings,
) -> Option<(String, prpl_pkg::MemoryContract)> {
    Some((
        manifest.package.as_ref()?.name.clone()?,
        manifest.memory.clone(),
    ))
}

impl SourceChecks {
    fn owner(&self, dir: &Path) -> PathBuf {
        let absolute = dir.canonicalize().unwrap_or_else(|_| self.entry.clone());
        absolute
            .ancestors()
            .find(|ancestor| *ancestor == self.entry || has_manifest(ancestor))
            .unwrap_or(&self.entry)
            .to_owned()
    }

    fn check(&mut self, source: BundleSource<'_>) {
        let canon = source
            .path
            .canonicalize()
            .unwrap_or_else(|_| source.path.to_path_buf());
        if !self.visited.insert(canon) {
            return;
        }
        self.diags.extend_from_slice(source.diagnostics);
        let owner = &self.owner(source.path.parent().unwrap_or(Path::new(".")));
        let policy = self.policies.entry(owner.clone()).or_insert_with(|| {
            let level = resolve_effective_level(&[], owner);
            let manifest = load_runtime_settings(owner)
                .map_err(|error| self.diags.push(*error))
                .ok();
            if let Some(settings) = &manifest {
                self.permissions.register(owner, settings);
            }
            let config = manifest
                .as_ref()
                .map(|manifest| manifest.compliance.clone())
                .unwrap_or_default()
                .resolve(level);
            PackagePolicy {
                config,
                memory: manifest.as_ref().and_then(memory_contract),
                level,
                hatches: Vec::new(),
                mutation_hatches: Vec::new(),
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
        self.permissions.collect(owner, declarations, &file);
        let (meta, issues) = check_declarations(declarations, &policy.config, policy.level, &file);
        self.diags.extend(issues);
        for hatch in meta.escape_hatches {
            let entry = (source.path.to_path_buf(), hatch.line);
            if hatch.kind == "allow_mutation" {
                policy.mutation_hatches.push(entry);
            } else {
                policy.hatches.push(entry);
            }
        }
    }

    fn link(
        &mut self,
        entry: BundleSource<'_>,
        dir: &Path,
        cache: Option<&Path>,
    ) -> Result<prpl_pkg::bundle::LinkedPackage, Vec<Diagnostic>> {
        let linked = prpl_pkg::bundle::link_package(
            entry.program,
            dir,
            Some(entry.path),
            None,
            cache,
            &mut |unit| self.check(unit),
        );
        if !linked.diagnostics.is_empty() {
            return Err(linked.diagnostics);
        }
        self.check(entry);
        for import in &linked.imports {
            let from = self.owner(import.source.parent().unwrap_or(dir));
            let to = self.owner(&import.target);
            self.permissions.connect(&from, &import.path, &to);
        }
        Ok(linked)
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        self.diags.extend(self.permissions.finish());
        for policy in self.policies.into_values() {
            let max = policy.config.max_escape_hatches;
            for bucket in [&policy.hatches, &policy.mutation_hatches] {
                if let Some((path, line)) = bucket.get(max) {
                    self.diags.push(prpl_diag::compliance::escape_limit(
                        path.display().to_string(),
                        *line,
                        bucket.len(),
                        max,
                    ));
                }
            }
        }
        self.diags
    }
}

pub(crate) struct CheckedPackage {
    pub source: String,
    pub origins: prpl_syntax::origins::Origins,
    pub thresholds: prpl_config::compliance::ComplianceOverrides,
    pub memory: prpl_vm::eval::MemoryPlan,
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}

impl CheckedPackage {
    pub fn into_vm(self) -> Result<(Program, prpl_vm::eval::MemoryPlan), Vec<Diagnostic>> {
        let errors: Vec<_> = self
            .diagnostics
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        if errors.is_empty() {
            Ok((self.program, self.memory))
        } else {
            Err(errors)
        }
    }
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
    check_package_with_profile(path, level, expand, false)
}

pub(crate) fn check_package_with_profile(
    path: &Path,
    level: u8,
    expand: bool,
    generated_profile: bool,
) -> Result<CheckedPackage, Vec<Diagnostic>> {
    check_package_inner(path, level, expand, None, generated_profile)
}

pub(crate) fn check_package_with_cache(
    path: &Path,
    level: u8,
    expand: bool,
    offline_cache: Option<&Path>,
) -> Result<CheckedPackage, Vec<Diagnostic>> {
    check_package_inner(path, level, expand, offline_cache, false)
}

fn entry_settings(
    dir: &Path,
) -> Result<Option<prpl_config::manifest::RuntimeSettings>, Vec<Diagnostic>> {
    has_manifest(dir)
        .then(|| load_runtime_settings(dir))
        .transpose()
        .map_err(|error| vec![*error])
}

struct EntryContext {
    cluster: prpl_check::ClusterConfig,
    compliance: prpl_config::compliance::ComplianceOverrides,
    config: ComplianceConfig,
    manifest: Option<prpl_config::manifest::RuntimeSettings>,
    checks: SourceChecks,
}

fn build_entry_checks(
    dir: &Path,
    level: u8,
    expand: bool,
    generated_profile: bool,
    entry_program: &mut Program,
) -> Result<EntryContext, Vec<Diagnostic>> {
    let mut diags = Vec::new();
    let (cluster, compliance) = load_dir_cluster_and_compliance(dir, &mut diags);
    let resolved = compliance.resolve(level);
    let config = if generated_profile {
        resolved.with_style_lints_relaxed()
    } else {
        resolved
    };
    let entry = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let manifest = entry_settings(dir)?;
    let memory = manifest.as_ref().and_then(memory_contract);
    let mut permissions = prpl_pkg::permissions::Policies::default();
    if let Some(settings) = &manifest {
        permissions.register(&entry, settings);
        if !settings.capabilities.env {
            prpl_pkg::bundle::use_environment_defaults(entry_program);
        }
    }
    let policy = PackagePolicy {
        level,
        config: config.clone(),
        memory,
        hatches: Vec::new(),
        mutation_hatches: Vec::new(),
    };
    let checks = SourceChecks {
        permissions,
        policies: BTreeMap::from([(entry.clone(), policy)]),
        visited: std::collections::BTreeSet::new(),
        entry,
        diags,
        expand,
    };
    Ok(EntryContext {
        cluster,
        compliance,
        config,
        manifest,
        checks,
    })
}

fn check_package_inner(
    path: &Path,
    level: u8,
    expand: bool,
    offline_cache: Option<&Path>,
    generated_profile: bool,
) -> Result<CheckedPackage, Vec<Diagnostic>> {
    let (source, mut entry_program) = read_checked_entry(path)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file = path.display().to_string();
    let lock_diags = prpl_pkg::graph_check::check_lockfile_with_cache(dir, &file, offline_cache);
    if lock_diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(lock_diags);
    }
    let EntryContext {
        cluster,
        compliance,
        config,
        manifest,
        mut checks,
    } = build_entry_checks(dir, level, expand, generated_profile, &mut entry_program)?;
    let linked = checks.link(
        BundleSource {
            path,
            text: &source,
            program: &entry_program,
            diagnostics: &[],
        },
        dir,
        offline_cache,
    )?;
    let bundled = linked.program;
    let owners = linked.owners;
    let contracts = checks
        .policies
        .values()
        .filter_map(|policy| policy.memory.clone())
        .collect();
    let mut diags = checks.finish();
    let expanded = expand_decorators(&bundled, DecoratorBudget::default(), &file);
    diags.extend(expanded.diags);
    let program = if expand {
        expanded.program
    } else {
        prpl_expand::decorators::lower_http_routes(&bundled).into_owned()
    };
    let sources = prpl_syntax::origins::Sources {
        entry: &file,
        origins: Some(&linked.origins),
    };
    diags.extend(check_linked_program(&program, sources).diags);
    diags.extend(check_security_with_sources(&program, &config, sources));
    diags.extend(check_memory_boundaries(&program, &cluster, &contracts, &file).diags);
    let root = manifest
        .and_then(|m| m.package?.name)
        .unwrap_or_else(|| "main".to_owned());
    Ok(CheckedPackage {
        origins: linked.origins,
        thresholds: compliance,
        memory: prpl_vm::eval::MemoryPlan {
            root,
            owners,
            backend: cluster.memory.backend,
            overrides: cluster.memory.packages,
        },
        source,
        program,
        diagnostics: diags,
    })
}
