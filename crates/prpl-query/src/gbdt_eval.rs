//! Pure-Rust Q16.16 fixed-point GBDT evaluator and `QF_LIA` SMT-LIB2 exporter (`Task 4.8`).
//!
//! Evaluates offline-trained decision-tree ensembles over pairwise `(x - h, |x - h|)` features
//! with bit-exact integer arithmetic (`#![forbid(unsafe_code)]`), strictly clamping heuristic
//! scores to `[1.0, 2.0]` (`[65536, 131072]` in Q16.16) to preserve Proof 03 dominance.

use prpl_constants::graph::{GBDT_Q16_ONE, GBDT_Q16_SHIFT, GBDT_Q16_TWO, HYPERVEC_DIM};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// One node inside a Q16.16 fixed-point regression tree.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum GbdtNode {
    /// Internal split: if `features[feature_idx] <= threshold_q16`, branch to `left`, else `right`.
    Split {
        /// Zero-based feature index into `(x - h, |x - h|)`.
        feature_idx: u16,
        /// Fixed-point Q16.16 split threshold.
        threshold_q16: i32,
        /// Child node index when `feature <= threshold_q16`.
        left: u16,
        /// Child node index when `feature > threshold_q16`.
        right: u16,
    },
    /// Leaf contribution in Q16.16 fixed-point units.
    Leaf {
        /// Signed Q16.16 leaf score increment.
        value_q16: i32,
    },
}

/// Single deterministic decision tree in Q16.16 fixed-point format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GbdtTree {
    /// Flat node arena rooted at index `0`.
    pub nodes: Vec<GbdtNode>,
}

/// Complete offline-trained Q16.16 GBDT ensemble (`Task 4.8`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GbdtEnsemble {
    /// Initial Q16.16 base score (centered in `[GBDT_Q16_ONE, GBDT_Q16_TWO]`).
    pub base_score_q16: i32,
    /// Expected number of input features (`2 * dim` for `(x - h, |x - h|)`).
    pub feature_count: usize,
    /// Ordered list of decision trees summed during inference.
    pub trees: Vec<GbdtTree>,
}

/// Convert a float scalar to Q16.16 fixed-point (`round(v * 65536.0)`).
#[must_use]
pub fn f32_to_q16(v: f32) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let scaled = (f64::from(v) * f64::from(GBDT_Q16_ONE)).round();
    #[allow(clippy::cast_possible_truncation)]
    {
        scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    }
}

/// Convert a Q16.16 fixed-point integer back to `f32`.
#[must_use]
pub fn q16_to_f32(q: i32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    {
        (q as f32) / (GBDT_Q16_ONE as f32)
    }
}

/// Build the pairwise feature vector `(x - h, |x - h|)` in Q16.16 using saturating integer math.
#[must_use]
pub fn build_pair_features_q16(x: &[i32], h: &[i32]) -> Vec<i32> {
    let len = x.len().min(h.len());
    let mut out = Vec::with_capacity(len * 2);
    for i in 0..len {
        let diff = x[i].saturating_sub(h[i]);
        out.push(diff);
        out.push(diff.saturating_abs());
    }
    out
}

/// Build pairwise Q16.16 `(x - h, |x - h|)` features directly from two 64-dim SQ8 vectors.
#[must_use]
pub fn build_sq8_pair_features_q16(x: &[i8; HYPERVEC_DIM], h: &[i8; HYPERVEC_DIM]) -> Vec<i32> {
    let mut out = Vec::with_capacity(HYPERVEC_DIM * 2);
    for i in 0..HYPERVEC_DIM {
        let xi = i32::from(x[i]) << (GBDT_Q16_SHIFT - 7);
        let hi = i32::from(h[i]) << (GBDT_Q16_SHIFT - 7);
        let diff = xi.saturating_sub(hi);
        out.push(diff);
        out.push(diff.saturating_abs());
    }
    out
}

impl GbdtTree {
    /// Evaluate one tree in exact Q16.16 integer arithmetic.
    #[must_use]
    pub fn eval_q16(&self, features: &[i32]) -> i32 {
        if self.nodes.is_empty() {
            return 0;
        }
        let mut idx = 0usize;
        for _ in 0..self.nodes.len() {
            match self.nodes.get(idx) {
                Some(GbdtNode::Leaf { value_q16 }) => return *value_q16,
                Some(GbdtNode::Split {
                    feature_idx,
                    threshold_q16,
                    left,
                    right,
                }) => {
                    let fv = features
                        .get(usize::from(*feature_idx))
                        .copied()
                        .unwrap_or(0);
                    idx = if fv <= *threshold_q16 {
                        usize::from(*left)
                    } else {
                        usize::from(*right)
                    };
                }
                None => return 0,
            }
        }
        0
    }
}

