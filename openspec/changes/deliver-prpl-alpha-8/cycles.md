# Compiler dependency cycles

The initial research snapshot on 23 December 2026 precedes the requested implementation. See [the combined review](combined-review.md) and tasks 1.166 and 1.194–1.217 for the current scope.
The Linux x86-64 development CLI was built on the uncommitted alpha.8 tree based on `058595f`.
Its SHA-256 was `d58c38c89d0c33fb377aecc174e7c7d24da87e51f2c516bd5157db2c42bbecd0`.
The most consequential result was a nonterminating validation path after successful checking.

## A type can refer to itself without consuming input

```prpl
type A = B
type B = A
let x = 1 as A
print(x)
```

The direct form `type A = A` has the same outcome. For each, `check --level 2` succeeded.
In the VM the cast overflowed the interpreter thread's stack and the process exited 134.
Both `build --level 2` and `build --level 2 --optimize` produced executables.
All four executables reached a two-second execution timeout, independently of compile time.
A separate ten-second limit on `run` also expired in both native modes.
The tests disabled core dumps and limited the processes to 2 GiB of address space.
An unused two-name alias cycle passed checking and the program printed `1`.

[VM validation](../../../crates/prpl-vm/src/validate.rs) follows a named declaration to its type using the same input.
This traversal does not enter a PRPL function, so the ordinary function-call depth guard cannot catch it.
[Lowering](../../../crates/prpl-pir/src/lower/decl.rs) keeps named references. Emitted C contained `prpl_validate_0(value)`
calling `prpl_validate_1(value)` and the latter calling the former with no change to the value.
The checker's [layout traversal](../../../crates/prpl-check/src/soundness/layout.rs) identifies types that need indirection.
Boxing a record cannot resolve an alias that requires no step through the data.

| Control program | Result with the same CLI |
| --- | --- |
| `type Node = { x: int, next: Node? }` and a node ending in `null` | VM and both native modes printed the node |
| `type A = A[]` with `[] as A` | All three returned the empty list |
| `type Node = { next: Node }` with `{} as Node` | All rejected the missing field as data. The printed error wrapper differed, tracked in R18 |
| `type M = { [K in keyof M]: int }` | Check, VM and C emission returned E001, consistent with the [mapped work limit](../../../crates/prpl-syntax/src/mapped/resolve.rs) |
| Two record fields that each reach the same integer alias through a different record | All three printed both fields in order |

