//! Per-function binary PIR and native `.o` incremental artifact cache (`Task 5.6`).
//!
//! Computes 6 independent semantic facets (`ir`, `abi`, `effects`, `security`,
//! `resource`, `debug`) aligned with `prpl_query::red_green::SymbolFacets` so
//! editing one function skips recompiling every untouched function and comment-
//! or line-number-only edits achieve early cutoff.

use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

const FN_CACHE_FORMAT_VERSION: &str = "prpl-fn-cache-v1";

/// Six independent per-function semantic facet digests matching
/// `prpl_query::red_green::SymbolFacets`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FnFacetDigest {
    /// Lowered PIR body semantics digest (invariant to debug line numbers).
    pub ir_digest: String,
    /// Public ABI / signature digest.
    pub abi_digest: String,
    /// Effect summary digest (purity, isolation, side effects).
    pub effects_digest: String,
    /// Security / trust-boundary summary digest.
    pub security_digest: String,
    /// Resource / loop / allocation / cluster layout summary digest.
    pub resource_digest: String,
    /// Debug info / source line / span digest (excluded from codegen key).
    pub debug_digest: String,
}

impl FnFacetDigest {
    /// Construct from precomputed `prpl_query::red_green::SymbolFacets` fields.
    #[must_use]
    pub fn from_symbol_facets(
        ir_digest: impl Into<String>,
        abi_digest: impl Into<String>,
        effects_digest: impl Into<String>,
        security_digest: impl Into<String>,
        resource_digest: impl Into<String>,
        debug_digest: impl Into<String>,
    ) -> Self {
        Self {
            ir_digest: ir_digest.into(),
            abi_digest: abi_digest.into(),
            effects_digest: effects_digest.into(),
            security_digest: security_digest.into(),
            resource_digest: resource_digest.into(),
            debug_digest: debug_digest.into(),
        }
    }

    /// Extract deterministic 6-facet digests directly from a [`PirFn`].
    #[must_use]
    pub fn from_pir_fn(func: &PirFn) -> Self {
        let mut inspector = FnBodyInspector::default();
        let Ok(()) = inspector.block(&func.body);

        let abi_repr = format!(
            "abi:{}:{:?}:{:?}:{:?}:{}:{:?}:{}:{}",
            func.name,
            func.params,
            func.ret,
            func.mut_params,
            func.has_rest_param,
            func.wait_kind,
            func.is_generator,
            func.is_gpu
        );
        let ir_repr = strip_line_fields(&format!("{:?}", func.body));
        let effects_repr = format!(
            "eff:{}:{}:{}:{}:{:?}:{:?}",
            func.markers.is_pure,
            func.markers.inferred_pure,
            func.is_isolated,
            func.is_checkpoint,
            func.stage_name,
            inspector.callees
        );
        let security_repr = format!(
            "sec:{}:{:?}:{}",
            func.is_isolated, func.mut_params, inspector.has_io_or_exit
        );
        let resource_repr = format!(
            "res:{}:{}:{:?}:{}:{}:{}",
            func.markers.is_hot,
            func.markers.is_cold,
            func.markers.cluster_id,
            inspector.loop_count,
            inspector.mem_limit_count,
            func.markers.idiom_mask
        );
        let debug_repr = format!("{func:?}");

        Self {
            ir_digest: sha256_hex(ir_repr.as_bytes()),
            abi_digest: sha256_hex(abi_repr.as_bytes()),
            effects_digest: sha256_hex(effects_repr.as_bytes()),
            security_digest: sha256_hex(security_repr.as_bytes()),
            resource_digest: sha256_hex(resource_repr.as_bytes()),
            debug_digest: sha256_hex(debug_repr.as_bytes()),
        }
    }

    /// Compute the deterministic codegen cache key for a function.
    ///
    /// Intentionally excludes `debug_digest` so comment-only or line-shift edits
    /// hit the cache without recompilation (red-green early cutoff).
    #[must_use]
    pub fn codegen_key(&self, callee_abis: &BTreeMap<String, String>, target_tag: &str) -> String {
        let mut payload = String::with_capacity(512);
        let _ = writeln!(payload, "{FN_CACHE_FORMAT_VERSION}");
        let _ = writeln!(payload, "target:{target_tag}");
        let _ = writeln!(payload, "ir:{}", self.ir_digest);
        let _ = writeln!(payload, "abi:{}", self.abi_digest);
        let _ = writeln!(payload, "effects:{}", self.effects_digest);
        let _ = writeln!(payload, "security:{}", self.security_digest);
        let _ = writeln!(payload, "resource:{}", self.resource_digest);
        for (callee, abi) in callee_abis {
            let _ = writeln!(payload, "callee:{callee}={abi}");
        }
        sha256_hex(payload.as_bytes())
    }
}

/// Cached per-function binary PIR payload and compiled native `.o` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedFnArtifact {
    /// PRPL function name.
    pub fn_name: String,
    /// Deterministic content-addressed cache key.
    pub cache_key: String,
    /// Binary/canonical PIR bytes for the function.
    pub pir_bytes: Vec<u8>,
    /// Relocatable native object bytes (`.o`) for the function.
    pub object_bytes: Vec<u8>,
}