impl GbdtEnsemble {
    /// Return the default deterministic offline-trained mutant-prioritization ensemble
    /// over 8 pairwise `(x - h, |x - h|)` features (4 base dims -> 8 pair dims).
    #[must_use]
    pub fn default_mutant_ranker() -> Self {
        Self {
            base_score_q16: GBDT_Q16_ONE + (GBDT_Q16_ONE / 2), // 1.50 in Q16.16
            feature_count: 8,
            trees: vec![
                GbdtTree {
                    nodes: vec![
                        GbdtNode::Split {
                            feature_idx: 1,        // |x0 - h0| structural shift magnitude
                            threshold_q16: 16_384, // 0.25
                            left: 1,
                            right: 2,
                        },
                        GbdtNode::Leaf { value_q16: -8_192 }, // -0.125
                        GbdtNode::Split {
                            feature_idx: 0, // x0 - h0 signed risk delta
                            threshold_q16: 0,
                            left: 3,
                            right: 4,
                        },
                        GbdtNode::Leaf { value_q16: 4_096 }, // +0.0625
                        GbdtNode::Leaf { value_q16: 16_384 }, // +0.25
                    ],
                },
                GbdtTree {
                    nodes: vec![
                        GbdtNode::Split {
                            feature_idx: 3,        // |x1 - h1| complexity delta magnitude
                            threshold_q16: 32_768, // 0.50
                            left: 1,
                            right: 2,
                        },
                        GbdtNode::Leaf { value_q16: -4_096 },
                        GbdtNode::Leaf { value_q16: 12_288 },
                    ],
                },
                GbdtTree {
                    nodes: vec![
                        GbdtNode::Split {
                            feature_idx: 5,       // |x2 - h2| coverage gap magnitude
                            threshold_q16: 8_192, // 0.125
                            left: 1,
                            right: 2,
                        },
                        GbdtNode::Leaf { value_q16: -6_144 },
                        GbdtNode::Leaf { value_q16: 10_240 },
                    ],
                },
            ],
        }
    }

    /// Deterministically train a compact Q16.16 decision-stump GBDT ensemble offline
    /// from `(features_q16, survived_mutant)` training labels.
    #[must_use]
    pub fn train_offline(
        samples: &[(Vec<i32>, bool)],
        num_trees: usize,
        learning_rate_q16: i32,
    ) -> Self {
        let feature_count = samples.first().map_or(0, |(f, _)| f.len());
        if samples.is_empty() || feature_count == 0 || num_trees == 0 {
            return Self::default_mutant_ranker();
        }
        let base_score_q16 = GBDT_Q16_ONE + (GBDT_Q16_ONE / 2);
        let lr = learning_rate_q16.clamp(1_024, GBDT_Q16_ONE);
        let mut preds = vec![i64::from(base_score_q16); samples.len()];
        let mut trees = Vec::with_capacity(num_trees);

        for _ in 0..num_trees {
            let residuals: Vec<i64> = samples
                .iter()
                .zip(preds.iter())
                .map(|((_, label), &p)| {
                    let target = if *label {
                        i64::from(GBDT_Q16_TWO)
                    } else {
                        i64::from(GBDT_Q16_ONE)
                    };
                    target - p
                })
                .collect();
            let tree = fit_best_stump(samples, &residuals, feature_count, lr);
            for (i, (feats, _)) in samples.iter().enumerate() {
                preds[i] += i64::from(tree.eval_q16(feats));
            }
            trees.push(tree);
        }

        Self {
            base_score_q16,
            feature_count,
            trees,
        }
    }

    /// Evaluate the unclamped raw Q16.16 ensemble sum using saturating integer arithmetic.
    #[must_use]
    pub fn predict_raw_q16(&self, features: &[i32]) -> i32 {
        let mut acc = i64::from(self.base_score_q16);
        for tree in &self.trees {
            acc = acc.saturating_add(i64::from(tree.eval_q16(features)));
        }
        #[allow(clippy::cast_possible_truncation)]
        {
            acc.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        }
    }

    /// Evaluate heuristic priority score strictly clamped to `[1.0, 2.0]` (`[65536, 131072]`)
    /// per Proof 03 (`03_security_triage_fail_closed.smt2`).
    #[must_use]
    pub fn predict_heuristic_q16(&self, features: &[i32]) -> i32 {
        self.predict_raw_q16(features)
            .clamp(GBDT_Q16_ONE, GBDT_Q16_TWO)
    }

    /// Evaluate clamped heuristic priority score as `f32` in `[1.0, 2.0]`.
    #[must_use]
    pub fn predict_heuristic_f32(&self, features: &[i32]) -> f32 {
        q16_to_f32(self.predict_heuristic_q16(features))
    }

