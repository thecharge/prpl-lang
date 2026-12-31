//! Fail-closed static HDL verification passes:
//! - `HDL001`: Latch-free completeness check on all `always_comb` blocks.
//! - `HDL002`: Tarjan SCC combinational-loop detection.
//! - `HDL003`: `Clock<D>` clock-domain crossing (CDC) safety verification.

use crate::ir::{ClockDomain, HdlDiagnostic, HdlModule};
use std::collections::{BTreeMap, BTreeSet};

/// Run all three static HDL verification passes and fail closed on any violation.
pub fn verify_hdl_module(module: &HdlModule) -> Result<(), Vec<HdlDiagnostic>> {
    let mut diags = Vec::new();
    diags.extend(check_latch_free(module));
    diags.extend(check_comb_loops_tarjan(module));
    diags.extend(check_clock_domain_crossings(module));
    if diags.is_empty() { Ok(()) } else { Err(diags) }
}

/// `HDL001`: Verify every signal assigned in an `always_comb` block is assigned on all paths
/// (either via `default_assigns` or in every branch including a catch-all `else` branch).
#[must_use]
pub fn check_latch_free(module: &HdlModule) -> Vec<HdlDiagnostic> {
    let mut diags = Vec::new();
    for block in &module.comb_blocks {
        let mut branch_targets: BTreeSet<&str> = BTreeSet::new();
        for br in &block.branches {
            for lhs in br.assigns.keys() {
                branch_targets.insert(lhs.as_str());
            }
        }
        let has_else = block.branches.iter().any(|b| b.cond.is_none());
        for target in branch_targets {
            if block.default_assigns.contains_key(target) {
                continue;
            }
            let covered_all = has_else
                && block
                    .branches
                    .iter()
                    .all(|b| b.assigns.contains_key(target));
            if !covered_all {
                diags.push(HdlDiagnostic {
                    code: "HDL001".to_owned(),
                    message: format!(
                        "inferred latch on signal `{target}` in always_comb `{}` (add default assignment or complete else branch)",
                        block.name
                    ),
                });
            }
        }
    }
    diags
}

/// `HDL002`: Detect combinational cycles (including self-loops) across all `always_comb` blocks
/// using Tarjan's strongly connected components (SCC) algorithm.
#[must_use]
pub fn check_comb_loops_tarjan(module: &HdlModule) -> Vec<HdlDiagnostic> {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for block in &module.comb_blocks {
        for (lhs, (_, deps)) in &block.default_assigns {
            let entry = adj.entry(lhs.clone()).or_default();
            for dep in deps {
                entry.insert(dep.clone());
            }
        }
        for br in &block.branches {
            for (lhs, (_, deps)) in &br.assigns {
                let entry = adj.entry(lhs.clone()).or_default();
                for dep in deps {
                    entry.insert(dep.clone());
                }
            }
        }
    }

    let sccs = tarjan_sccs(&adj);
    let mut diags = Vec::new();
    for mut scc in sccs {
        scc.sort();
        let is_self_loop =
            scc.len() == 1 && adj.get(&scc[0]).is_some_and(|deps| deps.contains(&scc[0]));
        if scc.len() > 1 || is_self_loop {
            diags.push(HdlDiagnostic {
                code: "HDL002".to_owned(),
                message: format!(
                    "combinational loop detected via Tarjan SCC: {}",
                    scc.join(" -> ")
                ),
            });
        }
    }
    diags
}

struct TarjanState<'a> {
    adj: &'a BTreeMap<String, BTreeSet<String>>,
    next_index: u32,
    indices: BTreeMap<String, u32>,
    lowlink: BTreeMap<String, u32>,
    on_stack: BTreeSet<String>,
    stack: Vec<String>,
    sccs: Vec<Vec<String>>,
}

