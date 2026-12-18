# Choosing PRPL for a data tool

PRPL is in alpha. Try a small input before you port a tool or change a production workflow.

```mermaid
flowchart LR
  Input["Same input file"] --> Reference["Existing program"]
  Input --> Candidate["PRPL program"]
  Reference --> Compare["Compare output and exit codes"]
  Candidate --> Compare
  Compare --> Measure["Measure time and memory"]
```

## From another language

| If you use | Try this in PRPL | Check before porting |
| --- | --- | --- |
| Python | Run a script with `prpl run --vm`. | Declare the fields you expect from each input row. |
| TypeScript | Compose record types with spreads and intersections. | Validate imported data before you use its fields. |
| Go | Limit parallel loop iterations with `cap`. | Check output order and memory use with large inputs. |
| Rust | Use `or` to handle a failed operation. | Check which errors your function handles or passes on. |
| Zig | Compile a native program with `prpl build`. | Choose a supported target and install a C compiler. |

## Compare results

Start with the [typed CSV example](typed-csv.md). Compare a valid row and a row with an invalid count.
Check the output, error location, and exit status before you measure speed.

The [benchmark reports](../../site/benchmarks.html) describe specific inputs, programs, and machines.
Peak resident memory measures the physical memory a process used at its busiest point.
A PRPL allocation limit covers the selected region. The operating system also counts code, stacks, and other memory.

Compare programs with the same algorithm and thread count. Record cold and repeated runs separately.
Use the [native build guide](incremental-native-builds.md) to check which compiled objects PRPL reused.
