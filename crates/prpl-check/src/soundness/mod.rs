//! Core soundness passes for Tasks 4.2, 4.3, and 4.4:
//! canonical record layouts & recursive boxing, variance (`E005`), opaque `Data`,
//! `any()` restriction, unchecked `T or E` (`E006`), `if ... is` narrowing & enum
//! exhaustiveness (`E008`), order-independent most-specific overloads (`E054`),
//! physical units (`E012`), static shapes, generic instantiation stacks, and
//! `cap` outer-write guards (`E004`).

mod arrays;
mod builtins;
mod callbacks;
mod calls;
mod decl_checks;
mod expr;
mod fft;
mod frame;
mod frame_apply;
mod gpu;
mod graph;
mod indexed;
mod inference;
mod integrate;
mod interpolate;
mod layout;
mod linalg;
mod math;
mod methods;
mod ndimage;
mod num;
mod operands;
mod optimize;
mod parameters;
mod patterns;
mod plot;
mod presence;
mod record_params;
pub mod registry;
mod returns;
mod sequences;
mod signal;
mod sparse;
mod spatial;
mod stmt;
mod tags;
mod temporal;
mod type_stats;
mod types;
pub mod words;

pub use layout::{compute_record_layouts, detect_recursive_types};
pub use type_stats::{KindCounts, TypeStats};
pub use types::{
    describe_sound_ty, generic_instantiation_error, is_type_compatible, resolve_overload,
};

use crate::units::{ArrayShape, UnitDim};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{FnDecl, Program};
use std::collections::{BTreeMap, BTreeSet};

/// Access rights and source locations for fields selected by a projection.
#[derive(Clone, Debug, Default, Eq)]
pub struct Projection {
    all_readonly: bool,
    readonly: BTreeSet<String>,
    origins: BTreeMap<String, prpl_diag::Span>,
}

// Two types have the same access rules even if declared in different files.
impl PartialEq for Projection {
    fn eq(&self, other: &Self) -> bool {
        self.all_readonly == other.all_readonly && self.readonly == other.readonly
    }
}

impl Projection {
    /// Find a field's original key, including after a remap.
    pub fn origin(&self, key: &str) -> Option<prpl_diag::Span> {
        self.origins.get(key).copied()
    }

    /// Whether a write to this key could change a readonly field.
    pub fn frozen(&self, key: Option<&str>) -> bool {
        self.all_readonly
            || key.map_or_else(|| !self.readonly.is_empty(), |k| self.readonly.contains(k))
    }
}

/// Rich static type used by the soundness & overload engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundTy {
    /// Whole number with optional refinement range `(lo, hi)`.
    Int(Option<i64>, Option<i64>),
    /// Lossless unsigned JSON scalar without implicit signed arithmetic.
    UInt64,
    /// Float with canonical compile-time physical unit (`1` = dimensionless).
    Float(UnitDim),
    /// Exact base-10 decimal (`decimal`).
    Decimal,
    /// UTF-8 text.
    Text,
    /// Boolean.
    Bool,
    /// A specific text value, preserved for checked fields.
    TextValue(String),
    /// A specific Boolean value.
    BoolValue(bool),
    /// A dictionary with explicit named constraints.
    Indexed {
        /// Field types when present.
        fields: BTreeMap<String, SoundTy>,
        /// Fields that can be absent.
        optional: BTreeSet<String>,
        /// Type required for all present entries, absent for finite maps.
        value: Option<Box<SoundTy>>,
        /// Readonly keys and declaration spans.
        projection: std::sync::Arc<Projection>,
    },
    /// Void/unit.
    Void,
    /// Opaque external input (`read(...)`) requiring `as T` before use.
    Data,
    /// Structural or nominal record with field map.
    Record {
        /// Optional declared type name.
        name: Option<String>,
        /// Field name -> type.
        fields: BTreeMap<String, SoundTy>,
        /// True when decorated with `@pack` or `@align` (nominal layout).
        nominal: bool,
    },
    /// Nominal record and its ordered type arguments, including phantom parameters.
    AppliedRecord(std::sync::Arc<SoundTy>, std::sync::Arc<[SoundTy]>),
    /// Declared algebraic enum.
    Enum(String),
    /// Value inhabiting any one of the listed types.
    Union(Vec<SoundTy>),
    /// Optional `T?`.
    Optional(Box<SoundTy>),
    /// Homogeneous list `T[]`.
    List(Box<SoundTy>),
    /// Fixed/symbolic multi-dimensional array `T[D1, D2]`.
    Array(Box<SoundTy>, ArrayShape),
    /// Fallible result `T or E`.
    Result(Box<SoundTy>, String),
    /// Strictly invariant mutable container (`Ring`, `Board`, `Map`, `Set`, `Buf`).
    MutContainer(String, Box<SoundTy>),
    /// Exact literal supplied for a static value parameter.
    StaticValue(String),
    /// Generic type parameter `T`.
    Generic(String),
    /// Signature of a locally bound function value.
    Callback(Vec<SoundTy>, Box<SoundTy>),
    /// Null literal value (`null`), compatible only with `Optional(T)`.
    Null,
    /// Explicit `any` dynamic type, distinct from unresolved inference (`T7.1`).
    Any,
    /// Error/unknown sentinel.
    Unknown,
}

