// Quint Formal Specification: Work-Stealing / Pinned Scheduler & Structured `cap` Cancellation
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_scheduler_cap {
  // Task states: "QUEUED", "RUNNING", "CANCELLED", "DONE"
  var tasks: int -> str
  var defer_mask: int -> int
  var cancelled: bool
  var mode: str

  pure val CAP_LIMIT = 4
  pure val TASK_IDS = Set(0, 1, 2, 3)

  action init = all {
    tasks' = Map(0 -> "QUEUED", 1 -> "QUEUED", 2 -> "QUEUED", 3 -> "QUEUED"),
    defer_mask' = Map(0 -> 3, 1 -> 3, 2 -> 3, 3 -> 3),
    cancelled' = false,
    any {
      mode' = "work_stealing",
      mode' = "pinned",
    },
  }

  action startTask(id: int): bool = all {
    not(cancelled),
    tasks.get(id) == "QUEUED",
    TASK_IDS.filter(k => tasks.get(k) == "RUNNING").size() < CAP_LIMIT,
    tasks' = tasks.set(id, "RUNNING"),
    defer_mask' = defer_mask,
    cancelled' = cancelled,
    mode' = mode,
  }

  action finishTask(id: int): bool = all {
    tasks.get(id) == "RUNNING",
    tasks' = tasks.set(id, "DONE"),
    defer_mask' = defer_mask.set(id, 0),
    cancelled' = cancelled,
    mode' = mode,
  }

  action cancelAll: bool = all {
    not(cancelled),
    cancelled' = true,
    tasks' = TASK_IDS.mapBy(id => if (tasks.get(id) == "DONE") "DONE" else "CANCELLED"),
    defer_mask' = TASK_IDS.mapBy(_ => 0),
    mode' = mode,
  }

  action stutter: bool = all {
    tasks' = tasks,
    defer_mask' = defer_mask,
    cancelled' = cancelled,
    mode' = mode,
  }

  action step = {
    nondet id = oneOf(TASK_IDS)
    any {
      startTask(id),
      finishTask(id),
      cancelAll,
      stutter,
    }
  }

  // Safety invariant 1: every DONE or CANCELLED task has unwound all deferred cleanups (`defer_mask == 0`).
  val inv_no_leaked_defers: bool =
    TASK_IDS.forall(id =>
      (tasks.get(id) == "DONE" or tasks.get(id) == "CANCELLED") implies defer_mask.get(id) == 0
    )

  // Safety invariant 2: once cancelled, no task remains RUNNING.
  val inv_structured_cancel: bool =
    cancelled implies TASK_IDS.forall(id => tasks.get(id) != "RUNNING")

  // Safety invariant 3: active RUNNING tasks never exceed CAP_LIMIT and scheduler mode is valid.
  val inv_cap_and_mode: bool =
    TASK_IDS.filter(k => tasks.get(k) == "RUNNING").size() <= CAP_LIMIT
      and (mode == "work_stealing" or mode == "pinned")

  val inv_all: bool = inv_no_leaked_defers and inv_structured_cancel and inv_cap_and_mode

  run cancelUnwindsDefersTest =
    init
      .then(startTask(0))
      .then(startTask(1))
      .then(finishTask(0))
      .then(cancelAll)
      .expect(inv_all and tasks.get(0) == "DONE" and tasks.get(1) == "CANCELLED" and defer_mask.get(1) == 0)
}
