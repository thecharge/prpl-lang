//! PRPL package manager (`S-PKG-1..29`, `E013`–`E015`, `E033`, `E049`–`E054`, `W002`, `W004`):
//! folder packages, `pkg.toml` metadata, transitive `[licenses]`, `[memory]` contracts,
//! MVS resolution, workspaces, git/registry/path fetchers, `prpl.lock` v1,
//! audited `[[freeze]]`, and compiler-verified auto-versioning (`prpl version`).

pub mod bundle;
pub mod contracts;
pub mod fetch;
pub mod graph_check;
pub mod licenses;
pub mod loader;
pub mod lockfile;
pub mod manifest;
pub mod manifest_schema;
pub mod permissions;
pub mod project;
pub mod resolver;
pub mod versioning;

/// Standard package-manager result returning a boxed normative [`prpl_diag::Diagnostic`].
pub type PkgResult<T> = Result<T, Box<prpl_diag::Diagnostic>>;

pub use bundle::{
    BundleSource, bundle_package_program, bundle_package_program_with_registry, bundle_with_sources,
};
pub use contracts::{
    AppMemoryConfig, check_capability_attenuation, check_memory_compatibility,
    validate_memory_contract,
};
pub use fetch::{
    FetchOptions, FetchedDep, FetchedSource, RegistryEntryRef, RekorBundle, SparseIndexEntry,
    VerifiedRelease, canonical_release_payload, fetch_dependency, fetch_dependency_with_options,
    has_embedded_url_credentials, hash_tree_sha256, hydrate_from_mirror_tarball,
    parse_sparse_index, rekor_leaf_hash, resolve_keyring_token, resolve_sparse_index_version,
    sanitize_url_for_storage, scrub_credentials, select_sparse_entry, sparse_index_path,
    verify_rekor_bundle, verify_release_signature, verify_release_signature_with_hmac_key,
};
pub use graph_check::check_package_graph;
pub use licenses::{
    AppliedLicenseException, LicenseSubject, evaluate_license_policy,
    merge_non_loosening_license_policy, render_cyclonedx_sbom, render_third_party_licenses,
};
pub use loader::{
    ImportRef, LoadedPackage, PackageFile, Symbol, SymbolKind, canonical_type_sig,
    check_import_cycles, load_package,
};
pub use lockfile::{
    LOCKFILE_VERSION, LockDiff, LockedPackage, LockedRoot, LockedSource, Lockfile,
    build_locked_package, diff_lockfiles, upgrade_lockfile, verify_frozen_lockfile,
};
pub use manifest::{
    ArchitectureConfig, ArchitectureRule, AuthEnvConfig, Author, BuildConfig, Capabilities,
    ComplianceConfig, DepSpec, DetailedDep, FreezeRule, LicenseException, LicensePolicy, Manifest,
    MemoryContract, PackageMeta, PointerBits, Provenance, QualityConfig, QualityProfile,
    RegistryConfig, RegistrySpec, ReleasePolicy, ResolvedQualityThresholds, ValidationContext,
    WorkspaceConfig, branch_matches, check_plain_english_sentences, load_manifest, parse_manifest,
    validate_manifest,
};
pub use resolver::{
    ActiveFreeze, LoadedWorkspace, PackageIndex, RegistryRelease, Resolution, ResolvedPackage,
    WorkspaceMember, collect_freezes, enforce_manifest_freezes, find_matching_freeze,
    find_workspace_root, load_workspace, merge_non_loosening_compliance, normalize_freeze_identity,
    package_identity, resolve_mvs,
};
pub use versioning::{
    ApiSurface, BumpKind, ExportedFnSig, ExportedTypeSig, ParamSig, SurfaceDiff, VersionPlan,
    VersionRequest, apply_version_plan, bump_from_commits, compute_version_plan, diff_api_surface,
    extract_api_surface, render_changelog_entry,
};
