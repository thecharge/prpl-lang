# Language conformance examples

Open a case to read its PRPL source and expected behavior.
Each row shows the command, specification rules, and observed exit code.
The comparison column describes how the runner checked native and VM results.

Run the suite from the repository root.

```sh
python3 -B scripts/run_conformance.py --differential
```

## `prpl ast`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/tool_ast.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tool_ast.prpl) | S-TOOL-3, R-TOOL-2, S-EXE-3 | 0 | Single command |

## `prpl check`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/err_hidden_default.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_hidden_default.prpl) | S-ERR-6 | 0 | Single command |
| [cases/mem_grows_in_loop.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_grows_in_loop.prpl) | S-MEM-23 | 0 | Single command |
| [cases/tool_check_json.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tool_check_json.prpl) | S-TOOL-1, S-TOOL-2, R-TOOL-3 | 3 | Single command |

## `prpl doc`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [pkgs/doc_drift/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_drift/book_test.prpl) | S-KB-7 | 1 | Single command |
| [pkgs/doc_dup/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_dup/book_test.prpl) | S-KB-1, S-KB-5 | 3 | Single command |
| [pkgs/doc_fail/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_fail/book_test.prpl) | S-KB-3 | 1 | Single command |
| [pkgs/doc_long/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_long/book_test.prpl) | S-KB-2 | 3 | Single command |
| [pkgs/doc_nosection/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_nosection/book_test.prpl) | S-KB-5 | 3 | Single command |
| [pkgs/doc_notitle/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_notitle/book_test.prpl) | S-KB-2 | 3 | Single command |
| [pkgs/doc_ok/book_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/doc_ok/book_test.prpl) | S-KB-1, S-KB-2, S-KB-3, S-KB-4, S-KB-6, S-KB-7, S-KB-8, S-TST-4 | 0 | Single command |

## `prpl fmt`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/tool_fmt_bad.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tool_fmt_bad.prpl) | S-SYN-2, S-SYN-3, S-SYN-6 | 1 | Single command |
| [cases/tool_fmt_ok.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tool_fmt_ok.prpl) | S-SYN-1, S-SYN-2 | 0 | Single command |

## `prpl mutate`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/tst_mutate.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mutate.prpl) | S-TST-6 | 0 | Single command |
| [cases/tst_mutate_exclude.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mutate_exclude.prpl) | S-TST-13 | 0 | Single command |
| [cases/tst_mutate_killed.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mutate_killed.prpl) | S-TST-6 | 0 | Single command |
| [cases/tst_mutate_loop.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mutate_loop.prpl) | S-TST-6 | 0 | Single command |
| [cases/tst_mutate_no_reason.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mutate_no_reason.prpl) | S-TST-13 | 1 | Single command |
| [pkgs/e2e_mutate/app_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/e2e_mutate/app_test.prpl) | S-TST-6, S-TST-14 | 0 | Single command |
| [pkgs/mutate_toml/lib_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/mutate_toml/lib_test.prpl) | S-TST-13 | 0 | Single command |

## `prpl profile`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/mem_profile.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_profile.prpl) | S-MEM-1, S-MEM-2, S-MEM-3, S-MEM-4, S-MEM-7, S-MEM-9, S-MEM-10 | 0 | Single command |
| [pkgs/settings_profile/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/settings_profile/main.prpl) | S-SET-1, S-SET-2, S-SET-3, S-SET-4, S-SET-6, S-SET-8, S-MEM-11 | 0 | Single command |

## `prpl prove`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/ver_prove.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ver_prove.prpl) | S-VER-1, S-VER-2, S-VER-3, S-VER-5, R-VER-1 | 1 | Single command |
| [cases/ver_prove_int256.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ver_prove_int256.prpl) | S-VER-3, S-VER-4, S-VER-6 | 0 | Single command |

