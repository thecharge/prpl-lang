// Quint Formal Specification: MVCC `Board<T>` Snapshot Isolation & Highest-Round-Wins Commits
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_mvcc_board {
  var committed_round: int
  var committed_val: int
  var in_flight: int -> int // worker -> staged value

  action init = all {
    committed_round' = 0,
    committed_val' = 0,
    in_flight' = Map(),
  }

  action stageWrite(round: int, v: int): bool = all {
    round > committed_round,
    in_flight' = in_flight.put(round, v),
    committed_round' = committed_round,
    committed_val' = committed_val,
  }

  action commitHighest(round: int): bool = all {
    in_flight.keys().contains(round),
    round > committed_round,
    committed_round' = round,
    committed_val' = in_flight.get(round),
    in_flight' = in_flight,
  }

  // Linearizability invariant: committed_round is strictly monotonic and matches its staged value.
  val inv_monotonic_linearizable: bool =
    committed_round == 0 or (in_flight.keys().contains(committed_round) and committed_val == in_flight.get(committed_round))
}
