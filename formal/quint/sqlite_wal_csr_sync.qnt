// Quint Formal Specification: SQLite WAL/Session Hook -> PackedCsrGraph Incremental Sync
// Task 4.5 (`formal/quint/sqlite_wal_csr_sync.qnt`)
module sqlite_wal_csr_sync {
  pure val EDGES = Set(1, 2, 3, 4)
  pure val MAX_REV = 16

  var sqlite_edges: Set[int]
  var tx_active: bool
  var pending_adds: Set[int]
  var pending_dels: Set[int]
  var sqlite_rev: int

  var csr_base: Set[int]
  var csr_delta_add: Set[int]
  var csr_delta_del: Set[int]
  var csr_rev: int

  pure def effective_csr(base: Set[int], adds: Set[int], dels: Set[int]): Set[int] =
    base.union(adds).exclude(dels)

  action init = all {
    sqlite_edges' = Set(),
    tx_active' = false,
    pending_adds' = Set(),
    pending_dels' = Set(),
    sqlite_rev' = 0,
    csr_base' = Set(),
    csr_delta_add' = Set(),
    csr_delta_del' = Set(),
    csr_rev' = 0,
  }

  action beginTx: bool = all {
    not(tx_active),
    sqlite_rev < MAX_REV,
    tx_active' = true,
    sqlite_edges' = sqlite_edges,
    pending_adds' = Set(),
    pending_dels' = Set(),
    sqlite_rev' = sqlite_rev,
    csr_base' = csr_base,
    csr_delta_add' = csr_delta_add,
    csr_delta_del' = csr_delta_del,
    csr_rev' = csr_rev,
  }

  action stageAdd(e: int): bool = all {
    tx_active,
    EDGES.contains(e),
    tx_active' = true,
    sqlite_edges' = sqlite_edges,
    pending_adds' = pending_adds.union(Set(e)),
    pending_dels' = pending_dels.exclude(Set(e)),
    sqlite_rev' = sqlite_rev,
    csr_base' = csr_base,
    csr_delta_add' = csr_delta_add,
    csr_delta_del' = csr_delta_del,
    csr_rev' = csr_rev,
  }

  action stageDelete(e: int): bool = all {
    tx_active,
    EDGES.contains(e),
    tx_active' = true,
    sqlite_edges' = sqlite_edges,
    pending_adds' = pending_adds.exclude(Set(e)),
    pending_dels' = pending_dels.union(Set(e)),
    sqlite_rev' = sqlite_rev,
    csr_base' = csr_base,
    csr_delta_add' = csr_delta_add,
    csr_delta_del' = csr_delta_del,
    csr_rev' = csr_rev,
  }

  // Atomic WAL commit + commit_hook incrementally applies delta to CSR
  action commitTxAndSync: bool = all {
    tx_active,
    csr_rev == sqlite_rev,
    sqlite_rev < MAX_REV,
    val next_edges = sqlite_edges.union(pending_adds).exclude(pending_dels)
    all {
      tx_active' = false,
      sqlite_edges' = next_edges,
      pending_adds' = Set(),
      pending_dels' = Set(),
      sqlite_rev' = sqlite_rev + 1,
      csr_base' = csr_base,
      csr_delta_add' = csr_delta_add.union(pending_adds).exclude(pending_dels),
      csr_delta_del' = csr_delta_del.union(pending_dels).exclude(pending_adds),
      csr_rev' = sqlite_rev + 1,
    }
  }

  // Rollback discards pending hook buffer without mutating SQLite or CSR
  action rollbackTx: bool = all {
    tx_active,
    tx_active' = false,
    sqlite_edges' = sqlite_edges,
    pending_adds' = Set(),
    pending_dels' = Set(),
    sqlite_rev' = sqlite_rev,
    csr_base' = csr_base,
    csr_delta_add' = csr_delta_add,
    csr_delta_del' = csr_delta_del,
    csr_rev' = csr_rev,
  }

  // Compaction / full CSR rebuild resets delta overlays to empty
  action compactCsr: bool = all {
    not(tx_active),
    csr_rev == sqlite_rev,
    tx_active' = false,
    sqlite_edges' = sqlite_edges,
    pending_adds' = Set(),
    pending_dels' = Set(),
    sqlite_rev' = sqlite_rev,
    csr_base' = sqlite_edges,
    csr_delta_add' = Set(),
    csr_delta_del' = Set(),
    csr_rev' = sqlite_rev,
  }

  action step = any {
    beginTx,
    nondet e = EDGES.oneOf()
    stageAdd(e),
    nondet e = EDGES.oneOf()
    stageDelete(e),
    commitTxAndSync,
    rollbackTx,
    compactCsr,
  }

  // Invariant 1: Whenever CSR revision matches SQLite revision, effective sets are bit-exact
  val inv_csr_sqlite_equiv: bool =
    (csr_rev == sqlite_rev) implies
      (effective_csr(csr_base, csr_delta_add, csr_delta_del) == sqlite_edges)

  // Invariant 2: Pending uncommitted sets are always disjoint and empty when idle
  val inv_pending_hygiene: bool =
    pending_adds.intersect(pending_dels) == Set() and
    (not(tx_active) implies (pending_adds == Set() and pending_dels == Set()))

  // Invariant 3: Revision monotonicity and lockstep bound
  val inv_rev_bounds: bool =
    0 <= csr_rev and csr_rev <= sqlite_rev and sqlite_rev <= MAX_REV

  val inv_all: bool =
    inv_csr_sqlite_equiv and inv_pending_hygiene and inv_rev_bounds

  run commitRollbackTest = {
    init
      .then(beginTx)
      .then(stageAdd(1))
      .then(stageAdd(2))
      .then(commitTxAndSync)
      .then(beginTx)
      .then(stageDelete(1))
      .then(stageAdd(3))
      .then(rollbackTx)
      .then(beginTx)
      .then(stageDelete(2))
      .then(stageAdd(4))
      .then(commitTxAndSync)
      .then(compactCsr)
      .expect(sqlite_edges == Set(1, 4))
      .expect(effective_csr(csr_base, csr_delta_add, csr_delta_del) == Set(1, 4))
      .expect(inv_all)
  }
}