impl TarjanState<'_> {
    fn strongconnect(&mut self, v: &str) {
        let idx = self.next_index;
        self.next_index += 1;
        self.indices.insert(v.to_owned(), idx);
        self.lowlink.insert(v.to_owned(), idx);
        self.stack.push(v.to_owned());
        self.on_stack.insert(v.to_owned());

        let neighbors: Vec<String> = self
            .adj
            .get(v)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        for w in neighbors {
            if !self.indices.contains_key(&w) {
                self.strongconnect(&w);
                let lw = self.lowlink[&w];
                let lv = self.lowlink[v];
                self.lowlink.insert(v.to_owned(), lv.min(lw));
            } else if self.on_stack.contains(&w) {
                let iw = self.indices[&w];
                let lv = self.lowlink[v];
                self.lowlink.insert(v.to_owned(), lv.min(iw));
            }
        }

        if self.lowlink[v] == self.indices[v] {
            let mut scc = Vec::new();
            while let Some(w) = self.stack.pop() {
                self.on_stack.remove(&w);
                let done = w == v;
                scc.push(w);
                if done {
                    break;
                }
            }
            self.sccs.push(scc);
        }
    }
}

fn tarjan_sccs(adj: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut state = TarjanState {
        adj,
        next_index: 0,
        indices: BTreeMap::new(),
        lowlink: BTreeMap::new(),
        on_stack: BTreeSet::new(),
        stack: Vec::new(),
        sccs: Vec::new(),
    };
    let nodes: Vec<String> = adj.keys().cloned().collect();
    for node in nodes {
        if !state.indices.contains_key(&node) {
            state.strongconnect(&node);
        }
    }
    state.sccs
}

/// `HDL003`: Verify every cross-domain signal read in `always_ff` crosses through an explicit
/// [`crate::ir::HdlCdcSynchronizer`] and that all synchronizer domains match declared signals.
#[must_use]
pub fn check_clock_domain_crossings(module: &HdlModule) -> Vec<HdlDiagnostic> {
    let mut domain_of: BTreeMap<&str, &ClockDomain> = BTreeMap::new();
    for port in &module.ports {
        if let Some(ref dom) = port.clock_domain {
            domain_of.insert(port.name.as_str(), dom);
        }
    }
    for sig in &module.signals {
        if let Some(ref dom) = sig.clock_domain {
            domain_of.insert(sig.name.as_str(), dom);
        }
    }
    for sync in &module.synchronizers {
        domain_of.insert(sync.dst_signal.as_str(), &sync.dst_domain);
    }

    let mut diags = Vec::new();
    for sync in &module.synchronizers {
        if sync.src_domain == sync.dst_domain {
            diags.push(HdlDiagnostic {
                code: "HDL003".to_owned(),
                message: format!(
                    "CDC synchronizer `{}` has identical src and dst domain `{}`",
                    sync.name, sync.src_domain.0
                ),
            });
        }
    }
    for ff in &module.ff_blocks {
        for (lhs, (_, deps)) in &ff.assigns {
            if let Some(&lhs_dom) = domain_of.get(lhs.as_str())
                && lhs_dom != &ff.clock
            {
                diags.push(HdlDiagnostic {
                    code: "HDL003".to_owned(),
                    message: format!(
                        "register `{lhs}` belongs to Clock<{}> but is driven in always_ff `{}` on Clock<{}>",
                        lhs_dom.0, ff.name, ff.clock.0
                    ),
                });
            }
            for dep in deps {
                if let Some(&dep_dom) = domain_of.get(dep.as_str())
                    && dep_dom != &ff.clock
                {
                    diags.push(HdlDiagnostic {
                        code: "HDL003".to_owned(),
                        message: format!(
                            "unsynchronized CDC crossing: `{dep}` (Clock<{}>) read in always_ff `{}` (Clock<{}>); insert Sync2Ff or AsyncFifo",
                            dep_dom.0, ff.name, ff.clock.0
                        ),
                    });
                }
            }
        }
    }
    diags
}
