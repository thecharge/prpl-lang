//! PRPL compile-time expansion crate (`S-DEC-4..7`, `S-TYP-16`, `S-FN-4`, `S-TOOL-6`):
//! bounded capability-free `@decorator` evaluator, generic monomorphizer, and
//! reachability tree shaker (`prpl shake`).

pub mod decorators;
pub mod monomorph;
pub mod shake;

pub use decorators::{DecoratorBudget, DecoratorExpandResult, expand_decorators};
pub use monomorph::{InstantiationKey, MAX_MONO_DEPTH, MonomorphResult, monomorphize_program};
pub use shake::{ShakeResult, shake_program};
