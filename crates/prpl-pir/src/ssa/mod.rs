//! Arena-allocated typed SSA IR (`Task 6.1`):
//! regions, lexical scopes, `defer` unwind edges, `Sync`/`MayWait` coloring,
//! erased physical units, `@pack`/`@align` layouts, taint labels, bounds/assert facts,
//! and mandatory structural SSA verifier (`verify_ssa_module`).

mod builder;
mod expr;
mod types;
mod verify;

pub use builder::lower_to_ssa;
pub use types::{
    BlockId, BoundsFact, RecordLayoutMeta, RegionId, SsaArena, SsaBlock, SsaFn, SsaInst, SsaModule,
    SsaTerminator, SsaValue, TaintTag, ValueId,
};
pub use verify::{render_ssa_module, verify_ssa_module};