/// Canonical layout metadata for a declared record type (`S-TYP-6`, `S-TYP-7`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalRecordLayout {
    /// Record type name.
    pub name: String,
    /// True when `@pack` or `@align` keeps declared field order.
    pub is_nominal: bool,
    /// Field names in final C11 struct layout order.
    pub field_order: Vec<String>,
    /// True when type participates in a recursive cycle requiring region-slot boxing.
    pub needs_boxing: bool,
}

/// Specificity tier for order-independent overload resolution (`S-FN-5`, `E054`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OverloadSpecificity {
    /// Generic type parameter `T`.
    Generic = 1,
    /// Structural record supertype (fewer required fields).
    StructuralSuper = 2,
    /// Exact concrete match (highest priority).
    Exact = 3,
}

/// One candidate overload function signature.
#[derive(Debug, Clone)]
pub struct OverloadCandidate {
    /// Function name.
    pub name: String,
    /// First parameter type.
    pub first_param: SoundTy,
    /// Return type.
    pub ret: SoundTy,
    /// Source line.
    pub line: usize,
}

/// Run extended soundness checks across `program`:
/// `any()` scope restriction (`S-CHK-8`), `cap` outer-write guard (`E004`),
/// physical unit algebra (`E012`), unchecked `T or E` (`E006`), unchecked `T?` (`E005`),
/// opaque `Data` misuse (`E005`), and exhaustive enum `if ... is` narrowing (`E008`).
pub fn check_soundness_passes(program: &Program, file: &str) -> Vec<Diagnostic> {
    let resolved = words::resolve(program, file);
    check_resolved(&resolved, prpl_syntax::origins::Sources::single(file))
}

pub(super) fn check_resolved(
    program: &Program,
    sources: prpl_syntax::origins::Sources<'_>,
) -> Vec<Diagnostic> {
    let mut ctx = SoundnessCtx::with_sources(program, sources);
    ctx.run(program);
    // Generic calls revisit declarations. Keep the first occurrence of each
    // complete diagnostic, including its fix and any automated patches.
    let mut seen = BTreeSet::new();
    ctx.diags.retain(|d| seen.insert(d.clone()));
    ctx.diags
}

/// Collect stable expression type inference counts (`prpl check --types`, `T7.1`).
pub fn collect_type_stats(program: &Program, file: &str) -> TypeStats {
    let resolved = words::resolve(program, file);
    let mut ctx =
        SoundnessCtx::with_sources(&resolved, prpl_syntax::origins::Sources::single(file));
    ctx.run(&resolved);
    ctx.stats
}

/// Infer the receiver of a designated field access using lexical scope and flow narrowing.
pub fn field_receiver_type(program: &Program, file: &str, field: &str) -> Option<SoundTy> {
    let mut ctx = SoundnessCtx::new(program, file);
    ctx.field_query = Some((field, None));
    ctx.run(program);
    ctx.field_query.and_then(|(_, ty)| ty)
}