## `prpl run`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/board_typed.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/board_typed.prpl) | S-MEM-14 | 3 | identical |
| [cases/board_untyped.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/board_untyped.prpl) | S-MEM-14 | 3 | identical |
| [cases/cmp_complexity.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/cmp_complexity.prpl) | S-CMP-2, S-CMP-3 | 3 | identical |
| [cases/cmp_hatch_budget.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/cmp_hatch_budget.prpl) | S-CMP-5, S-DEC-3 | 3 | identical |
| [cases/cmp_hatch_budget_let.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/cmp_hatch_budget_let.prpl) | S-CMP-5 | 3 | identical |
| [cases/cmp_mutation_gate.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/cmp_mutation_gate.prpl) | S-CMP-1, S-CMP-4, S-VAL-6 | 3 | identical |
| [cases/con_cap_cancel.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_cap_cancel.prpl) | S-CON-6 | 2 | runtime fault formatting |
| [cases/con_cap_mut_param.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_cap_mut_param.prpl) | S-CON-4 | 3 | identical |
| [cases/con_cap_order.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_cap_order.prpl) | S-CON-1, S-CON-2, S-CON-3, S-CON-5, S-CON-7, S-PER-3 | 0 | identical |
| [cases/con_cap_outer_write.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_cap_outer_write.prpl) | S-CON-4 | 3 | identical |
| [cases/con_sum_determinism.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_sum_determinism.prpl) | S-CON-9, S-PER-3 | 0 | identical |
| [cases/con_yield_outside.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/con_yield_outside.prpl) | S-CON-8 | 3 | identical |
| [cases/ctl_assert.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_assert.prpl) | S-CTL-13, S-ERR-8 | 2 | runtime fault formatting |
| [cases/ctl_defer.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_defer.prpl) | S-CTL-11, S-CTL-12 | 2 | runtime fault formatting |
| [cases/ctl_exit.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_exit.prpl) | S-CTL-10 | 1 | identical |
| [cases/ctl_for_forms.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_for_forms.prpl) | S-CTL-7, S-CTL-8, S-CTL-9 | 0 | identical |
| [cases/ctl_is.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_is.prpl) | S-CTL-1, S-CTL-2, S-CTL-3, S-CTL-4, S-CTL-5, S-CTL-6 | 0 | identical |
| [cases/ctl_is_missing_choice.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_is_missing_choice.prpl) | S-CTL-6 | 3 | identical |
| [cases/ctl_skip_outside.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/ctl_skip_outside.prpl) | S-CTL-9 | 3 | identical |
| [cases/dec_isolate.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/dec_isolate.prpl) | S-ERR-10, S-DEC-2 | 0 | identical |
| [cases/dec_retry_needs_idempotent.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/dec_retry_needs_idempotent.prpl) | S-DEC-7 | 3 | identical |
| [cases/dec_user_retry.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/dec_user_retry.prpl) | S-DEC-1, S-DEC-4, S-DEC-5, S-DEC-6, S-DEC-2 | 0 | identical |
| [cases/err_or_forms.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_or_forms.prpl) | S-ERR-1, S-ERR-2, S-ERR-3, R-ERR-2 | 0 | identical |
| [cases/err_or_same_line.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_or_same_line.prpl) | S-ERR-4 | 3 | identical |
| [cases/err_static_partial.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_static_partial.prpl) | S-ERR-5, S-CTL-4, S-CNF-5, S-CHK-1, S-CHK-4 | 3 | identical |
| [cases/err_static_std.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_static_std.prpl) | S-ERR-5, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/err_static_unchecked.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_static_unchecked.prpl) | S-ERR-5, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/err_unchecked.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/err_unchecked.prpl) | S-ERR-5 | 3 | identical |
| [cases/fn_basics.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/fn_basics.prpl) | S-FN-1, S-FN-2, S-FN-6 | 0 | identical |
| [cases/fn_generic.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/fn_generic.prpl) | S-FN-4, S-FN-5, S-CHK-6 | 0 | identical |
| [cases/fn_lambda_capture.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/fn_lambda_capture.prpl) | S-FN-3 | 3 | identical |
| [cases/l3_extern.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_extern.prpl) | S-L3-4 | 0 | identical |
| [cases/l3_extern_no_hatch.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_extern_no_hatch.prpl) | S-L3-4 | 3 | identical |
| [cases/l3_gpu.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_gpu.prpl) | S-L3-5, S-L3-6 | 0 | identical |
| [cases/l3_gpu_alloc.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_gpu_alloc.prpl) | S-L3-5 | 3 | identical |
| [cases/l3_int256.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_int256.prpl) | S-L3-1, S-L3-2, S-TYP-7 | 0 | identical |
| [cases/l3_layout.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_layout.prpl) | S-L3-3, S-TYP-7 | 2 | runtime fault formatting |
| [cases/l3_stage.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/l3_stage.prpl) | S-L3-7 | 0 | identical |
| [cases/lex_keyword_as_name.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/lex_keyword_as_name.prpl) | S-LEX-3, S-DIA-2 | 3 | identical |
| [cases/lex_numbers_text.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/lex_numbers_text.prpl) | S-LEX-6, S-LEX-7, S-SYN-10 | 0 | identical |
| [cases/lvl_gate.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/lvl_gate.prpl) | S-LVL-1, S-LVL-2, S-LVL-3, S-LVL-4 | 0 | identical |
| [cases/mem_board.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_board.prpl) | S-MEM-14, S-MEM-15 | 0 | identical |
| [cases/mem_board_cap.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_board_cap.prpl) | S-MEM-16 | 0 | identical |
| [cases/mem_limit.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_limit.prpl) | S-MEM-18, S-MEM-21 | 0 | identical |
| [cases/mem_limit_nested.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_limit_nested.prpl) | S-MEM-18 | 0 | identical |
| [cases/mem_limit_static.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_limit_static.prpl) | S-MEM-18, S-CHK-7, S-CNF-5 | 3 | identical |
| [cases/mem_result_moves.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_result_moves.prpl) | S-MEM-5, S-MEM-6, S-MEM-18 | 0 | identical |
| [cases/mem_yield_moves.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/mem_yield_moves.prpl) | S-MEM-19, S-MEM-6 | 0 | identical |
| [cases/pkg_script_caps.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/pkg_script_caps.prpl) | S-PKG-29 | 0 | identical |
| [cases/queue_ring.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/queue_ring.prpl) | S-MEM-22, S-MEM-18 | 0 | identical |
| [cases/queue_ring_size.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/queue_ring_size.prpl) | S-MEM-22 | 2 | runtime fault formatting |
| [cases/queue_ring_text.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/queue_ring_text.prpl) | S-MEM-22 | 3 | identical |
| [cases/sec_taint.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/sec_taint.prpl) | S-SEC-1, S-SEC-2, S-SEC-3, S-TYP-27 | 3 | identical |
| [cases/sec_taint_safe.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/sec_taint_safe.prpl) | S-SEC-4 | 0 | identical |
| [cases/str_generators.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/str_generators.prpl) | S-STR-1, S-STR-2, S-STR-4, S-STR-5 | 0 | identical |
| [cases/syn_chain.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/syn_chain.prpl) | S-SYN-9 | 3 | identical |
| [cases/syn_continuation.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/syn_continuation.prpl) | S-SYN-5, S-STR-3 | 0 | identical |
| [cases/syn_missing_return.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/syn_missing_return.prpl) | S-SYN-7 | 3 | identical |
| [cases/syn_semicolon.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/syn_semicolon.prpl) | S-SYN-4 | 3 | identical |
| [cases/tst_factory_static.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_factory_static.prpl) | S-TST-8, S-CNF-5, S-CHK-8 | 3 | identical |
| [cases/tst_tier_static.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_tier_static.prpl) | S-TST-11, S-CNF-5 | 3 | identical |
| [cases/typ_arrays.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_arrays.prpl) | S-TYP-32, S-TYP-33, S-TYP-34 | 0 | identical |
| [cases/typ_as_passes_error.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_as_passes_error.prpl) | S-TYP-23, S-TYP-25, S-CHK-2 | 0 | identical |
| [cases/typ_broadcast.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_broadcast.prpl) | S-TYP-33, S-TYP-34, S-TYP-35 | 0 | identical |
| [cases/typ_check.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_check.prpl) | S-TYP-20, S-TYP-14, S-TYP-15, S-TYP-16 | 0 | identical |
| [cases/typ_enum_qualified.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_enum_qualified.prpl) | S-TYP-10 | 3 | identical |
| [cases/typ_inference_ok.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_inference_ok.prpl) | S-TYP-12, S-FN-5, S-STR-3, S-CTL-4, S-CHK-1, S-CHK-2 | 0 | identical |
| [cases/typ_int_div.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_int_div.prpl) | S-TYP-4, S-TYP-5 | 0 | identical |
| [cases/typ_limits_as.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_limits_as.prpl) | S-TYP-17, S-TYP-18, S-TYP-19, S-TYP-22, S-TYP-24, S-TYP-8 | 0 | identical |
| [cases/typ_mix.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_mix.prpl) | S-TYP-3, S-TYP-1, S-TYP-2 | 0 | identical |
| [cases/typ_optional.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_optional.prpl) | S-TYP-11, S-TYP-12, S-TYP-13 | 0 | identical |
| [cases/typ_overflow.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_overflow.prpl) | S-ERR-7, S-ERR-9, S-TYP-2 | 2 | runtime fault formatting |
| [cases/typ_shapes_axis.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_shapes_axis.prpl) | S-TYP-35, S-TYP-34 | 3 | identical |
| [cases/typ_shapes_let.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_shapes_let.prpl) | S-TYP-35 | 3 | identical |
| [cases/typ_shapes_matmul.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_shapes_matmul.prpl) | S-TYP-35 | 3 | identical |
| [cases/typ_shapes_runtime.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_shapes_runtime.prpl) | S-TYP-35 | 2 | runtime fault formatting |
| [cases/typ_shapes_static.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_shapes_static.prpl) | S-TYP-35 | 3 | identical |
| [cases/typ_static_arg.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_arg.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_arity.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_arity.prpl) | S-FN-1, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_condition.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_condition.prpl) | S-CTL-1, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_div.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_div.prpl) | S-TYP-4, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_field.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_field.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_filter.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_filter.prpl) | S-STR-3, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_generic.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_generic.prpl) | S-TYP-13, S-CNF-5, S-CHK-1, S-CHK-3, S-CHK-5 | 3 | identical |
| [cases/typ_static_instance.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_instance.prpl) | S-FN-5, S-CNF-5, S-CHK-1, S-CHK-3, S-CHK-1, S-CHK-5 | 3 | identical |
| [cases/typ_static_let.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_let.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_list.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_list.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_mix.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_mix.prpl) | S-TYP-3, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_narrowing_ok.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_narrowing_ok.prpl) | S-TYP-12, S-CTL-4, S-CHK-1, S-CHK-3, S-CHK-4 | 0 | identical |
| [cases/typ_static_null.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_null.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_optional.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_optional.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_or_default.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_or_default.prpl) | S-ERR-3, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_payload.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_payload.prpl) | S-TYP-12, S-CTL-6, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_record.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_record.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_return.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_return.prpl) | S-TYP-12, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_std_name.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_std_name.prpl) | S-PKG-3, S-CNF-5, S-CHK-1, S-CHK-3, S-CHK-7 | 3 | identical |
| [cases/typ_static_units.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_units.prpl) | S-TYP-29, S-CNF-5, S-CHK-1, S-CHK-3 | 3 | identical |
| [cases/typ_static_value_param.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_static_value_param.prpl) | S-TYP-14, S-CNF-5, S-CHK-1, S-CHK-3, S-CHK-5 | 3 | identical |
| [cases/typ_structural.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_structural.prpl) | S-TYP-6, S-TYP-9, S-TYP-21 | 2 | identical |
| [cases/typ_units.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/typ_units.prpl) | S-TYP-28, S-TYP-29, S-TYP-30 | 0 | identical |
| [cases/val_destructuring.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/val_destructuring.prpl) | S-VAL-7, S-VAL-8 | 0 | identical |
| [cases/val_fixed_args.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/val_fixed_args.prpl) | S-VAL-4, R-FN-2 | 3 | identical |
| [cases/val_let_immutable.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/val_let_immutable.prpl) | S-VAL-1, S-VAL-3, S-DIA-1 | 3 | identical |
| [cases/val_let_mut.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/val_let_mut.prpl) | S-VAL-2, S-VAL-5 | 0 | identical |
| [cases/val_spread.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/val_spread.prpl) | S-VAL-9, S-VAL-10, S-VAL-11 | 0 | identical |
| [pkgs/collide/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/collide/main.prpl) | S-PKG-7, S-PKG-8, S-PKG-9 | 3 | identical |
| [pkgs/cycle/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/cycle/main.prpl) | S-PKG-10 | 3 | identical |
| [pkgs/entryonly/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/entryonly/main.prpl) | S-PKG-4 | 3 | identical |
| [pkgs/locked/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/locked/main.prpl) | S-PKG-16, S-PKG-17 | 3 | identical |
| [pkgs/noalias/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/noalias/main.prpl) | S-PKG-5 | 3 | identical |
| [pkgs/nocap/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/nocap/main.prpl) | S-PKG-26, S-PKG-27 | 3 | identical |
| [pkgs/private/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/private/main.prpl) | S-PKG-3 | 3 | identical |
| [pkgs/private_type/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/private_type/main.prpl) | S-PKG-3, S-CHK-7, S-CNF-5 | 3 | identical |
| [pkgs/renamed/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/renamed/main.prpl) | S-PKG-9, S-PKG-18 | 0 | identical |
| [pkgs/settings_bad/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/settings_bad/main.prpl) | S-SET-1 | 3 | identical |
| [pkgs/settings_pinned/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/settings_pinned/main.prpl) | S-SET-1, S-SET-5 | 0 | scheduler trace |
| [pkgs/settings_stealing/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/settings_stealing/main.prpl) | S-SET-1, S-SET-5 | 0 | scheduler trace |
| [pkgs/settings_stream/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/settings_stream/main.prpl) | S-SET-7 | 0 | OTLP |
| [pkgs/shop/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/shop/main.prpl) | S-PKG-1, S-PKG-2, S-PKG-3, S-PKG-5, S-PKG-6, S-PKG-11 | 0 | identical |
| [pkgs/versions/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/versions/main.prpl) | S-PKG-12, S-PKG-13, S-PKG-14, S-PKG-15, S-PKG-21 | 0 | identical |
| [pkgs/withcap/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/withcap/main.prpl) | S-PKG-26, S-PKG-28 | 0 | identical |
| [pkgs/ws/apps/shop/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/ws/apps/shop/main.prpl) | S-PKG-22, S-PKG-23, S-PKG-24, S-PKG-25, S-MEM-12 | 0 | identical |
| [pkgs/zero_storage/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/zero_storage/main.prpl) | S-MEM-17, S-MEM-18, S-MEM-19, S-SET-8 | 0 | identical |
| [pkgs/zero_storage_calls/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/zero_storage_calls/main.prpl) | S-MEM-20, S-CNF-5 | 3 | identical |
| [pkgs/zero_storage_cap/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/zero_storage_cap/main.prpl) | S-MEM-20, S-CNF-5 | 3 | identical |
| [pkgs/zero_storage_f008/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/zero_storage_f008/main.prpl) | S-MEM-21 | 2 | runtime fault formatting |
| [pkgs/zero_storage_nobudget/main.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/zero_storage_nobudget/main.prpl) | S-MEM-17, S-SET-1 | 3 | identical |