A future check should label dependency edges with the work done before following the edge.
Build strongly connected components over references that substitute a type without advancing the input.
Report a concrete cycle and its source locations. An optional wrapper can still forward a non-null input unchanged.
Field and element descent can consume data. Preserve finite recursive values and test deep finite inputs separately.
A cycle of required fields with no possible base case deserves its own inhabitability check.
Compare with the distinction between direct alias substitution and deferred recursive shapes in
[TypeScript 3.7](https://www.typescriptlang.org/docs/handbook/release-notes/typescript-3-7.html#more-recursive-type-aliases).
This recommendation has no implementation or release sign-off here.

## Crate and package graphs

For each of `x86_64-unknown-linux-gnu`, `wasm32-unknown-unknown`, `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`,
query `cargo metadata --format-version 1 --locked --offline --filter-platform TARGET`.
Use resolved package IDs in `workspace_members` as vertices and deduplicate ordered pairs of workspace packages.
Take the transitive closure from each vertex, including a self edge only if a nonempty path returns to the start.
Group mutually reachable vertices. Every configuration had 25 vertices and 130 edges with a normal or build dependency.
Including development dependencies yielded 151 edges. Neither graph had a cyclic component.
The [Cargo resolver](https://doc.rust-lang.org/cargo/reference/resolver.html#dev-dependency-cycles) treats development cycles specially.
This checks the resolved workspace graph, with default features, without compiling or executing those four targets.

I copied [the payments workspace](../../../examples/21_payments_workspace) for each local filesystem test.
The unchanged diamond compiled through `check`. Adding a `ledger` path dependency to `money/pkg.toml` alone still passed.
Using it in `money/lib.prpl` as a direct import or a renamed import (`as book`) closed an actual import cycle.
Both gave E013 at the first line of the ledger import and exit 3.
The [filesystem checker](../../../crates/prpl-pkg/src/graph_check.rs) separates active canonical paths from completed paths.
The [editor linker](../../../crates/prpl-pkg/src/bundle/workspace.rs) maintains its own active set and depth limit.
The [loader](../../../crates/prpl-pkg/src/loader.rs) also has a graph traversal.
All 12 tests in `pkg_loader_and_manifest` and `workspace_snapshot` passed, including repeated dependencies, cycles and recovery.
Future agreement checks should cover canonical path aliases and deep acyclic chains across CLI, editor and browser.
A directory visited on a completed branch must remain shareable.

## Calls, proof and optimization

The mutually recursive countdown reached a normal VM F008 at line 7 for input 10000.
An unbounded pair `foo(n) -> bar(n) -> foo(n)` inside a proof gave an unsupported-expression failure, exit 1.
The [solver lowering](../../../crates/prpl-backend-smt/src/lower_expr.rs) bounds call expansion.
The independent proof `assume(n < 0 && n > 0)` followed by `assert(n == 1)` printed `PROVED` and exited 0.
A satisfiable bounded input and a valid assertion also printed `PROVED`. Check 1.51 tracks that separate distinction.

The [inliner](../../../crates/prpl-opt/src/lib.rs) currently restricts scalar bodies to a subset excluding calls.
[Memory checks](../../../crates/prpl-check/src/memory.rs) already track recursive functions for fixed storage.
For R31, distinguish recursion from purity, totality and stack bounds.
Use a worklist per call component, track external effects monotonically and fall back to unknown on unresolved calls.
Do not use a proof whose only support is that same proof, a contradictory path or a stale layout.
Treat back edges in loops separately from module cycles and preserve the original first evaluation.
No recursive group is a license to hoist a possibly divergent call.
These are design risks. The measured alias failure and contradictory proof are the reproducible problems in this sample.

## Alpha.8 follow-up after the second report

The initial research task (1.116) remains a snapshot. The user subsequently requested implementation. Tasks 1.166 and 1.194–1.217 now track C1–C10 and the extra constant, value and optimizer invariants. The depth test in 1.39 covers the VM only. No package-cycle escape switch, lazy constants or automatic source edits are requested.

The current tree accepted the direct and paired aliases, the obligatory recursive field, revalidation in a predicate or helper, and a missing package even when called. Native compilation failed for a pair of mutually recursive scalar functions in both modes. Keep these cases as negative controls. Check rejected sources without executing unbounded validators.

Use the actual parsed declarations and resolved import identities. The text prototype skips tests, guesses uses from spelling, can mistake quoted text for a symbol reference and does not model package aliases, lexical shadowing or conditional visibility. Treat it as an example of a diagnostic. Check proposed moves against the modified dependency graph, including private helpers. Do not rank moving an import above removing a proven unused import. Underline each participating import. Expose ordered edges and concrete repair choices as structured JSON.

A production package must remain independently buildable. Model its test target separately, importing its own production code and test dependencies. Only permit a test back edge if the production subgraph stays acyclic. A terminating enum alternative can break a type cycle. An enum whose every payload requires another complete copy still needs a finite constructor. An unrelated optional field cannot make a mandatory recursive field constructible. Preserve input-consuming child validation and guard depth at runtime. Reject validation that re-enters the same input without progress.

Consider tail conversion only for direct, compatible groups. Evaluate all argument values before rebinding. Leave continuations with pending cleanup and non-tail work intact. Propagate uncertainty about external calls and range convergence to the whole affected component. A value inserted into itself must see the earlier snapshot, including after last-use optimizations.

Design background includes [the two-class study](https://arxiv.org/abs/2306.10599), [recursive definition modes](https://arxiv.org/abs/1811.08134), [initialization order](https://plg.uwaterloo.ca/~olhotak/pubs/oopsla23b.pdf) and [package-cycle ranking](https://rmod-files.lille.inria.fr/Team/Texts/Papers/Fall11a-Tools2011-UndesirableCycles.pdf). The report's field-study percentages are not PRPL measurements.

### C1, C8, C9 and T6 · First implementation

The direct C11 emitter now declares every synchronous function using the same signature that defines its body, including state-machine wrappers and mutation builds. The package linker reports a failed lookup at the physical import path, even if the caller never uses the imported name. A nested source folder uses the nearest package's manifest. Source records are keyed by declaration kind, rewritten name, line and overload occurrence. Both checking passes restore the declaration's physical file.

`tests/hooks/test_compiler_cycles.py` passed nine tests on the local debug candidate. It checked the C declarations before the first body, forward and reverse order, mutual calls, a packaged alias, missing direct, sibling and transitive dependencies, and a repaired folder import. The source tests used two different siblings with an error on the same line and a transitive dependency under two aliases. CLI JSON and text reported the dependency path and the corrected versions executed in the VM and both native modes. See `target/review.TsZHX7m9/t6-package.log`. Editor and browser coverage is separate in 1.165.
