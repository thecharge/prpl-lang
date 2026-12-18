# Language feature tests

Run these commands from the repository root.
The end-to-end tests use the compiler selected by delivery.
The [conformance index](../guides/conformance-cases.md) lists more language rules.

## Record spreads and field overrides

Unit

```sh
cargo test --locked -p prpl-syntax --lib -- --exact record_composition::tests::override_preserves_field_order_and_replaces_the_whole_definition
```

Integration

```sh
cargo test --locked -p prpl-syntax --test merged_ranges -- --exact shared_and_recursive_records_keep_one_rule_per_declaration
```

End-to-end

```sh
cargo test --locked -p prpl-cli --test integer_ranges -- --exact record_spreads_check_the_surviving_port_in_both_engines
```

## Integer bounds and generated checks

Unit

```sh
cargo test --locked -p prpl-syntax --lib -- --exact parser_type::tests::signed_range_endpoints_reject_overflow
```

Integration

```sh
cargo test --locked -p prpl-pir --test port_guards -- --exact ssa_keeps_scalar_and_spread_port_checks_before_use
```

End-to-end

```sh
cargo test --locked -p prpl-cli --test integer_ranges -- --exact port_alias_chain_checks_computed_values_in_both_engines
```

## Canonical source and parsed bindings

Unit

```sh
cargo test --locked -p prpl-syntax --lib -- --exact tests::formatter_canonicalizes_loose_spacing_and_preserves_comments
```

Integration

```sh
cargo test --locked -p prpl-syntax --test format_records -- --exact formatting_preserves_omit_keys_and_destructured_names
```

End-to-end

```sh
cargo test --locked -p prpl-cli --test vertical_slice_e2e -- --exact e2e_check_json_fix_and_fmt
```

## Constant folding and arithmetic faults

Unit

```sh
cargo test --locked -p prpl-opt --lib -- --exact tests::folding_keeps_faulting_operations_for_the_runtime
```

Integration

```sh
cargo test --locked -p prpl-opt --test opt_passes -- --exact optimizer_preserves_overflow_and_div_by_zero_faults
```

End-to-end

```sh
cargo test --locked -p prpl-cli --test integer_ranges -- --exact optimization_keeps_scalar_return_values_and_overflow_faults
```
