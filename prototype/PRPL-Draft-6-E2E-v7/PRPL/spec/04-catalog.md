---

## 16. Diagnostics catalog

**S-DIA-1** (R-DOC-1) Every message has three parts: what failed and where, why, and one exact fix.

**S-DIA-2** An implementation MUST use these codes.

| Code | Meaning | Rule |
|---|---|---|
| E001 | Syntax error, including a reserved word used as a name | S-LEX-3, S-SYN-4 |
| E002 | Unknown name, or a private name of another package | S-PKG-3, S-FN-4 |
| E003 | A value without `mut` is changed | S-VAL-3 |
| E004 | A `cap` loop changes an outside value | S-CON-4 |
| E005 | Wrong type, or an optional used without a check | S-TYP-12 |
| E006 | A result that can fail is used without `or` or `is` | S-ERR-5 |
| E007 | A function can end without `return` | S-SYN-7 |
| E008 | Not every choice of an enum is handled | S-CTL-6 |
| E009 | `int / int` | S-TYP-4 |
| E010 | `int` and `float` mixed | S-TYP-3 |
| E012 | Units do not match | S-TYP-29 |
| E013 | Circular import | S-PKG-10 |
| E014 | Two packages have the same name | S-PKG-7 |
| E015 | A capability is missing | S-PKG-27 |
| E016 | Tainted data reaches a sink | S-SEC-3 |
| E017 | A gate limit is exceeded | S-CMP-2 |
| E018 | `mut` needs `@allow_mutation` | S-CMP-4 |
| E019 | Too many escape hatches | S-CMP-5 |
| E021 | A decorator that repeats a call needs `@idempotent` | S-DEC-7 |
| E022 | A GPU kernel allocates, does I/O, or calls itself | S-L3-5 |
| E030 | A feature needs a higher level | S-LVL-3 |
| E031 | `skip` or `stop` outside a loop | S-CTL-9 |
| E032 | `yield` outside a generator or a loop used as a value | S-CON-8 |
| E033 | A dependency hash does not match the lock file | S-PKG-17 |
| E034 | A statement outside the entry file | S-PKG-4 |
| E035 | A secret in the code | S-SEC-5 |
| E036 | Weak crypto | S-SEC-5 |
| E037 | A book folder has no title in `kb.toml`, or `kb.toml` is missing | S-KB-5 |
| E038 | A doc path has the wrong form, or two pages share a path or number | S-KB-1, S-KB-5 |
| E039 | A doc page has no title, or a sentence is too long | S-KB-2 |
| E040 | Coverage is below `min_coverage` | S-TST-5 |
| E041 | The mutation score is below the minimum, or a test fails before any change | S-TST-6 |
| E042 | Two cases of one test have the same name | S-TST-7 |
| E043 | A test breaks its tier with a direct call | S-TST-11 |
| E044 | A mutation skip has no reason | S-TST-13 |
| E045 | A wrong section, key, or value in `cluster.toml` | S-SET-1 |
| E046 | Work that can grow runs outside a memory boundary in zero-storage mode | S-MEM-20 |
| E047 | A board or ring without the declared type of its values | S-MEM-14, S-MEM-22 |
| E048 | A ring of values that can grow, such as text or lists without a size | S-MEM-22 |
| W002 | A library memory hint that the program does not follow | S-SET-4 |
| W003 | A loop keeps giving a `let mut` from outside it a new list or record | S-MEM-23 |

Example messages:

```text
E003: count cannot change (line 4)
You made count with let. A let value stays the same.
Fix: on line 2, write let mut count = 0
```

```text
E004: total cannot change here (line 5)
Rounds of a cap loop run at the same time.
Fix: yield each value from the loop, then add them with sum.
```

```text
E016: tainted data reaches a database query (line 6)
The value id comes from the network. It can contain SQL.
Fix: use db.query_with and pass id in the list of values.
```

---

## 17. Proofs

**S-PRF-1** (R-VER-2) The file `proofs/README.md` lists each proof, its tool, and its status.

| ID | Statement | Rules |
|---|---|---|
| P1 | A well-typed core program never reaches a stuck state. Results have their declared types. | S-TYP-12, S-ERR-5, S-VAL-3 |
| P2 | A `cap` loop body that writes no outside value gives the same results and store in every order. | S-CON-4, S-CON-5 |
| P3 | Under the outward-reference rule, freeing a scope never leaves a live reference to freed memory. | S-MEM-4, S-MEM-5, S-MEM-6 |
| P4 | A fixed-tree sum depends only on the values, not on the workers. A chunked `int` sum equals the sequential sum. | S-CON-9 |
| P5 | A well-typed core program never passes a tainted value to a sink, and never ignores an error. | S-SEC-3, S-ERR-5 |

---

## 18. Conformance

**S-CNF-1** An implementation conforms when it passes every test in `conformance/`.

**S-CNF-2** Each test file names the rules it covers in a first-line comment: `// covers: S-VAL-3`.

**S-CNF-3** A test file ends with its expected result in comments: `// expect: output` lines, `// expect-error: E003`, or `// expect-fault: F001`.

**S-CNF-4** (R-TST-9) An implementation MUST pass the same kinds of gates that it enforces on PRPL code:

- unit, integration, and end-to-end tests, with docs built from them as in section 14.1,
- line coverage, with a minimum,
- mutation tests, with the score published,
- SAST, lint, format, and dead-code checks.

`quality/vm_quality.py` and `quality/mutate_vm.py` run these gates on the VM.

**S-CNF-5** (R-CHK-1) A conformance test that expects a static error MUST also get it from `prpl check`, which runs no code. When the VM finds a checker error while running, it MUST exit with code 4. Code 4 means a bug in the checker.

---

## Appendix A: Built-in functions

| Group | Names |
|---|---|
| Output | `print` |
| Files | `read`, `read_line`, `write`, `write_csv`, `open`, `create`, `close` |
| Numbers | `abs`, `sqrt`, `round`, `floor`, `min`, `max`, `div`, `float`, `int` |
| Lists and streams | `len`, `sum`, `mean`, `map`, `filter`, `take`, `collect`, `first`, `sort`, `upper`, `lower`, `range` |
| Results | `is_ok` |
| Tests and proofs | `assert`, `any`, `assume` |
| System | `env`, `now`, `now_ms`, `sleep` |
| Level 3 | `sizeof`, `offsetof`, `alloc_bytes` |
| Arrays | `matmul` |

## Appendix B: Glossary

| Word | Meaning |
|---|---|
| Blackboard | A shared, versioned map for long-lived data |
| Canonical form | The one formatted way to write code |
| Capability | A power that a package declares, such as network access |
| Escape hatch | A decorator with a reason that relaxes one rule |
| Fault | A bug that stops a task |
| Gate | A compliance rule that the compiler checks |
| Identity | A package name plus its major version |
| Region | The memory that one task owns |
| Scope | The part of a region that one block owns |
| Sink | A place where data has an effect |
| Taint | A mark on data from outside the program |
| Task | A unit of work with its own region |
