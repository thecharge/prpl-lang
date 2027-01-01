//! Typed valid-program generator and delta-shrinker (`prpl-smith`, `Task 14.2`).
//!
//! Generates deterministic, well-typed PRPL programs exercising closures, records,
//! enums/`is` matching, lists, `defer`, `for`/`skip`/`stop`, bounded recursion,
//! checked integer and IEEE-754 floating-point ops, and optional `mem.limit` scopes.

use std::fmt::Write as _;

/// Deterministic xorshift64* PRNG for reproducible program generation.
#[derive(Debug, Clone)]
pub struct SmithRng {
    state: u64,
}

impl SmithRng {
    /// Create a new PRNG from a non-zero seed (0 is remapped to a fixed constant).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    /// Generate the next pseudo-random `u64`.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Generate an integer in `[lo, hi)`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        let span = u64::try_from(hi - lo).unwrap_or(1).max(1);
        lo + (self.next_u64() % span).cast_signed()
    }

    /// Generate a boolean with ~50% probability.
    pub fn coin(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }
}

/// Target feature profile for `prpl-smith` generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmithProfile {
    /// Full language surface: closures, records, enums/`is`, lists, `std/map`, refinement casts, `defer`, `mem.limit`.
    Full,
    /// Direct Cranelift native `.o` PIR subset: typed records, lists, loops, recursion, int/float ops.
    CraneliftSubset,
}

/// Feature toggles for `prpl-smith` program generation.
#[derive(Debug, Clone, Copy)]
pub struct SmithConfig {
    /// Target feature profile (`Full` or `CraneliftSubset`).
    pub profile: SmithProfile,
    /// Include `std/mem` and a `mem.limit` scope (requires `--level 2`).
    pub include_mem_limit: bool,
    /// Include IEEE-754 float arithmetic and rounding checks.
    pub include_floats: bool,
    /// Include a `defer` statement inside a helper function.
    pub include_defer: bool,
}

impl Default for SmithConfig {
    fn default() -> Self {
        Self {
            profile: SmithProfile::Full,
            include_mem_limit: true,
            include_floats: true,
            include_defer: true,
        }
    }
}

impl SmithConfig {
    /// Configuration restricted to the direct Cranelift native `.o` PIR subset.
    #[must_use]
    pub fn cranelift_subset() -> Self {
        Self {
            profile: SmithProfile::CraneliftSubset,
            include_mem_limit: false,
            include_floats: true,
            include_defer: false,
        }
    }

    const fn is_full(self) -> bool {
        matches!(self.profile, SmithProfile::Full)
    }
}

fn emit_helpers(out: &mut String, rng: &mut SmithRng, cfg: SmithConfig) {
    let mult = rng.range(2, 7);
    let bias = rng.range(-15, 16);
    out.push_str("type Pair = { left: int, right: int }\n");
    if cfg.is_full() {
        out.push_str("type NonZeroSmall = int(-100000, 100000) check(v => v != 0, `nonzero`)\n");
        out.push_str(
            "enum Op { Add(int), Sub(int), Mul(int) }\n\
             fn apply_op(op: Op, base: int): int {\n\
                 if op is Op.Add(k) { return base + k }\n\
                 if op is Op.Sub(k) { return base - k }\n\
                 if op is Op.Mul(k) { return base * k }\n\
                 return base\n\
             }\n",
        );
    }
    let _ = write!(
        out,
        "fn rec_sum(n: int, acc: int): int {{\n\
             if n <= 0 {{ return acc }}\n\
             return rec_sum(n - 1, acc + n)\n\
         }}\n"
    );
    emit_run_helper(out, mult, bias, cfg);
}

fn emit_run_helper(out: &mut String, mult: i64, bias: i64, cfg: SmithConfig) {
    let defer_stmt = if cfg.include_defer {
        "    defer print(`defer_ok`)\n"
    } else {
        ""
    };
    if cfg.is_full() {
        let _ = write!(
            out,
            "fn run_helper(x: int): int {{\n\
             {defer_stmt}\
                 let scale = (v) => v * {mult} + {bias}\n\
                 let pair: Pair = {{ left: scale(x), right: rec_sum(4, x) }}\n\
                 return pair.left + pair.right\n\
             }}\n"
        );
    } else {
        let _ = write!(
            out,
            "fn run_helper(x: int): int {{\n\
             {defer_stmt}\
                 let scaled = x * {mult} + {bias}\n\
                 let pair: Pair = {{ left: scaled, right: rec_sum(4, x) }}\n\
                 return pair.left + pair.right\n\
             }}\n"
        );
    }
}

