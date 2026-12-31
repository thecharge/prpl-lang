// Quint Formal Specification: Release Gate Receipt Lifecycle & Seal Integrity
// Task 11.10 (`formal/quint/release_receipt_lifecycle.qnt`)
module release_receipt_lifecycle {
  pure val GATES = Set(1, 2, 3)
  pure val DIGESTS = Set(10, 20, 30, 40)

  var gate_verified: Set[int]
  var gate_digest: int -> int
  var gate_tests_run: int -> int
  var gate_signed: int -> bool
  var sealed: bool
  var sealed_commit: int
  var tag_commit: int

  pure def all_distinct_digests(gates: Set[int], digests: int -> int): bool =
    gates.forall(g1 =>
      gates.forall(g2 => (g1 != g2) implies (digests.get(g1) != digests.get(g2)))
    )

  action init = all {
    gate_verified' = Set(),
    gate_digest' = Map(1 -> 0, 2 -> 0, 3 -> 0),
    gate_tests_run' = Map(1 -> 0, 2 -> 0, 3 -> 0),
    gate_signed' = Map(1 -> false, 2 -> false, 3 -> false),
    sealed' = false,
    sealed_commit' = 100,
    tag_commit' = 100,
  }

  // Record a verified, signed, non-zero-test gate receipt with a distinct digest
  action verifyGate(g: int, d: int, tests: int): bool = all {
    not(sealed),
    GATES.contains(g),
    DIGESTS.contains(d),
    tests > 0,
    gate_verified.exclude(Set(g)).forall(other => gate_digest.get(other) != d),
    gate_verified' = gate_verified.union(Set(g)),
    gate_digest' = gate_digest.set(g, d),
    gate_tests_run' = gate_tests_run.set(g, tests),
    gate_signed' = gate_signed.set(g, true),
    sealed' = false,
    sealed_commit' = sealed_commit,
    tag_commit' = tag_commit,
  }

  // Reject unsigned, zero-test, or duplicate-digest receipts (state unchanged)
  action rejectInvalidReceipt: bool = all {
    not(sealed),
    gate_verified' = gate_verified,
    gate_digest' = gate_digest,
    gate_tests_run' = gate_tests_run,
    gate_signed' = gate_signed,
    sealed' = sealed,
    sealed_commit' = sealed_commit,
    tag_commit' = tag_commit,
  }

  // Seal candidate only when every required gate is verified, signed, >0 tests, and distinct
  action sealRelease: bool = all {
    not(sealed),
    gate_verified == GATES,
    GATES.forall(g => gate_signed.get(g) and gate_tests_run.get(g) > 0),
    all_distinct_digests(GATES, gate_digest),
    sealed_commit == tag_commit,
    gate_verified' = gate_verified,
    gate_digest' = gate_digest,
    gate_tests_run' = gate_tests_run,
    gate_signed' = gate_signed,
    sealed' = true,
    sealed_commit' = sealed_commit,
    tag_commit' = tag_commit,
  }

  action step = any {
    nondet g = GATES.oneOf()
    nondet d = DIGESTS.oneOf()
    nondet t = Set(1, 5, 10).oneOf()
    verifyGate(g, d, t),
    rejectInvalidReceipt,
    sealRelease,
  }

  // Invariant 1: Every verified gate has a valid signature and > 0 executed tests
  val inv_verified_authentic: bool =
    gate_verified.forall(g =>
      gate_signed.get(g) and gate_tests_run.get(g) > 0 and DIGESTS.contains(gate_digest.get(g))
    )

  // Invariant 2: No two verified gates share an identical synthetic verifier digest
  val inv_distinct_digests: bool =
    all_distinct_digests(gate_verified, gate_digest)

  // Invariant 3: A sealed release implies all gates verified and immutable commit == tag
  val inv_seal_soundness: bool =
    sealed implies (
      gate_verified == GATES and
      sealed_commit == tag_commit and
      inv_verified_authentic and
      inv_distinct_digests
    )

  val inv_all: bool =
    inv_verified_authentic and inv_distinct_digests and inv_seal_soundness

  run sealLifecycleTest = {
    init
      .then(verifyGate(1, 10, 5))
      .then(verifyGate(2, 20, 1))
      .then(rejectInvalidReceipt)
      .then(verifyGate(3, 30, 10))
      .then(sealRelease)
      .expect(sealed)
      .expect(inv_all)
  }
}
