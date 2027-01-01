//! Typed Hardware Description IR with explicit `Clock<D>` domains and CDC synchronizers.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Named clock domain (`Clock<D>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ClockDomain(pub String);

impl ClockDomain {
    /// Create a new [`ClockDomain`] identifier.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
}

/// Module port direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortDir {
    /// Input port.
    Input,
    /// Output port.
    Output,
    /// Bidirectional port.
    InOut,
}

impl PortDir {
    /// `SystemVerilog` keyword for this direction.
    #[must_use]
    pub const fn sv_keyword(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::InOut => "inout",
        }
    }
}

/// Top-level HDL module port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlPort {
    /// Port identifier.
    pub name: String,
    /// Direction (`input`, `output`, `inout`).
    pub dir: PortDir,
    /// Bit width (`>= 1`).
    pub width: u16,
    /// Whether this port uses two's-complement signed arithmetic (`logic signed`).
    #[serde(default)]
    pub signed: bool,
    /// Optional owning clock domain (`Clock<D>`).
    pub clock_domain: Option<ClockDomain>,
}

/// Internal wire or register declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlSignal {
    /// Signal identifier.
    pub name: String,
    /// Bit width (`>= 1`).
    pub width: u16,
    /// Whether this signal uses two's-complement signed arithmetic (`logic signed`).
    #[serde(default)]
    pub signed: bool,
    /// Owning clock domain (`None` for purely combinational/async signals).
    pub clock_domain: Option<ClockDomain>,
    /// True if driven by `always_ff` (register).
    pub is_reg: bool,
}

/// Synchronizer primitive kind for safe clock-domain crossings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CdcSyncKind {
    /// Standard 2-flip-flop synchronizer for single-bit control signals.
    Sync2Ff,
    /// Gray-coded asynchronous FIFO for multi-bit data words.
    AsyncFifo,
}

/// Explicit clock-domain crossing synchronizer bridging `src_domain -> dst_domain`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlCdcSynchronizer {
    /// Synchronizer instance name.
    pub name: String,
    /// Source signal in `src_domain`.
    pub src_signal: String,
    /// Source clock domain.
    pub src_domain: ClockDomain,
    /// Synchronized output signal in `dst_domain`.
    pub dst_signal: String,
    /// Destination clock domain.
    pub dst_domain: ClockDomain,
    /// Synchronizer topology.
    pub kind: CdcSyncKind,
}

/// One conditional branch inside an `always_comb` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlCombBranch {
    /// Branch condition expression (`None` denotes an unconditional `else` branch).
    pub cond: Option<String>,
    /// Signal assignments (`lhs -> (rhs_expr, referenced_signals)`).
    pub assigns: BTreeMap<String, (String, Vec<String>)>,
}

/// Combinational `always_comb` process block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlAlwaysComb {
    /// Logical block name for diagnostics.
    pub name: String,
    /// Default assignments executed before branches (`lhs -> (rhs_expr, referenced_signals)`).
    pub default_assigns: BTreeMap<String, (String, Vec<String>)>,
    /// Ordered conditional branches (`if / else if / else`).
    pub branches: Vec<HdlCombBranch>,
}

/// Synchronous `always_ff` register process bound to a single `Clock<D>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlAlwaysFf {
    /// Logical block name for diagnostics.
    pub name: String,
    /// Clock domain driving this register block.
    pub clock: ClockDomain,
    /// Optional active-high synchronous reset signal.
    pub reset: Option<String>,
    /// Non-blocking register updates (`lhs -> (rhs_expr, referenced_signals)`).
    pub assigns: BTreeMap<String, (String, Vec<String>)>,
}

/// `SystemVerilog` formal assertion property emitted under `` `ifdef FORMAL ``.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlSvaProperty {
    /// Assertion label.
    pub name: String,
    /// Clock domain for `@(posedge <clock>)`.
    pub clock: ClockDomain,
    /// Optional guard condition (`if (<guard>) assert(<expr>);`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<String>,
    /// Boolean assertion expression bound to emitted RTL nets/ports.
    pub expr: String,
    /// True when this property checks next-cycle reset behavior (`f_past_valid && $past(rst)`).
    #[serde(default)]
    pub is_reset_check: bool,
}

/// Complete typed HDL module ready for static verification and `SystemVerilog` emission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlModule {
    /// Top-level `SystemVerilog` module name.
    pub name: String,
    /// Declared clock domains.
    pub clocks: BTreeSet<ClockDomain>,
    /// Module ports.
    pub ports: Vec<HdlPort>,
    /// Internal signals/registers.
    pub signals: Vec<HdlSignal>,
    /// Explicit CDC synchronizers.
    pub synchronizers: Vec<HdlCdcSynchronizer>,
    /// Combinational blocks.
    pub comb_blocks: Vec<HdlAlwaysComb>,
    /// Sequential `always_ff` blocks.
    pub ff_blocks: Vec<HdlAlwaysFf>,
    /// Formal SVA properties.
    pub sva_properties: Vec<HdlSvaProperty>,
}

/// Static HDL verification diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdlDiagnostic {
    /// Stable diagnostic code (`HDL001` latch, `HDL002` comb-loop, `HDL003` CDC).
    pub code: String,
    /// Human-readable error detail.
    pub message: String,
}