/// Hit/miss summary returned by [`FnArtifactCache::compile_module_incremental`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FnCacheStats {
    /// Functions served from cache without recompiling.
    pub hits: usize,
    /// Functions recompiled due to missing or changed semantic facets.
    pub misses: usize,
    /// Names of functions recompiled during this build.
    pub recompiled_fns: Vec<String>,
    /// Names of functions satisfied from cache during this build.
    pub cached_fns: Vec<String>,
}

/// Per-function descriptor for facet-driven incremental compilation (`Task 5.6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnUnitSpec {
    /// PRPL function name.
    pub name: String,
    /// Six semantic facets (from [`FnFacetDigest::from_pir_fn`] or `prpl_query::red_green::SymbolFacets`).
    pub facets: FnFacetDigest,
    /// Direct callee function names whose `abi_digest` affects this function's codegen.
    pub callees: Vec<String>,
}

/// Persistent disk-backed and in-memory per-function PIR/`.o` incremental cache.
#[derive(Debug, Clone)]
pub struct FnArtifactCache {
    cache_dir: PathBuf,
    target_tag: String,
    memory: BTreeMap<String, CachedFnArtifact>,
}

impl FnArtifactCache {
    /// Open or create a persistent per-function cache rooted at `cache_dir`.
    pub fn open(cache_dir: &Path, target_tag: impl Into<String>) -> Result<Self, String> {
        fs::create_dir_all(cache_dir).map_err(|e| {
            format!(
                prpl_diag::error_text!(rt_cache_dir_create),
                cache_dir.display(),
                e
            )
        })?;
        Ok(Self {
            cache_dir: cache_dir.to_path_buf(),
            target_tag: target_tag.into(),
            memory: BTreeMap::new(),
        })
    }

    /// Compile a slice of [`FnUnitSpec`] descriptors incrementally using their 6-facet digests,
    /// skipping untouched functions and achieving early cutoff on `debug_digest`-only edits.
    pub fn compile_units_incremental<F>(
        &mut self,
        units: &[FnUnitSpec],
        mut compile_unit: F,
    ) -> Result<(BTreeMap<String, CachedFnArtifact>, FnCacheStats), String>
    where
        F: FnMut(&FnUnitSpec) -> Result<(Vec<u8>, Vec<u8>), String>,
    {
        let abi_map: BTreeMap<&str, &str> = units
            .iter()
            .map(|u| (u.name.as_str(), u.facets.abi_digest.as_str()))
            .collect();
        let mut artifacts = BTreeMap::new();
        let mut stats = FnCacheStats::default();

        for unit in units {
            let mut callee_abis = BTreeMap::new();
            for callee in &unit.callees {
                if callee != &unit.name
                    && let Some(&abi) = abi_map.get(callee.as_str())
                {
                    callee_abis.insert(callee.clone(), abi.to_owned());
                }
            }
            let key = unit.facets.codegen_key(&callee_abis, &self.target_tag);
            if let Some(hit) = self.load_cached(&unit.name, &key) {
                stats.hits += 1;
                stats.cached_fns.push(unit.name.clone());
                artifacts.insert(unit.name.clone(), hit);
                continue;
            }
            let (pir_bytes, object_bytes) = compile_unit(unit)?;
            let artifact = CachedFnArtifact {
                fn_name: unit.name.clone(),
                cache_key: key.clone(),
                pir_bytes,
                object_bytes,
            };
            self.store_cached(&artifact)?;
            stats.misses += 1;
            stats.recompiled_fns.push(unit.name.clone());
            artifacts.insert(unit.name.clone(), artifact);
        }
        Ok((artifacts, stats))
    }

    /// Compile every function in `module` incrementally, skipping untouched functions.
    pub fn compile_module_incremental<F>(
        &mut self,
        module: &PirModule,
        compile_fn: F,
    ) -> Result<(BTreeMap<String, CachedFnArtifact>, FnCacheStats), String>
    where
        F: FnMut(&PirFn) -> Result<(Vec<u8>, Vec<u8>), String>,
    {
        let facets: BTreeMap<String, FnFacetDigest> = module
            .functions
            .iter()
            .map(|f| (f.name.clone(), FnFacetDigest::from_pir_fn(f)))
            .collect();
        self.compile_module_with_facets(module, &facets, compile_fn)
    }

    /// Compile every function in `module` incrementally using explicit per-symbol facets
    /// (e.g. sourced from `prpl_query::red_green::SymbolFacets`).
    pub fn compile_module_with_facets<F>(
        &mut self,
        module: &PirModule,
        facets: &BTreeMap<String, FnFacetDigest>,
        mut compile_fn: F,
    ) -> Result<(BTreeMap<String, CachedFnArtifact>, FnCacheStats), String>
    where
        F: FnMut(&PirFn) -> Result<(Vec<u8>, Vec<u8>), String>,
    {
        let fn_map: BTreeMap<&str, &PirFn> = module
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();
        let units: Vec<FnUnitSpec> = module
            .functions
            .iter()
            .map(|f| {
                let mut inspector = FnBodyInspector::default();
                let Ok(()) = inspector.block(&f.body);
                FnUnitSpec {
                    name: f.name.clone(),
                    facets: facets
                        .get(&f.name)
                        .cloned()
                        .unwrap_or_else(|| FnFacetDigest::from_pir_fn(f)),
                    callees: inspector.callees.into_iter().collect(),
                }
            })
            .collect();
        self.compile_units_incremental(&units, |unit| compile_fn(fn_map[unit.name.as_str()]))
    }

