//! Scalar domains and byte strides for native numerical arrays.

mod elementwise;
mod layout;
mod npy;
mod reduction;
mod sampling;
mod selection;
mod sequence;
mod storage;
pub use elementwise::{ElementOp, exact_float};
pub use layout::{ArrayError, Layout};
pub use npy::Npy;
pub use reduction::Reduction;
pub use sampling::Stream;
pub use sequence::{IntegerRange, Linspace};
pub use storage::{Array, Element, Transfer, WriteView};

pub use prpl_stdlib_meta::array::{DType, MAX_RANK, MEMBERS, NAMES, arity};
