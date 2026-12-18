//! Shared PRPL scalar type names for diagnostics, validation, and editor hints.

/// A list of any element type, including packed numeric storage.
pub const LIST: &str = "list";
/// A record of any shape.
pub const RECORD: &str = "record";
/// The PRPL int type.
pub const INT: &str = "int";
/// Lossless unsigned JSON identifier.
pub const UINT64: &str = "uint64";
/// The PRPL float type.
pub const FLOAT: &str = "float";
/// The PRPL text type.
pub const TEXT: &str = "text";
/// The PRPL bool type.
pub const BOOL: &str = "bool";
/// The PRPL void type.
pub const VOID: &str = "void";
/// The PRPL null type.
pub const NULL: &str = "null";
/// Opaque input before a checked conversion.
pub const DATA: &str = "Data";
/// A value whose static type is unresolved.
pub const UNKNOWN: &str = "unknown";
