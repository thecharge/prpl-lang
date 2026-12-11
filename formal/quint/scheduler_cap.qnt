// Quint Formal Specification: Work-Stealing / Pinned Scheduler & Structured `cap` Cancellation
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_scheduler_cap {
  type TaskState = "QUEUED" | "RUNNING" | "CANCELLED" | "DONE"

  var tasks: int -> TaskState
  var defer_mask: int -> int
  var cancelled: bool

  val CAP_LIMIT = 4

  action init = all {
    tasks' = Map(0 -> "QUEUED", 1 -> "QUEUED", 2 -> "QUEUED", 3 -> "QUEUED"),
    defer_mask' = Map(0 -> 3, 1 -> 3, 2 -> 3, 3 -> 3),
    cancelled' = false,
  }

  action startTask(id: int): bool = all {
    not(cancelled),
    tasks.get(id) == "QUEUED",
    tasks' = tasks.set(id, "RUNNING"),
    defer_mask' = defer_mask,
    cancelled' = cancelled,
  }

  action finishTask(id: int): bool = all {
    tasks.get(id) == "RUNNING",
    tasks' = tasks.set(id, "DONE"),
    defer_mask' = defer_mask.set(id, 0),
    cancelled' = cancelled,
  }

  action cancelAll: bool = all {
    not(cancelled),
    cancelled' = true,
    tasks' = tasks.keys().mapBy(id => if (tasks.get(id) == "DONE") "DONE" else "CANCELLED"),
    defer_mask' = defer_mask.keys().mapBy(_ => 0),
  }

  // Safety invariant: every DONE or CANCELLED task has unwound all deferred cleanups (`defer_mask == 0`).
  val inv_no_leaked_defers: bool =
    tasks.keys().forall(id =>
      (tasks.get(id) == "DONE" or tasks.get(id) == "CANCELLED") implies defer_mask.get(id) == 0
    )

  // Safety invariant: once cancelled, no task remains RUNNING.
  val inv_structured_cancel: bool =
    cancelled implies tasks.keys().forall(id => tasks.get(id) != "RUNNING")
}
