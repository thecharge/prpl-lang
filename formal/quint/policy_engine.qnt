// Quint Formal Specification: Hypergraph Policy Engine Lifecycle & Invariants
// (`formal/quint/policy_engine.qnt`)
module policy_engine {
  // Policy IDs:
  //   1 = Locked STRIDE security control (Enforce, stoppable, locked)
  //   2 = Locked Metric Ratchet gate (Enforce, stoppable, locked)
  //   3 = Unlocked experimental/custom policy (Warn, non-stoppable, unlocked)
  pure val POLICIES = Set(1, 2, 3)

  // Mode lattice: OFF(0) < AUDIT(1) < WARN(2) < ENFORCE(3)
  pure val MODE_OFF = 0
  pure val MODE_AUDIT = 1
  pure val MODE_WARN = 2
  pure val MODE_ENFORCE = 3
  pure val MODES = Set(0, 1, 2, 3)

  // Verdict domain: PASS(0), WARN(1), FAIL(2), ERROR(3)
  pure val V_PASS = 0
  pure val V_WARN = 1
  pure val V_FAIL = 2
  pure val V_ERROR = 3
  pure val VERDICTS = Set(0, 1, 2, 3)

  // Global Decision lattice: ALLOW(0) < WARN(1) < HALT(2)
  pure val D_ALLOW = 0
  pure val D_WARN = 1
  pure val D_HALT = 2

  var loaded: bool
  var root_mode: int -> int
  var root_stoppable: int -> bool
  var root_locked: int -> bool

  var eff_mode: int -> int
  var eff_stoppable: int -> bool
  var eff_locked: int -> bool
  var active_policies: Set[int]

  var verdicts: int -> int
  var evaluated: bool
  var global_decision: int
  var release_allowed: bool

  var init_baseline_hi: int
  var init_baseline_lo: int
  var baseline_hi: int
  var baseline_lo: int

  pure def max_int(a: int, b: int): int =
    if (a >= b) a else b

  pure def min_int(a: int, b: int): int =
    if (a <= b) a else b

  pure def policy_effect(mode: int, stoppable: bool, verdict: int): int =
    if (mode == MODE_ENFORCE and stoppable and (verdict == V_FAIL or verdict == V_ERROR))
      D_HALT
    else if (mode == MODE_ENFORCE and not(stoppable) and (verdict == V_FAIL or verdict == V_ERROR))
      D_WARN
    else if (mode == MODE_WARN and (verdict == V_WARN or verdict == V_FAIL or verdict == V_ERROR))
      D_WARN
    else
      D_ALLOW

  pure def compose_decision(d1: int, d2: int): int =
    max_int(d1, d2)

  pure def compute_global(
    active: Set[int],
    modes: int -> int,
    stops: int -> bool,
    vs: int -> int
  ): int =
    active.fold(D_ALLOW, (acc, p) =>
      compose_decision(acc, policy_effect(modes.get(p), stops.get(p), vs.get(p)))
    )

  action init = all {
    loaded' = false,
    root_mode' = Map(1 -> MODE_ENFORCE, 2 -> MODE_ENFORCE, 3 -> MODE_WARN),
    root_stoppable' = Map(1 -> true, 2 -> true, 3 -> false),
    root_locked' = Map(1 -> true, 2 -> true, 3 -> false),
    eff_mode' = Map(1 -> MODE_ENFORCE, 2 -> MODE_ENFORCE, 3 -> MODE_WARN),
    eff_stoppable' = Map(1 -> true, 2 -> true, 3 -> false),
    eff_locked' = Map(1 -> true, 2 -> true, 3 -> false),
    active_policies' = Set(),
    verdicts' = Map(1 -> V_PASS, 2 -> V_PASS, 3 -> V_PASS),
    evaluated' = false,
    global_decision' = D_ALLOW,
    release_allowed' = false,
    init_baseline_hi' = 80,
    init_baseline_lo' = 200,
    baseline_hi' = 80,
    baseline_lo' = 200,
  }