/// Cloning a branch also snapshots which variants have exited on that path.
#[derive(Clone, Default)]
struct LocalBindings {
    writable: BTreeSet<String>,
    closures: BTreeMap<String, std::rc::Rc<callbacks::Closure>>,
    recovery: BTreeSet<String>,
    present: presence::Facts,
    bindings: prpl_syntax::bindings::Bindings<SoundTy>,
    handled: BTreeMap<String, BTreeSet<String>>,
}

impl std::ops::Deref for LocalBindings {
    type Target = prpl_syntax::bindings::Bindings<SoundTy>;

    fn deref(&self) -> &Self::Target {
        &self.bindings
    }
}

impl LocalBindings {
    fn insert(&mut self, name: String, ty: SoundTy) {
        if matches!(ty, SoundTy::Optional(_) | SoundTy::Result(..)) {
            self.recovery.insert(name.clone());
        } else {
            self.recovery.remove(&name);
        }
        self.present.forget(&name);
        self.closures.remove(&name);
        self.writable.remove(&name);
        self.handled.remove(&name);
        self.bindings.insert(name, ty);
    }

    fn insert_bounded(&mut self, name: String, ty: SoundTy, limits: &prpl_syntax::ast::TypeExpr) {
        self.recovery.remove(&name);
        self.present.forget(&name);
        self.closures.remove(&name);
        self.writable.remove(&name);
        self.handled.remove(&name);
        self.bindings.insert_bounded(name, ty, limits);
    }
}

pub(super) type SoundFnSig = (Vec<(bool, SoundTy)>, SoundTy);

#[derive(Debug, Clone)]
pub(super) struct SoundRecordDef {
    pub(super) supports_type_test: bool,
    pub(super) alias: Option<SoundTy>,
    pub(super) fields: BTreeMap<String, SoundTy>,
    pub(super) defaults: BTreeSet<String>,
    pub(super) type_params: Option<Vec<String>>,
    pub(super) nominal: bool,
}

#[derive(Clone, Copy)]
pub(super) struct EvalScope<'a> {
    pub(super) allow_any: bool,
    pub(super) allow_mixed_list: bool,
    pub(super) proof: bool,
    pub(super) cap_outer: Option<&'a BTreeSet<String>>,
    returns: Option<&'a sequences::Output>,
    yields: Option<&'a sequences::Output>,
}

impl<'a> EvalScope<'a> {
    pub(super) const fn new(allow_any: bool) -> Self {
        Self {
            allow_any,
            allow_mixed_list: false,
            proof: false,
            cap_outer: None,
            returns: None,
            yields: None,
        }
    }

    pub(super) const fn with_cap(self, cap_outer: Option<&'a BTreeSet<String>>) -> Self {
        Self { cap_outer, ..self }
    }
}

pub(super) struct SoundnessCtx<'a> {
    words: Option<words::Plan>,
    declarations: BTreeMap<&'a str, &'a prpl_syntax::ast::TypeDecl>,
    pub(super) file: &'a str,
    pub(super) sources: prpl_syntax::origins::Sources<'a>,
    pub(super) fn_sources: BTreeMap<String, Vec<&'a str>>,
    pub(super) field_query: Option<(&'a str, Option<SoundTy>)>,
    pub(super) enums: BTreeMap<String, BTreeSet<String>>,
    pub(super) enum_payloads: BTreeMap<(String, String), Vec<SoundTy>>,
    pub(super) records: BTreeMap<String, SoundRecordDef>,
    pub(super) fn_sigs: BTreeMap<String, Vec<SoundFnSig>>,
    pub(super) fn_decls: BTreeMap<String, Vec<FnDecl>>,
    external_arities: BTreeMap<String, usize>,
    pub(super) used_std: BTreeSet<String>,
    pub(super) standard_receivers: BTreeMap<&'a str, BTreeSet<prpl_syntax::Span>>,
    pub(super) current_ret: Option<(SoundTy, bool)>,
    pub(super) active_instantiations: BTreeSet<String>,
    pub(super) stats: type_stats::TypeStats,
    pub(super) diags: Vec<Diagnostic>,
}
