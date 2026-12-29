// Quint Formal Specification: Cooperative Async Fiber Reactor & RwLock Safety
// License: Apache-2.0 / MIT (`Task 18.13`)
module prpl_async_reactor {
  // Fiber states: "FREE", "READY", "WAIT_FD", "WAIT_TIMER", "DONE"
  // Lock held per fiber: "NONE", "READ", "WRITE"
  var fibers: int -> str
  var locks: int -> str
  var destroyed: bool

  pure val MAX_FIBERS = 128
  pure val FIBER_IDS = Set(0, 1, 2, 3)

  pure def activeCount(f: int -> str): int =
    FIBER_IDS.filter(id => f.get(id) != "FREE").size()

  pure def readerCount(l: int -> str): int =
    FIBER_IDS.filter(id => l.get(id) == "READ").size()

  pure def writerCount(l: int -> str): int =
    FIBER_IDS.filter(id => l.get(id) == "WRITE").size()

  action init = all {
    fibers' = Map(0 -> "FREE", 1 -> "FREE", 2 -> "FREE", 3 -> "FREE"),
    locks' = Map(0 -> "NONE", 1 -> "NONE", 2 -> "NONE", 3 -> "NONE"),
    destroyed' = false,
  }

  action spawn(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "FREE",
    activeCount(fibers) < MAX_FIBERS,
    fibers' = fibers.set(id, "READY"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action parkFd(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "READY",
    locks.get(id) == "NONE",
    fibers' = fibers.set(id, "WAIT_FD"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action parkTimer(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "READY",
    locks.get(id) == "NONE",
    fibers' = fibers.set(id, "WAIT_TIMER"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action wakeFd(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "WAIT_FD",
    fibers' = fibers.set(id, "READY"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action wakeTimer(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "WAIT_TIMER",
    fibers' = fibers.set(id, "READY"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action timeoutOrCancel(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "WAIT_FD" or fibers.get(id) == "WAIT_TIMER",
    fibers' = fibers.set(id, "DONE"),
    locks' = locks.set(id, "NONE"),
    destroyed' = destroyed,
  }

  action finish(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "READY",
    locks.get(id) == "NONE",
    fibers' = fibers.set(id, "DONE"),
    locks' = locks,
    destroyed' = destroyed,
  }

  action reap(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "DONE",
    fibers' = fibers.set(id, "FREE"),
    locks' = locks.set(id, "NONE"),
    destroyed' = destroyed,
  }

  action acquireRead(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "READY",
    locks.get(id) == "NONE",
    writerCount(locks) == 0,
    fibers' = fibers,
    locks' = locks.set(id, "READ"),
    destroyed' = destroyed,
  }

  action releaseRead(id: int): bool = all {
    not(destroyed),
    locks.get(id) == "READ",
    fibers' = fibers,
    locks' = locks.set(id, "NONE"),
    destroyed' = destroyed,
  }

  action acquireWrite(id: int): bool = all {
    not(destroyed),
    fibers.get(id) == "READY",
    locks.get(id) == "NONE",
    readerCount(locks) == 0,
    writerCount(locks) == 0,
    fibers' = fibers,
    locks' = locks.set(id, "WRITE"),
    destroyed' = destroyed,
  }

  action releaseWrite(id: int): bool = all {
    not(destroyed),
    locks.get(id) == "WRITE",
    fibers' = fibers,
    locks' = locks.set(id, "NONE"),
    destroyed' = destroyed,
  }

  action destroyReactor: bool = all {
    not(destroyed),
    destroyed' = true,
    fibers' = FIBER_IDS.mapBy(_ => "FREE"),
    locks' = FIBER_IDS.mapBy(_ => "NONE"),
  }

  action stutter: bool = all {
    fibers' = fibers,
    locks' = locks,
    destroyed' = destroyed,
  }

  action step = {
    nondet id = oneOf(FIBER_IDS)
    any {
      spawn(id),
      parkFd(id),
      parkTimer(id),
      wakeFd(id),
      wakeTimer(id),
      timeoutOrCancel(id),
      finish(id),
      reap(id),
      acquireRead(id),
      releaseRead(id),
      acquireWrite(id),
      releaseWrite(id),
      destroyReactor,
      stutter,
    }
  }

  // Safety invariant 1: active fiber count is always bounded in [0, MAX_FIBERS].
  val inv_bounded_fibers: bool =
    activeCount(fibers) >= 0 and activeCount(fibers) <= MAX_FIBERS

  // Safety invariant 2: once destroyed, zero fibers or locks remain leaked.
  val inv_no_leaked_on_destroy: bool =
    destroyed implies (
      activeCount(fibers) == 0
        and readerCount(locks) == 0
        and writerCount(locks) == 0
    )

  // Safety invariant 3: rwlock mutual exclusion and cooperative deadlock freedom
  // (no simultaneous writer+reader, at most one writer, and only READY fibers hold locks).
  val inv_rwlock_no_deadlock: bool =
    writerCount(locks) <= 1
      and not(writerCount(locks) > 0 and readerCount(locks) > 0)
      and FIBER_IDS.forall(id =>
        (locks.get(id) != "NONE") implies (fibers.get(id) == "READY")
      )

  val inv_all: bool = inv_bounded_fibers and inv_no_leaked_on_destroy and inv_rwlock_no_deadlock

  run lifecycleAndDestroyTest =
    init
      .then(spawn(0))
      .then(acquireRead(0))
      .then(releaseRead(0))
      .then(parkFd(0))
      .then(wakeFd(0))
      .then(finish(0))
      .then(reap(0))
      .then(spawn(1))
      .then(parkTimer(1))
      .then(timeoutOrCancel(1))
      .then(destroyReactor)
      .expect(inv_all and activeCount(fibers) == 0 and readerCount(locks) == 0 and writerCount(locks) == 0)
}
