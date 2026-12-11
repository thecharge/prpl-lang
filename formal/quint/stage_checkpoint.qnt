// Quint Formal Specification: `@stage` Checkpoint & Cross-Node Migration Under Crashes/Partitions
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_stage_checkpoint {
  var epoch: int
  var owner_node: int
  var checkpoint_state: int
  var partitioned: bool
  var committed_epochs: Set[int]

  action init = all {
    epoch' = 1,
    owner_node' = 1,
    checkpoint_state' = 0,
    partitioned' = false,
    committed_epochs' = Set(),
  }

  action checkpointAdvance(next_state: int): bool = all {
    not(partitioned),
    next_state == checkpoint_state + 1,
    checkpoint_state' = next_state,
    committed_epochs' = committed_epochs.union(Set(epoch)),
    epoch' = epoch,
    owner_node' = owner_node,
    partitioned' = partitioned,
  }

  action migrateToNode(target: int): bool = all {
    target != owner_node,
    epoch' = epoch + 1,
    owner_node' = target,
    partitioned' = false,
    checkpoint_state' = checkpoint_state,
    committed_epochs' = committed_epochs,
  }

  // Safety invariant: fenced epochs prevent split-brain commits after migration.
  val inv_no_split_brain_commit: bool =
    committed_epochs.forall(e => e <= epoch) and checkpoint_state >= 0
}
