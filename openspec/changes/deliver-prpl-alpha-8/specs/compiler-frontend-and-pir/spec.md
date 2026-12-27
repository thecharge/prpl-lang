## ADDED Requirements

### Requirement: Package and callback resolution
The compiler and VM SHALL resolve a typed callback parameter ahead of a global function of the same name.
They SHALL preserve private function bindings throughout a packaged ternary expression.

#### Scenario: Resolve all three operands
- **WHEN** an imported function calls private helpers in the condition and both arms of a ternary
- **THEN** functions of the same names in the importing program cannot replace those private calls
- **AND** direct calls in the importer still resolve locally

#### Scenario: Call the local parameter
- **WHEN** a callback parameter has a different signature from a global function with the same name
- **THEN** direct calls in that scope use the parameter signature for argument checking and invoke its bound value
- **AND** a separate function called from that scope continues to resolve its own bindings

### Requirement: Literal keys and precise values
The frontend SHALL accept quoted, computed and identifier keys with one canonical identity.
It SHALL preserve text, integer and Boolean literal types through narrowing and validation.

#### Scenario: Access the same field
- **WHEN** a record declares ``[`test`]: int`` and a quoted hyphenated key
- **THEN** dot and bracket reads of test agree, and the hyphenated key works through bracket access

#### Scenario: Reject conflicting declarations
- **WHEN** the same key appears twice under different spellings or depends on a runtime call
- **THEN** the compiler identifies the duplicate or nonconstant key before lowering
- **AND** removing the offending declaration restores compilation

#### Scenario: Discriminate variants
- **WHEN** a union uses literal tags for successful and failed results
- **THEN** checking the tag exposes the matching fields and rejects access to the other variant
- **AND** typed JSON validation rejects an unknown tag with its exact field path

### Requirement: TypeScript-compatible index signatures
Every matching property SHALL satisfy its index signature regardless of declaration order.
Known fields SHALL keep narrower types. Unchecked dictionary reads SHALL include absence.

#### Scenario: Reject a conflicting named field
- **WHEN** a type has both `[k: text]: int` and `` `key_name`: `value` ``
- **THEN** checking fails at the label and identifies the incompatible index
- **AND** swapping the declarations gives the same error

#### Scenario: Widen or isolate
- **WHEN** a union index permits integers and the literal `value`, or counters occupy a nested integer dictionary
- **THEN** both corrected examples in the design compile
- **AND** the named label retains its exact type and a different label fails

#### Scenario: Check dynamic access
- **WHEN** a caller reads an arbitrary key from the widened Test example
- **THEN** the result includes absence and the index value union
- **AND** writing 8 directly to `key_name` fails during checking

#### Scenario: Write through a text variable
- **WHEN** a caller assigns 8 through a dynamic text key on the widened Test example
- **THEN** the assignment satisfies the index during checking
- **AND** selecting `key_name` at runtime rejects the write and preserves its previous value
- **AND** selecting `retries` succeeds and stores 8

#### Scenario: Keep constraints at boundaries
- **WHEN** a spread, intersection, alias, conversion or typed file introduces a field incompatible with the index
- **THEN** validation identifies the exact field and keeps the previous value intact
- **AND** a valid record round-trips with its indexed fields through both memory engines

### Requirement: Mapped types and indexed access
PRPL SHALL derive record shapes from finite domains, enum keys, text and keyof projections.
Mapped bodies SHALL follow TypeScript's separation from ordinary property declarations.

#### Scenario: Create a complete map
- **WHEN** Counts maps the three Status literals in the design to integers
- **THEN** all three entries are required and an unexpected fresh literal key fails
- **AND** the corrected map and its partial update produce waiting equal to 2

#### Scenario: Preserve and modify fields
- **WHEN** a mapping uses `keyof T`, `T[k]`, optionality, readonly modifiers and key remapping
- **THEN** each projected value retains its constraints, and prefixed keys appear in completion
- **AND** adding or removing a modifier affects only the projected view
- **AND** a missing patch field leaves the original intact and a present invalid null fails

#### Scenario: Separate mapped and fixed members
- **WHEN** a mapped type also declares an ordinary member, or a reader writes `[k in some text]`
- **THEN** the diagnostic shows an index signature and a separate mapped type with composition
- **AND** the corrected finite intersection type checks

#### Scenario: Keep array grammar
- **WHEN** a package uses lists, fixed dimensions, symbolic dimensions and type-index projections together
- **THEN** both parsers and the formatter preserve every meaning and source location
- **AND** ambiguous binders and recursive expansion fail within the configured resource bounds

### Requirement: Boolean word disjunction and recovery
For plain Boolean operands, infix `or` SHALL have the precedence, associativity and lazy semantics of `||`.
Optional and result values SHALL keep fallback based on the declared domain.

#### Scenario: Short circuit
- **WHEN** a false left operand precedes true, or a true left operand precedes a failing call
- **THEN** the result is true in both cases and the failing call never executes
- **AND** a required right operand executes exactly once and both branches undergo type checking

#### Scenario: Preserve grouping
- **WHEN** a Boolean expression mixes word disjunction, `||`, `&&`, a ternary, pipelines and parentheses
- **THEN** substituting symbolic disjunction for each Boolean word yields identical results and effect counts

#### Scenario: Preserve optional false
- **WHEN** a declared optional Boolean defaults to true
- **THEN** present false stays false and absent becomes true
- **AND** a successfully returned false also survives error recovery

#### Scenario: Keep non-Boolean forms
- **WHEN** a program uses result declarations, `or return`, `or exit`, `or skip` or `or stop`
- **THEN** each original action retains its control flow
- **AND** ambiguous operands receive a diagnostic and an explicit resolution