    fn load_cached(&mut self, fn_name: &str, key: &str) -> Option<CachedFnArtifact> {
        if let Some(mem) = self.memory.get(key) {
            return Some(mem.clone());
        }
        let pir_path = self.cache_dir.join(format!("{key}.pir"));
        let obj_path = self.cache_dir.join(format!("{key}.o"));
        let pir_bytes = fs::read(&pir_path).ok()?;
        let object_bytes = fs::read(&obj_path).ok()?;
        let artifact = CachedFnArtifact {
            fn_name: fn_name.to_owned(),
            cache_key: key.to_owned(),
            pir_bytes,
            object_bytes,
        };
        self.memory.insert(key.to_owned(), artifact.clone());
        Some(artifact)
    }

    fn store_cached(&mut self, artifact: &CachedFnArtifact) -> Result<(), String> {
        let pir_path = self.cache_dir.join(format!("{}.pir", artifact.cache_key));
        let obj_path = self.cache_dir.join(format!("{}.o", artifact.cache_key));
        write_atomic(&pir_path, &artifact.pir_bytes)?;
        write_atomic(&obj_path, &artifact.object_bytes)?;
        self.memory
            .insert(artifact.cache_key.clone(), artifact.clone());
        Ok(())
    }
}

#[derive(Default)]
struct FnBodyInspector {
    callees: BTreeSet<String>,
    loop_count: usize,
    mem_limit_count: usize,
    has_io_or_exit: bool,
}

impl Visitor for FnBodyInspector {
    type Break = std::convert::Infallible;

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        match stmt {
            PirStmt::ForRange { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::ForRecordList { .. } => self.loop_count += 1,
            PirStmt::MemLimit { .. } => self.mem_limit_count += 1,
            PirStmt::Print(_) | PirStmt::Exit(_) | PirStmt::LoadCsv { .. } => {
                self.has_io_or_exit = true;
            }
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::Return(_)
            | PirStmt::Assert { .. }
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if let PirExpr::Call { callee, .. } = expr {
            self.callees.insert(callee.clone());
        }
        walk_expr(self, expr)
    }
}

fn strip_line_fields(debug_str: &str) -> String {
    let mut out = String::with_capacity(debug_str.len());
    let bytes = debug_str.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if debug_str[i..].starts_with("line: ") {
            out.push_str("line: 0");
            i += 6;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            continue;
        }
        let ch = debug_str[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let staged = dest.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&staged, bytes).map_err(|e| {
        format!(
            prpl_diag::error_text!(rt_stage_archive),
            staged.display(),
            e
        )
    })?;
    if fs::rename(&staged, dest).is_err() {
        let _ = fs::remove_file(&staged);
        fs::write(dest, bytes).map_err(|e| {
            format!(
                prpl_diag::error_text!(rt_install_archive),
                dest.display(),
                e
            )
        })?;
    }
    Ok(())
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

fn sha256_hex(data: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut sched = [0u32; 64];
        for (idx, word) in chunk.chunks_exact(4).enumerate() {
            sched[idx] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for idx in 16..64 {
            let s0 = sched[idx - 15].rotate_right(7)
                ^ sched[idx - 15].rotate_right(18)
                ^ (sched[idx - 15] >> 3);
            let s1 = sched[idx - 2].rotate_right(17)
                ^ sched[idx - 2].rotate_right(19)
                ^ (sched[idx - 2] >> 10);
            sched[idx] = sched[idx - 16]
                .wrapping_add(s0)
                .wrapping_add(sched[idx - 7])
                .wrapping_add(s1);
        }
        let [
            mut v0,
            mut v1,
            mut v2,
            mut v3,
            mut v4,
            mut v5,
            mut v6,
            mut v7,
        ] = state;
        for idx in 0..64 {
            let s1 = v4.rotate_right(6) ^ v4.rotate_right(11) ^ v4.rotate_right(25);
            let ch = (v4 & v5) ^ ((!v4) & v6);
            let t1 = v7
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[idx])
                .wrapping_add(sched[idx]);
            let s0 = v0.rotate_right(2) ^ v0.rotate_right(13) ^ v0.rotate_right(22);
            let maj = (v0 & v1) ^ (v0 & v2) ^ (v1 & v2);
            let t2 = s0.wrapping_add(maj);
            v7 = v6;
            v6 = v5;
            v5 = v4;
            v4 = v3.wrapping_add(t1);
            v3 = v2;
            v2 = v1;
            v1 = v0;
            v0 = t1.wrapping_add(t2);
        }
        for (slot, delta) in state.iter_mut().zip([v0, v1, v2, v3, v4, v5, v6, v7]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in state {
        let _ = write!(hex, "{word:08x}");
    }
    hex
}