fn emit_loop_step(out: &mut String, rng: &mut SmithRng, b: i64, cfg: SmithConfig) {
    if cfg.is_full() {
        let op_variant = match rng.next_u64() % 3 {
            0 => format!("Op.Add({b})"),
            1 => format!("Op.Sub({b})"),
            _ => format!("Op.Mul({})", rng.range(2, 5)),
        };
        let _ = writeln!(out, "    total += apply_op({op_variant}, i)");
    } else {
        let mul = rng.range(2, 5);
        let _ = writeln!(out, "    total += i * {mul} + {b}");
    }
}

fn emit_extra_features(out: &mut String, rng: &mut SmithRng, a: i64, b: i64, cfg: SmithConfig) {
    if cfg.include_floats {
        let denom = rng.range(2, 9);
        if cfg.is_full() {
            let _ = writeln!(
                out,
                "let fnum = (total + {b}) as float or 0.0\n\
                 let fden = {denom} as float or 1.0\n\
                 let fval = fnum / fden\n\
                 print(`flt={{fval > 0.0}}`)"
            );
        } else {
            let _ = writeln!(
                out,
                "let fnum = {a}.5 + {b}.25\n\
                 let fden = {denom}.0\n\
                 let fval = fnum / fden\n\
                 print(`flt={{fval > 0.0}}`)"
            );
        }
    }
    if cfg.is_full() {
        let _ = writeln!(
            out,
            "let ref_v = h as NonZeroSmall or 1\n\
             print(`ref={{ref_v}}`)\n\
             let kv = map.set(map.set(map.new(), `t`, total), `h`, h)\n\
             print(`mlen={{map.len(kv)}} has_t={{map.has(kv, `t`)}}`)"
        );
    }
    if cfg.include_mem_limit {
        let _ = writeln!(
            out,
            "let bounded = mem.limit(4<MB>) {{\n\
                 let xs = [total, h, q, r]\n\
                 return xs[0] + xs[1] + xs[2] + xs[3]\n\
             }} or -1\n\
             print(`bounded={{bounded}}`)"
        );
    }
}

fn emit_main_body(out: &mut String, rng: &mut SmithRng, cfg: SmithConfig) {
    let a = rng.range(-40, 40);
    let b = rng.range(1, 17);
    let c = rng.range(-20, 25);
    let n = rng.range(3, 10);
    let skip_idx = rng.range(0, n);
    let stop_idx = rng.range(skip_idx + 1, n + 2);

    let _ = write!(
        out,
        "let seeds = [{a}, {b}, {c}]\n\
         let mut total = seeds[0]\n\
         for i in 0..{n} {{\n\
             if i == {skip_idx} {{ skip }}\n\
             if i == {stop_idx} {{ stop }}\n"
    );
    emit_loop_step(out, rng, b, cfg);
    let q_expr = if cfg.is_full() {
        format!("div(h, {b})")
    } else {
        format!("(h - (h % {b}))")
    };
    let _ = write!(
        out,
        "}}\n\
         let h = run_helper(total)\n\
         let q = {q_expr}\n\
         let r = h % {b}\n\
         print(`total={{total}} h={{h}} q={{q}} r={{r}}`)\n"
    );
    emit_extra_features(out, rng, a, b, cfg);
}

/// Generate a deterministic, well-typed PRPL program from `seed`.
#[must_use]
pub fn generate_typed_program(seed: u64, cfg: &SmithConfig) -> String {
    let mut rng = SmithRng::new(seed);
    let mut out = String::new();
    if cfg.include_mem_limit {
        out.push_str("use `std/mem`\n");
    }
    if cfg.is_full() {
        out.push_str("use `std/map`\n");
    }
    emit_helpers(&mut out, &mut rng, *cfg);
    emit_main_body(&mut out, &mut rng, *cfg);
    out
}

/// Delta-debugging (`ddmin`) line shrinker: reduces `source` to a minimal subset of lines
/// that still satisfies `still_fails`.
pub fn shrink_program<F>(source: &str, mut still_fails: F) -> String
where
    F: FnMut(&str) -> bool,
{
    let mut lines: Vec<&str> = source.lines().collect();
    if lines.len() <= 1 || !still_fails(source) {
        return source.to_owned();
    }
    let mut chunk_size = lines.len() / 2;
    while chunk_size >= 1 {
        let mut idx = 0usize;
        let mut reduced = false;
        while idx < lines.len() {
            let end = (idx + chunk_size).min(lines.len());
            if end - idx == lines.len() {
                break;
            }
            let mut candidate = Vec::with_capacity(lines.len() - (end - idx));
            candidate.extend_from_slice(&lines[..idx]);
            candidate.extend_from_slice(&lines[end..]);
            let text = join_lines(&candidate);
            if still_fails(&text) {
                lines = candidate;
                reduced = true;
            } else {
                idx = end;
            }
        }
        if !reduced {
            chunk_size /= 2;
        } else if chunk_size > lines.len() / 2 {
            chunk_size = (lines.len() / 2).max(1);
        }
    }
    join_lines(&lines)
}

fn join_lines(lines: &[&str]) -> String {
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}
