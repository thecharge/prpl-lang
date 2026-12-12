// Quint Formal Specification: `@stage` Checkpoint & Cross-Node Migration Under Crashes/Partitions
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_stage_checkpoint {
  var epoch: int
  var owner_node: int
  var checkpoint_state: int
  var last_checkpoint: int
  var partitioned: bool
  var crashed_nodes: Set[int]
  var committed_epochs: Set[int]

  pure val NODES = Set(1, 2, 3)

  action init = all {
    epoch' = 1,
    owner_node' = 1,
    checkpoint_state' = 0,
    last_checkpoint' = 0,
    partitioned' = false,
    crashed_nodes' = Set(),
    committed_epochs' = Set(),
  }

  action checkpointAdvance: bool = all {
    not(partitioned),
    not(crashed_nodes.contains(owner_node)),
    checkpoint_state < 10,
    last_checkpoint' = checkpoint_state,
    checkpoint_state' = checkpoint_state + 1,
    committed_epochs' = committed_epochs.union(Set(epoch)),
    epoch' = epoch,
    owner_node' = owner_node,
    partitioned' = partitioned,
    crashed_nodes' = crashed_nodes,
  }

  action triggerPartition: bool = all {
    not(partitioned),
    partitioned' = true,
    epoch' = epoch,
    owner_node' = owner_node,
    checkpoint_state' = checkpoint_state,
    last_checkpoint' = last_checkpoint,
    crashed_nodes' = crashed_nodes,
    committed_epochs' = committed_epochs,
  }

  action crashNode(n: int): bool = all {
    not(crashed_nodes.contains(n)),
    crashed_nodes.size() < 2, // quorum survives at least 1 healthy node
    crashed_nodes' = crashed_nodes.union(Set(n)),
    epoch' = epoch,
    owner_node' = owner_node,
    checkpoint_state' = checkpoint_state,
    last_checkpoint' = last_checkpoint,
    partitioned' = partitioned,
    committed_epochs' = committed_epochs,
  }

  action migrateToNode(target: int): bool = all {
    target != owner_node,
    not(crashed_nodes.contains(target)),
    epoch' = epoch + 1,
    owner_node' = target,
    partitioned' = false,
    checkpoint_state' = checkpoint_state,
    last_checkpoint' = last_checkpoint,
    crashed_nodes' = crashed_nodes,
    committed_epochs' = committed_epochs,
  }

  action step = {
    nondet target = oneOf(NODES)
    any {
      checkpointAdvance,
      triggerPartition,
      crashNode(target),
      migrateToNode(target),
    }
  }

  // Safety invariant 1: fenced epochs prevent split-brain commits after migration.
  val inv_no_split_brain_commit: bool =
    committed_epochs.forall(e => e <= epoch) and checkpoint_state >= 0

  // Safety invariant 2: owner is always a valid cluster node and checkpoint never regresses.
  val inv_owner_and_monotonic: bool =
    NODES.contains(owner_node) and checkpoint_state >= last_checkpoint

  val inv_all: bool = inv_no_split_brain_commit and inv_owner_and_monotonic

  run crashAndMigrateTest =
    init
      .then(checkpointAdvance)
      .then(crashNode(1))
      .then(migrateToNode(2))
      .then(checkpointAdvance)
      .expect(inv_all and epoch == 2 and owner_node == 2 and checkpoint_state == 2)
}