## `prpl sec`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/sec_scan.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/sec_scan.prpl) | S-SEC-5, S-CMP-6 | 1 | Single command |

## `prpl shake`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/tool_shake.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tool_shake.prpl) | S-TOOL-6 | 0 | Single command |

## `prpl test`

| Case | Rules | Exit code | Backend comparison |
| --- | --- | --- | --- |
| [cases/tst_coverage.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_coverage.prpl) | S-TST-5 | 0 | Single command |
| [cases/tst_each.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_each.prpl) | S-TST-7 | 0 | Single command |
| [cases/tst_each_duplicate.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_each_duplicate.prpl) | S-TST-7 | 1 | Single command |
| [cases/tst_each_isolated.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_each_isolated.prpl) | S-TST-7 | 1 | Single command |
| [cases/tst_factory.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_factory.prpl) | S-TST-8, S-TST-2 | 0 | Single command |
| [cases/tst_mock.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_mock.prpl) | S-TST-10, S-TST-11 | 1 | Single command |
| [cases/tst_property.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_property.prpl) | S-TST-1, S-TST-2, S-TST-3, R-TST-2 | 1 | Single command |
| [cases/tst_tier_filter.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_tier_filter.prpl) | S-TST-12 | 0 | Single command |
| [cases/tst_tier_guard.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/cases/tst_tier_guard.prpl) | S-TST-11, S-TST-4 | 1 | Single command |
| [pkgs/e2e_app/app_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/e2e_app/app_test.prpl) | S-TST-10, S-TST-11, S-TST-12, S-TST-6, S-TST-5, S-TST-14 | 0 | Single command |
| [pkgs/snap/card_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/snap/card_test.prpl) | S-TST-9 | 0 | Single command |
| [pkgs/snap_changed/card_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/snap_changed/card_test.prpl) | S-TST-9 | 1 | Single command |
| [pkgs/snap_ci/card_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/snap_ci/card_test.prpl) | S-TST-9 | 1 | Single command |
| [pkgs/ws/libs/money/money_test.prpl](https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance/pkgs/ws/libs/money/money_test.prpl) | S-PKG-2, S-TST-1, S-TST-2, S-TST-3, S-PKG-22 | 0 | Single command |
