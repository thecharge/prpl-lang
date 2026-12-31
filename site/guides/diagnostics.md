# Normative PRPL Diagnostic Catalog

This reference is generated directly from `prpl-diag::CATALOG` during E2E verification.
Every diagnostic reports the file, line, cause, and one plain-English fix.

## Compile-Time Errors (`E001`–`E054`, Exit Code `3`)

| Code | Rule | Meaning |
| :--- | :--- | :--- |
| `E001` | `S-LEX-3` | Syntax error or reserved word used as a name. |
| `E002` | `S-PKG-3` | Unknown name or private name of another package. |
| `E003` | `S-VAL-3` | A value without mut cannot change. |
| `E004` | `S-CON-4` | A cap loop cannot change an outside value. |
| `E005` | `S-TYP-12` | Wrong type, variance mismatch, or unchecked optional. |
| `E006` | `S-ERR-5` | Fallible result used without or or is. |
| `E007` | `S-SYN-7` | Function path can end without return. |
| `E008` | `S-CTL-6` | Not every enum choice is handled. |
| `E009` | `S-TYP-4` | Whole numbers cannot use slash division. |
| `E010` | `S-TYP-3` | Whole numbers and floats cannot mix. |
| `E012` | `S-TYP-29` | Physical units do not match. |
| `E013` | `S-PKG-10` | Packages form a circular import cycle. |
| `E014` | `S-PKG-7` | Two imported packages share one name. |
| `E015` | `S-PKG-27` | Package uses a capability it did not declare. |
| `E016` | `S-SEC-3` | Tainted data reaches a sensitive sink. |
| `E017` | `S-CMP-2` | Code quality gate limit is exceeded. |
| `E018` | `S-CMP-4` | Mutation needs an allow_mutation decorator with reason. |
| `E019` | `S-CMP-5` | Package exceeds its escape-hatch budget. |
| `E021` | `S-DEC-7` | Retrying decorator requires idempotent on target function. |
| `E022` | `S-L3-5` | GPU kernel allocates, waits, recurses, or does IO. |
| `E030` | `S-LVL-3` | Feature needs a higher PRPL level. |
| `E031` | `S-CTL-9` | skip or stop used outside a loop. |
| `E032` | `S-CON-8` | yield used outside a generator or loop value. |
| `E033` | `S-PKG-17` | Lockfile hash mismatch or stale frozen lock. |
| `E034` | `S-PKG-4` | Top-level statement appears outside the entry file. |
| `E035` | `S-SEC-5` | Likely secret found in source code. |
| `E036` | `S-SEC-5` | Weak cryptographic algorithm is banned. |
| `E037` | `S-KB-5` | Book section title or kb.toml is missing. |
| `E038` | `S-KB-1` | Invalid or duplicate doc page path. |
| `E039` | `S-KB-2` | Doc page lacks title or exceeds 20 words. |
| `E040` | `S-TST-5` | Statement coverage is below min_coverage. |
| `E041` | `S-TST-6` | Mutation score is below minimum threshold. |
| `E042` | `S-TST-7` | Two table test cases share one name. |
| `E043` | `S-TST-11` | Test calls an API forbidden for its tier. |
| `E044` | `S-TST-13` | Mutation exclusion needs a plain-English reason. |
| `E045` | `S-SET-1` | Invalid section, key, or value in cluster.toml. |
| `E046` | `S-MEM-20` | Growable work runs outside mem.limit in zero-storage mode. |
| `E047` | `S-MEM-14` | Board or ring lacks an explicit value type. |
| `E048` | `S-MEM-22` | Ring element type does not have fixed size. |
| `E049` | `S-MEM-11` | Package memory backend or zero-storage contract conflict. |
| `E050` | `S-PKG-20` | Invalid package metadata, branch policy, or dirty tree. |
| `E051` | `S-PKG-20` | Version bump is lower than compiler-proven breaking diff. |
| `E052` | `S-PKG-26` | Dependency license violates package license allowance. |
| `E053` | `S-PKG-15` | Invalid package freeze reason or MVS version conflict. |
| `E054` | `S-FN-5` | Duplicate or ambiguous function overload definition. |

## Warnings (`W001`–`W010`, Non-Blocking Unless Strict)

| Code | Rule | Meaning |
| :--- | :--- | :--- |
| `W001` | `S-ERR-6` | Default or expression hides a typed error. |
| `W002` | `S-SET-4` | Program overrides a library memory backend hint. |
| `W003` | `S-MEM-23` | Loop replaces an outer mutable list or record. |
| `W004` | `S-PKG-15` | Newer security fix exists above frozen package version. |
| `W005` | `S-CON-3` | cap loop runs in order because parallel safety could not be proven. |
| `W010` | `S-SPELL-1` | Possible spelling error or forbidden term in source or docs. |

## Runtime Faults (`F001`–`F011`, Exit Code `2`)

| Code | Rule | Meaning |
| :--- | :--- | :--- |
| `F001` | `S-ERR-7` | Assertion condition evaluated to false. |
| `F002` | `S-ERR-7` | Signed or unsigned whole-number arithmetic overflowed. |
| `F003` | `S-ERR-7` | Index fell outside valid list or array bounds. |
| `F004` | `S-ERR-7` | Division or remainder by zero. |
| `F005` | `S-ERR-7` | Type limit check failed without as. |
| `F006` | `S-ERR-7` | Execution exceeded the mutation step limit. |
| `F007` | `S-ERR-7` | Test broke its tier boundary at run time. |
| `F008` | `S-ERR-7` | Memory ran out outside every memory boundary. |
| `F009` | `S-ERR-7` | Runtime array shapes did not match. |
| `F010` | `S-ERR-7` | Invalid regular expression or pattern limit exceeded. |
| `F011` | `S-ERR-7` | Platform sandbox or Landlock enforcement failed. |