  // Load the root/org policy pack
  action loadRootPack: bool = all {
    not(loaded),
    loaded' = true,
    root_mode' = root_mode,
    root_stoppable' = root_stoppable,
    root_locked' = root_locked,
    eff_mode' = root_mode,
    eff_stoppable' = root_stoppable,
    eff_locked' = root_locked,
    active_policies' = POLICIES,
    verdicts' = verdicts,
    evaluated' = false,
    global_decision' = D_ALLOW,
    release_allowed' = false,
    init_baseline_hi' = init_baseline_hi,
    init_baseline_lo' = init_baseline_lo,
    baseline_hi' = baseline_hi,
    baseline_lo' = baseline_lo,
  }

  // Apply an external/experiment overlay pack with locked non-weakening enforcement
  action applyOverlay(p: int, ov_mode: int, ov_stop: bool, ov_locked: bool): bool = all {
    loaded,
    POLICIES.contains(p),
    MODES.contains(ov_mode),
    loaded' = loaded,
    root_mode' = root_mode,
    root_stoppable' = root_stoppable,
    root_locked' = root_locked,
    eff_mode' = if (eff_locked.get(p))
      eff_mode.set(p, max_int(eff_mode.get(p), ov_mode))
    else
      eff_mode.set(p, ov_mode),
    eff_stoppable' = if (eff_locked.get(p))
      eff_stoppable.set(p, eff_stoppable.get(p) or ov_stop)
    else
      eff_stoppable.set(p, ov_stop),
    eff_locked' = eff_locked.set(p, eff_locked.get(p) or ov_locked),
    active_policies' = active_policies,
    verdicts' = verdicts,
    evaluated' = false,
    global_decision' = D_ALLOW,
    release_allowed' = false,
    init_baseline_hi' = init_baseline_hi,
    init_baseline_lo' = init_baseline_lo,
    baseline_hi' = baseline_hi,
    baseline_lo' = baseline_lo,
  }

  // Add or remove an unlocked policy; locked policies cannot be removed
  action toggleUnlockedPolicy(p: int, enable: bool): bool = all {
    loaded,
    POLICIES.contains(p),
    not(eff_locked.get(p)),
    loaded' = loaded,
    root_mode' = root_mode,
    root_stoppable' = root_stoppable,
    root_locked' = root_locked,
    eff_mode' = eff_mode,
    eff_stoppable' = eff_stoppable,
    eff_locked' = eff_locked,
    active_policies' = if (enable)
      active_policies.union(Set(p))
    else
      active_policies.exclude(Set(p)),
    verdicts' = verdicts,
    evaluated' = false,
    global_decision' = D_ALLOW,
    release_allowed' = false,
    init_baseline_hi' = init_baseline_hi,
    init_baseline_lo' = init_baseline_lo,
    baseline_hi' = baseline_hi,
    baseline_lo' = baseline_lo,
  }

  // Evaluate active policies across languages/evaluators (STRIDE + MetricRatchet + Custom)
  action evaluatePolicies(v_stride: int, cur_hi: int, cur_lo: int, v_custom: int): bool = {
    val v_ratchet = if (cur_hi >= baseline_hi and cur_lo <= baseline_lo) V_PASS else V_FAIL
    val next_verdicts = Map(1 -> v_stride, 2 -> v_ratchet, 3 -> v_custom)
    val next_dec = compute_global(active_policies, eff_mode, eff_stoppable, next_verdicts)
    all {
      loaded,
      VERDICTS.contains(v_stride),
      VERDICTS.contains(v_custom),
      loaded' = loaded,
      root_mode' = root_mode,
      root_stoppable' = root_stoppable,
      root_locked' = root_locked,
      eff_mode' = eff_mode,
      eff_stoppable' = eff_stoppable,
      eff_locked' = eff_locked,
      active_policies' = active_policies,
      verdicts' = next_verdicts,
      evaluated' = true,
      global_decision' = next_dec,
      release_allowed' = (next_dec != D_HALT),
      init_baseline_hi' = init_baseline_hi,
      init_baseline_lo' = init_baseline_lo,
      baseline_hi' = baseline_hi,
      baseline_lo' = baseline_lo,
    }
  }

