# What alpha.7 actually does

These are observations from `058595f` on 22 December 2026. They describe the starting point for alpha.8.
The local compiler reported `prpl 1.0.0-alpha.7`. The [public syntax page](https://prpl.sndv.xyz/PRPL-Syntax.html) matched the checked-in HTML.

## Broken tables

`scripts/site_markdown.py` splits each row at every vertical bar.
Counting header and data cells in the served HTML gave these results.

| Section | Row | Headers | Data cells | Expected text |
| --- | --- | --- | --- | --- |
| Operators | Logical OR | 4 | 6 | `\|\|` |
| Operators | Pipeline | 4 | 6 | `\|>` and the full expression |
| Progressive levels | Level 2 | 3 | 4 | One complete feature list |

A page can fit a phone screen and still lose the association between an operator and its explanation.
Check cell text and width together. Test the literal copied characters in browser help too.

## Compiler probes

Each row used a fresh program with `prpl run --vm --level 2` and the corresponding import.
The proposal changes the first result and preserves the next three.

| Expression | Observed result |
| --- | --- |
| `false or true` | `false` |
| `false \|\| true` | `true` |
| `flag or true` with `let flag: bool? = false` | `false` |
| `flag or true` with `let flag: bool? = null` | `true` |
| `5 & 3`, `5 \| 3`, `1 << 2`, `~1` | E001 on each expression |
| `bits.and(5, 3)`, `bits.or(5, 3)`, `bits.xor(5, 3)` | 1, 7, 6 |
| `2 ^ 3` | 8 |
| ``use `std/iso` as ids`` | E001 after the path |
| The proposed Test declaration | E001 at the first field |
| ``type Name = `value` `` | E001 at the literal |
| ``iso.country_code(`zz`)``, ``iso.currency(`zzz`)`` | ZZ and ZZZ. Both functions check spelling and length. |
| ``iso.bic(`UNCRBGSF`)``, `time.add_days(0, 1)` | E002 for both advertised members |

## TypeScript compatibility check

I ran TypeScript 6.0.2 with `--strict --noUncheckedIndexedAccess --exactOptionalPropertyTypes --noEmit`.
Each example used an isolated module. The PRPL translations belong to the proposed version.

| TypeScript input | Observed outcome |
| --- | --- |
| `{ [k: string]: number, key_name: 'value' }` | TS2411. The declared field must satisfy the index. |
| `{ [k in 'a' \| 'b']: number; test: number }` | TS7061. The mapped body cannot contain a named member. |
| Read an unknown dictionary entry directly into a number | TS2322. The entry might be absent. |
| Widen the index to `number \| 'value'` and keep the narrower named literal | Accepted |
| Put integer counters under `counts` and keep the label beside them | Accepted |
| Map a finite union, form a partial patch and prefix mapped keys | Accepted |
| Assign 8 to the widened example's `key_name` using its literal key | TS2322. The field only accepts `'value'`. |
| Assign 8 to that example through a variable of type `string` | Accepted. The index allows numbers. |

These are type checks. PRPL also validates the resolved field when executing a dynamic write.

## Lesson draft — replace one reading

A sensor recorded 90 instead of 30. Save the corrected list and keep the original for comparison.
Index zero names the first reading. The incorrect reading sits at index two.

Save this as `readings.prpl`.

```prpl
let readings = [10, 20, 90, 40, 50]
let before = readings[..2]
let after = readings[3..]
let fixed = [...before, 30, ...after]
let report = { values: readings, checked: false }
let reviewed = { ...report, values: fixed, checked: true }

print(before)
print(after)
print(reviewed.values)
print(report.values)
print(reviewed.values[1..=3])
print(reviewed.values[-1])
```

Run `prpl run --vm readings.prpl` or `prpl run readings.prpl`.
Both commands produced these lines with native caching disabled.

```text
[10, 20]
[40, 50]
[10, 20, 30, 40, 50]
[10, 20, 90, 40, 50]
[20, 30, 40]
50
```

| Expression | Which readings does it keep? | Output |
| --- | --- | --- |
| `readings[..2]` | Start at zero and stop before index two. | `[10, 20]` |
| `readings[3..]` | Start at index three and continue through the last item. | `[40, 50]` |
| `[...before, 30, ...after]` | Insert each item from both slices around the correction. | `[10, 20, 30, 40, 50]` |
| `reviewed.values[1..=3]` | Include both endpoints. | `[20, 30, 40]` |
| `reviewed.values[-1]` | Count one item back from the end. | `50` |

The record spread copies the original fields. Later fields replace the copied values in the new report.
Change `[..2]` to `[..3]`. Both engines now print `[10, 20, 90, 30, 40, 50]` for the correction.
The first slice kept the incorrect reading. Restore `[..2]` to remove it. Both engines returned the original six output lines again.

## Lesson draft — trace a compiler and its program

A span records a unit of work. Its name says what happened. Its duration tells you how long it took.
Use the same [example](../../../examples/15_otel_observability.prpl) for each step.
The example adds two sums. It prints `otel_traced_sum=6325` when you run it.

Start in the repository root with the compiler on your path. Use a fresh output directory.

```bash
mkdir trace-demo
cp examples/15_otel_observability.prpl trace-demo/lesson.prpl
cd trace-demo
prpl build --otel file --otel-out build.jsonl lesson.prpl -o lesson
PRPL_OTEL_MODE=file PRPL_OTEL_OUT=runtime.jsonl ./lesson
prpl run --vm --otel stream lesson.prpl 2>vm.jsonl
```

The alpha.7 probe used the same program in a temporary directory.
It captured the VM stream from standard error. Each line contains a separate JSON object.

| File | What happened | Observed names in order |
| --- | --- | --- |
| `build.jsonl` | The compiler checked the program, emitted C and built the executable. | `build.parse_check_lower`, `build.emit_c11`, `build.compile_native` |
| `runtime.jsonl` | The executable ran the two sums inside the pipeline. | `compute_step`, `compute_step`, `pipeline_root`, `program` |
| `vm.jsonl` | The VM also reported function events. | `fn run_traced`, `fn compute_step`, `compute_step`, `fn compute_step`, `compute_step`, `pipeline_root`, `program` |

Read `name` first. Compare `duration_ns` only on timed records.
Use `trace_id` to group related work. Match a child's `parent_span_id` to the parent's `span_id`.
The VM's short function events have only `kind` and `name`. Omit them from duration calculations.
The build command creates the executable. Only the next command runs that executable.
These observations cover local JSON lines. Collector ingestion needs a separate receiving test.