### Requirement: Integer bitwise expressions
The language SHALL expose AND, OR, XOR, complement, left shift, arithmetic right shift and logical right shift.
It SHALL preserve power, library operations and the type grammar.

#### Scenario: Compute masks
- **WHEN** the operator examples in the design execute
- **THEN** each result matches its independent expected integer on every supported engine
- **AND** exponentiation remains right-associative and `2 ^ 3` remains 8

#### Scenario: Check boundaries
- **WHEN** a signed 64-bit shift uses 0, 63, 64 or a negative count
- **THEN** 0 and 63 produce defined results, while invalid counts fail consistently before shifting
- **AND** a subsequent valid call succeeds and a Boolean operand fails type checking

#### Scenario: Resolve overlapping tokens
- **WHEN** source contains type unions, intersections, nested generic closers, pipelines, comparisons and bitwise expressions
- **THEN** parsing and format round-trips preserve the documented precedence and existing meanings

### Requirement: Calls preserve declared input and output types
The compiler SHALL check declared types, default values, callbacks, payloads, all return paths and ignored errors. A fallible value SHALL require handling before use as its success type. Dynamic typed boundaries SHALL validate their input. The compiler SHALL distinguish declared any from unresolved inference and retain diagnostic source identity.

#### Scenario: Reject an unhandled conversion
- **WHEN** a program reduces mapped values that include an unchecked conversion
- **THEN** checking diagnoses the unhandled error at the use
- **AND** a dynamic invalid item cannot reach unboxed arithmetic

#### Scenario: Write back mutable values
- **WHEN** a mutable record is passed to a mutable parameter with or without the call-site marker
- **THEN** changes reach the original binding and independent copies retain their old values
- **AND** an immutable argument fails checking

#### Scenario: Resolve an imported type mismatch
- **WHEN** the bad return is on the fifth line of an imported file
- **THEN** each consumer reports the original path and line even if the entry point has only one line

### Requirement: Collection expressions preserve their declared meaning
The language SHALL apply numeric operations element by element, concatenate by spread, limit heterogeneous literals to explicit any element contexts and enforce compatible fallback types. Optional comparisons SHALL require a prior guard except when testing null. Statement loops SHALL yield into the enclosing collector and ordered capped loops SHALL honor stop.

#### Scenario: Combine two lists
- **WHEN** the operands are `[1, 2]` and `[3, 4]`
- **THEN** addition produces `[4, 6]` and a spread of the two produces `[1, 2, 3, 4]`

#### Scenario: Stop before the sixth result
- **WHEN** an ordered comprehension stops before yielding index five at cap two
- **THEN** the result contains exactly indices zero through four and no later effect occurs

#### Scenario: Remove stale refinements
- **WHEN** a nested statement can reset a narrowed optional to null
- **THEN** comparison to a non-null value after the join requires another guard

### Requirement: Productive types and bounded calls
The compiler SHALL reject alias cycles, obligatory recursive values without a finite constructor and validators re-entering the same input. It SHALL preserve productive recursion, emit matching signatures before calls, keep value snapshots acyclic and report excessive non-tail recursion as a located fault. Simple mutually recursive tail calls SHALL execute with bounded stack.

#### Scenario: Check a tree
- **WHEN** a recursive reference is guarded by a list, optional or terminating enum choice
- **THEN** a finite instance validates and malformed children are rejected
- **AND** replacing all terminating paths with mandatory recursion gives a checker error with a repair

#### Scenario: Run mutual calls
- **WHEN** two simple functions call each other in tail position three million times
- **THEN** the VM and each native optimization mode return the expected value with bounded stack
- **AND** a non-tail infinite call fails normally and reports the original source

### Requirement: Safe source transformation
PRPL SHALL preserve unit expressions when formatting, validate the result before writing and diagnose excessive expression depth during parsing.

#### Scenario: Format a unit power
- **WHEN** the formatter receives a quantity with a reciprocal squared unit
- **THEN** the formatted program parses, retains the same meaning and formats identically a second time
- **AND** any failed output validation leaves the source unchanged

#### Scenario: Handle deep source
- **WHEN** an expression contains twenty thousand consecutive binary additions
- **THEN** CLI and editor paths produce a source diagnostic without aborting or overwriting input

### Requirement: Hypergraph incremental compilation with early cutoff and pass profiling
The PRPL compiler SHALL index user PRPL modules, declarations, branches, calls, contracts, types, PIR functions, SMT proof obligations and codegen units directly into the exact same 3-table UUID hypergraph (`nodes(id TEXT, key BLOB)`, `edges(id TEXT, samples, total_ns)`, `incidence(edge_id, node_id, position)`). PRPL linting, complexity and coding-guide checks, security and taint analysis, batched mutation selection and iterative red-green early-cutoff compilation SHALL execute as queries over this hypergraph, SHALL bind cached artifacts to `sha256(current_exe())`, SHALL match `PRPL_NO_CACHE=1` identically, and SHALL record real per-pass `(samples, total_ns)`.

#### Scenario: Early cutoff and query-driven checks inside PRPL
- **WHEN** a PRPL function body is edited without changing its expanded signature, contract, capabilities or generic instantiations
- **THEN** lint, complexity, security and type queries re-evaluate only the affected hyperedges and callers remain green without re-proving unchanged SMT obligations
- **AND** per-pass `(samples, total_ns)` profiles are recorded in `edges`

#### Scenario: Invalidate on compiler identity change and verify parity
- **WHEN** the compiler executable digest changes or `PRPL_NO_CACHE=1` is set
- **THEN** cached compiler hyperedges are not reused
- **AND** iterative output matches fresh uncached diagnostics, stdout, stderr and exit status identically