  // Ratchet release baselines monotonically when release is allowed
  action ratchetRelease(cur_hi: int, cur_lo: int): bool = all {
    loaded,
    evaluated,
    release_allowed,
    global_decision != D_HALT,
    cur_hi >= baseline_hi,
    cur_lo <= baseline_lo,
    loaded' = loaded,
    root_mode' = root_mode,
    root_stoppable' = root_stoppable,
    root_locked' = root_locked,
    eff_mode' = eff_mode,
    eff_stoppable' = eff_stoppable,
    eff_locked' = eff_locked,
    active_policies' = active_policies,
    verdicts' = verdicts,
    evaluated' = false,
    global_decision' = D_ALLOW,
    release_allowed' = false,
    init_baseline_hi' = init_baseline_hi,
    init_baseline_lo' = init_baseline_lo,
    baseline_hi' = max_int(baseline_hi, cur_hi),
    baseline_lo' = min_int(baseline_lo, cur_lo),
  }

  action step = any {
    loadRootPack,
    nondet p = POLICIES.oneOf()
    nondet m = MODES.oneOf()
    nondet s = Set(true, false).oneOf()
    nondet l = Set(true, false).oneOf()
    applyOverlay(p, m, s, l),
    nondet p = POLICIES.oneOf()
    nondet en = Set(true, false).oneOf()
    toggleUnlockedPolicy(p, en),
    nondet vs = VERDICTS.oneOf()
    nondet hi = Set(70, 80, 90, 95).oneOf()
    nondet lo = Set(150, 180, 200, 250).oneOf()
    nondet vc = VERDICTS.oneOf()
    evaluatePolicies(vs, hi, lo, vc),
    nondet hi = Set(80, 90, 95).oneOf()
    nondet lo = Set(150, 180, 200).oneOf()
    ratchetRelease(hi, lo),
  }

  // Invariant 1: Locked root policies are never weakened, unlocked, or removed
  val inv_locked_never_weakened: bool =
    loaded implies POLICIES.forall(p =>
      root_locked.get(p) implies (
        active_policies.contains(p) and
        eff_locked.get(p) and
        eff_mode.get(p) >= root_mode.get(p) and
        (root_stoppable.get(p) implies eff_stoppable.get(p))
      )
    )

  // Invariant 2: Any failing/erroring enforced stoppable policy halts fail-closed
  val inv_fail_closed_halt: bool =
    evaluated implies active_policies.forall(p =>
      (eff_mode.get(p) == MODE_ENFORCE and
       eff_stoppable.get(p) and
       (verdicts.get(p) == V_FAIL or verdicts.get(p) == V_ERROR))
      implies (global_decision == D_HALT and not(release_allowed))
    )

  // Invariant 3: Ratchet baselines are strictly monotonic across releases
  val inv_monotonic_baseline: bool =
    baseline_hi >= init_baseline_hi and baseline_lo <= init_baseline_lo

  // Invariant 4: Failing STRIDE control (policy 1) guarantees release is halted
  val inv_stride_closure: bool =
    (loaded and evaluated and (verdicts.get(1) == V_FAIL or verdicts.get(1) == V_ERROR))
    implies (global_decision == D_HALT and not(release_allowed))

  val inv_all: bool =
    inv_locked_never_weakened and
    inv_fail_closed_halt and
    inv_monotonic_baseline and
    inv_stride_closure

  run policyLifecycleTest = {
    init
      .then(loadRootPack)
      // Attempt to weaken locked STRIDE policy 1 to OFF / non-stoppable / unlocked
      .then(applyOverlay(1, MODE_OFF, false, false))
      // Disable unlocked experimental policy 3
      .then(toggleUnlockedPolicy(3, false))
      // STRIDE control fails -> must HALT even after weakening overlay
      .then(evaluatePolicies(V_FAIL, 90, 180, V_PASS))
      .expect(global_decision == D_HALT)
      .expect(not(release_allowed))
      .expect(inv_all)
      // Re-enable policy 3 and pass all checks with improved metrics
      .then(toggleUnlockedPolicy(3, true))
      .then(evaluatePolicies(V_PASS, 90, 180, V_WARN))
      .expect(global_decision == D_WARN)
      .expect(release_allowed)
      .expect(inv_all)
      // Ratchet release baselines forward
      .then(ratchetRelease(90, 180))
      .expect(baseline_hi == 90)
      .expect(baseline_lo == 180)
      // Regressing to old baseline (80, 200) now fails the ratchet and HALTs
      .then(evaluatePolicies(V_PASS, 80, 200, V_PASS))
      .expect(global_decision == D_HALT)
      .expect(not(release_allowed))
      .expect(inv_all)
  }
}
