## Context

Alpha.7 ships one language across native, VM and browser execution.
The same programs supply downloadable examples, compiler tests and the local portal.
The candidate uses alpha.6 as the previous compatibility and mutation baseline.
Beta requirements remain separate.

## Decisions

### Share source and preserve semantics

Use the parser, checker and compiler tables for language features and documentation.
Exercise the public CLI and regenerated lessons with the same compiler.
Use backticks for every PRPL string, including multiline and interpolated strings.
Reject other delimiters without a compatibility switch. Keep CSV field quoting and doubled quotes in the data codec.
Test the same quoted field in the browser and the native tools.
For indexed updates, evaluate the value and index once before writing the checked arithmetic result.
The VM dispatches through its existing binary operators. C11 uses the same helpers as scalar assignment.

Keep radians in the native quantity representation.
Division cancels common dimensions and rejects division by zero.
Convert to a scalar at the trigonometric boundary in Hopf Loom.
Compare the typed design with a scalar sweep and independent geometry.

### Render the actual examples

Copy the tracked source into the site and load the browser compiler in a worker.
Yesterday solves a finite reverse Life problem. Hopf Loom computes the paths before WebGL renders them.
Bloody Good interpolates the PRPL drop positions and switches to software after device loss.
Event Horizon uses the design system and the same ANSI conversion as the terminal.
Echo Vault compiles its PRPL kernel to browser WebAssembly.

Resolve portal CSS variables from the design system palette and motion files during the static build.
The five examples share those variables, typography, focus treatment and reduced motion behavior.
Keep the art within each canvas independent of the control colors.
Check computed control styles against the token source in Chrome.

### Qualify a specific revision

Keep the mutation selection tied to the complete Rust diff from the preceding tag.
Require the real example verifier, browser tests, docs review, and full workspace suite.
Prepare the Docker image and Z3 archive before starting the timed rehearsal.
Only the release workflow can issue qualification evidence for the clean revision.

## Risks and recovery

GPU support varies. Verify nonblank frames and continue on CPU after device loss.
A callback interval measures browser pacing and excludes GPU execution time.
The binary checkpoint reader follows the C writer's current layout and checksum.
The JSON checkpoint format remains separate.
The alpha.6 archive contains double-quoted PRPL programs. Pin all 222 affected source and level pairs.
Require E001 at the original quote location and require acceptance of the migrated example at the same level.
All other accepted originals must still check without edits. Apply this contract only to the alpha.7 transition.
Any change to the candidate invalidates its release evidence. Rebuild and repeat affected checks before qualification.
