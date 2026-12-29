# Concurrency model checks

Quint typechecks each model and runs its example transitions.
Apalache checks the listed invariants up to the stated number of steps.
These bounds apply to the model's states and transitions.

An invariant is a condition that must hold after each step.
Install Quint and Java, or build the project toolchain image with Docker.
Run the checks from the repository root.

```sh
python3 -B formal/quint/verify_quint.py
```

| Model | Maximum steps | Checked invariants |
| --- | ---: | --- |
| `scheduler_cap.qnt` | 8 | `inv_no_leaked_defers`, `inv_structured_cancel`, `inv_cap_and_mode` |
| `mvcc_board.qnt` | 8 | `inv_monotonic_linearizable`, `inv_snapshot_isolated`, `inv_single_flight` |
| `stage_checkpoint.qnt` | 8 | `inv_no_split_brain_commit`, `inv_owner_and_monotonic` |