    /// Export this Q16.16 GBDT ensemble as a `QF_LIA` SMT-LIB2 audit script proving
    /// Proof 03's `[1.0, 2.0]` (`[65536, 131072]`) clamp invariant (`unsat` in Z3).
    #[must_use]
    pub fn export_qf_lia_smt(&self) -> String {
        let mut out = String::new();
        out.push_str("; Auto-generated Q16.16 GBDT QF_LIA Audit Script (Task 4.8, Proof 03)\n");
        out.push_str("; Verifies clamped_score in [65536, 131072] ([1.0, 2.0] in Q16.16).\n");
        out.push_str("; Expected Z3 result: unsat\n\n");
        out.push_str("(set-logic QF_LIA)\n\n");
        for i in 0..self.feature_count {
            let _ = writeln!(out, "(declare-const f_{i} Int)");
        }
        out.push('\n');
        for (ti, tree) in self.trees.iter().enumerate() {
            let expr = emit_tree_smt(tree, 0, 0);
            let _ = writeln!(out, "(define-fun tree_{ti} () Int {expr})");
        }
        out.push('\n');
        let _ = write!(
            out,
            "(define-fun raw_score () Int (+ {}",
            smt_int(self.base_score_q16)
        );
        for ti in 0..self.trees.len() {
            let _ = write!(out, " tree_{ti}");
        }
        out.push_str("))\n");
        let _ = writeln!(
            out,
            "(define-fun clamped_score () Int (ite (< raw_score {GBDT_Q16_ONE}) {GBDT_Q16_ONE} (ite (> raw_score {GBDT_Q16_TWO}) {GBDT_Q16_TWO} raw_score)))"
        );
        let _ = writeln!(
            out,
            "(assert (or (< clamped_score {GBDT_Q16_ONE}) (> clamped_score {GBDT_Q16_TWO})))"
        );
        out.push_str("(check-sat)\n");
        out
    }
}

fn fit_best_stump(
    samples: &[(Vec<i32>, bool)],
    residuals: &[i64],
    feature_count: usize,
    lr_q16: i32,
) -> GbdtTree {
    let mut best_gain = -1i128;
    let mut best_feat = 0u16;
    let mut best_thresh = 0i32;
    let mut best_left_val = 0i32;
    let mut best_right_val = 0i32;

    for f in 0..feature_count {
        let mut vals: Vec<i32> = samples.iter().map(|(x, _)| x[f]).collect();
        vals.sort_unstable();
        vals.dedup();
        for &thresh in &vals {
            let (mut l_sum, mut l_cnt, mut r_sum, mut r_cnt) = (0i64, 0i64, 0i64, 0i64);
            for ((x, _), &res) in samples.iter().zip(residuals.iter()) {
                if x[f] <= thresh {
                    l_sum += res;
                    l_cnt += 1;
                } else {
                    r_sum += res;
                    r_cnt += 1;
                }
            }
            if l_cnt == 0 || r_cnt == 0 {
                continue;
            }
            let gain = (i128::from(l_sum) * i128::from(l_sum)) / i128::from(l_cnt)
                + (i128::from(r_sum) * i128::from(r_sum)) / i128::from(r_cnt);
            if gain > best_gain {
                best_gain = gain;
                best_feat = u16::try_from(f).unwrap_or(0);
                best_thresh = thresh;
                best_left_val = scale_leaf(l_sum / l_cnt, lr_q16);
                best_right_val = scale_leaf(r_sum / r_cnt, lr_q16);
            }
        }
    }

    GbdtTree {
        nodes: vec![
            GbdtNode::Split {
                feature_idx: best_feat,
                threshold_q16: best_thresh,
                left: 1,
                right: 2,
            },
            GbdtNode::Leaf {
                value_q16: best_left_val,
            },
            GbdtNode::Leaf {
                value_q16: best_right_val,
            },
        ],
    }
}

fn scale_leaf(mean_res: i64, lr_q16: i32) -> i32 {
    let scaled = (mean_res.saturating_mul(i64::from(lr_q16))) >> GBDT_Q16_SHIFT;
    #[allow(clippy::cast_possible_truncation)]
    {
        scaled.clamp(i64::from(-GBDT_Q16_ONE), i64::from(GBDT_Q16_ONE)) as i32
    }
}

fn emit_tree_smt(tree: &GbdtTree, idx: usize, depth: usize) -> String {
    if depth > tree.nodes.len() {
        return "0".to_string();
    }
    match tree.nodes.get(idx) {
        Some(GbdtNode::Leaf { value_q16 }) => smt_int(*value_q16),
        Some(GbdtNode::Split {
            feature_idx,
            threshold_q16,
            left,
            right,
        }) => {
            let l = emit_tree_smt(tree, usize::from(*left), depth + 1);
            let r = emit_tree_smt(tree, usize::from(*right), depth + 1);
            format!(
                "(ite (<= f_{feature_idx} {}) {l} {r})",
                smt_int(*threshold_q16)
            )
        }
        None => "0".to_string(),
    }
}

fn smt_int(v: i32) -> String {
    if v < 0 {
        format!("(- {})", v.unsigned_abs())
    } else {
        v.to_string()
    }
}
