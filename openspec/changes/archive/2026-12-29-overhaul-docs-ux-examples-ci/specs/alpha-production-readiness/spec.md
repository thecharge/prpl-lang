## ADDED Requirements

### Requirement: Runnable landing page projects
The portal SHALL publish tested programs for an HTTP service, quadratic equations and streaming JSONL.
Each project SHALL include an entry point, input data where needed, and success and failure cases.

#### Scenario: Open a showcase program
- **WHEN** a reader follows a landing page example into the browser IDE
- **THEN** the program matches its tracked source under `examples/site_showcase`
- **AND** the service handles invalid input, the calculator respects its memory budget, and the stream handles invalid rows

### Requirement: Language reference and guided chapters
The documentation SHALL provide a searchable language reference and twelve ordered chapters.
The reference SHALL cover keywords, operator precedence, types, decorators, tests, proofs and diagnostics.
The chapters SHALL use plain explanations, runnable programs and examples of error recovery.

#### Scenario: Learn a language feature
- **WHEN** a reader starts with installation and follows the chapter links
- **THEN** the lessons progress from bindings and text through data, memory, concurrency, streams, units, proofs and HTTP
- **AND** examples use the current compiler syntax
- **AND** the memory chapter illustrates allocation and spill behavior

### Requirement: Single source for guides and examples
The site SHALL provide one HTTP guide and dedicated guides for packages, tools, interop, GPU, embedded targets and observability.
The generator SHALL build navigation, search and example links from the tracked inputs.

#### Scenario: Verify the documentation before release
- **WHEN** the delivery checks rebuild the portal
- **THEN** stale pages, broken links and mismatched IDE projects fail validation
- **AND** prose checks enforce the twenty-word sentence limit
- **AND** browser tests exercise the published examples and navigation

### Requirement: Reuse authenticated release evidence
The release worker SHALL bind completed checks to the candidate revision and verified inputs.
The pre-push hook SHALL verify the same authenticated distribution evidence before reusing completed work.

#### Scenario: Resume an interrupted release
- **WHEN** the operator resumes a release after a completed stage
- **THEN** the worker verifies the saved revision, inputs and outputs before reusing that stage
- **AND** missing or changed evidence prevents reuse
- **AND** a pending upload cannot count as completed publication
