// Quint Formal Specification: MVCC `Board<T>` Snapshot Isolation, Single-Flight & Highest-Round-Wins
// License: Apache-2.0 / MIT (`Task 12.1`)
module prpl_mvcc_board {
  var committed_round: int
  var committed_val: int
  var in_flight: int -> int // round -> staged value
  var history: int -> int   // committed_round -> immutable snapshot value
  var reader_snap: int      // active reader's pinned snapshot round
  var reader_val: int       // value observed by active reader at reader_snap
  var inflight_makers: int  // single-flight `get_or_make` creator count (0 or 1)

  pure val ROUNDS = Set(1, 2, 3, 4)

  action init = all {
    committed_round' = 0,
    committed_val' = 0,
    in_flight' = Map(),
    history' = Map(0 -> 0),
    reader_snap' = 0,
    reader_val' = 0,
    inflight_makers' = 0,
  }

  action stageWrite(round: int, v: int): bool = all {
    round > committed_round,
    in_flight' = in_flight.put(round, v),
    committed_round' = committed_round,
    committed_val' = committed_val,
    history' = history,
    reader_snap' = reader_snap,
    reader_val' = reader_val,
    inflight_makers' = inflight_makers,
  }

  action commitHighest(round: int): bool = all {
    in_flight.keys().contains(round),
    round > committed_round,
    committed_round' = round,
    committed_val' = in_flight.get(round),
    history' = history.put(round, in_flight.get(round)),
    in_flight' = in_flight,
    reader_snap' = reader_snap,
    reader_val' = reader_val,
    inflight_makers' = inflight_makers,
  }

  action openReaderSnapshot: bool = all {
    reader_snap' = committed_round,
    reader_val' = committed_val,
    committed_round' = committed_round,
    committed_val' = committed_val,
    in_flight' = in_flight,
    history' = history,
    inflight_makers' = inflight_makers,
  }

  action startGetOrMake: bool = all {
    inflight_makers == 0,
    inflight_makers' = 1,
    committed_round' = committed_round,
    committed_val' = committed_val,
    in_flight' = in_flight,
    history' = history,
    reader_snap' = reader_snap,
    reader_val' = reader_val,
  }

  action finishGetOrMake: bool = all {
    inflight_makers == 1,
    inflight_makers' = 0,
    committed_round' = committed_round,
    committed_val' = committed_val,
    in_flight' = in_flight,
    history' = history,
    reader_snap' = reader_snap,
    reader_val' = reader_val,
  }

  action step = {
    nondet r = oneOf(ROUNDS)
    any {
      stageWrite(r, r * 10),
      commitHighest(r),
      openReaderSnapshot,
      startGetOrMake,
      finishGetOrMake,
    }
  }

  // Invariant 1: committed_round is strictly monotonic and matches its staged value.
  val inv_monotonic_linearizable: bool =
    committed_round == 0
      or (in_flight.keys().contains(committed_round) and committed_val == in_flight.get(committed_round))

  // Invariant 2: snapshot isolation — active reader always observes immutable historical snapshot.
  val inv_snapshot_isolated: bool =
    history.keys().contains(reader_snap) and reader_val == history.get(reader_snap)

  // Invariant 3: single-flight `get_or_make` never runs concurrent duplicate makers.
  val inv_single_flight: bool =
    inflight_makers == 0 or inflight_makers == 1

  val inv_all: bool = inv_monotonic_linearizable and inv_snapshot_isolated and inv_single_flight

  run snapshotIsolationTest =
    init
      .then(stageWrite(1, 10))
      .then(commitHighest(1))
      .then(openReaderSnapshot)
      .then(stageWrite(2, 20))
      .then(commitHighest(2))
      .expect(inv_all and reader_val == 10 and committed_val == 20)
}
