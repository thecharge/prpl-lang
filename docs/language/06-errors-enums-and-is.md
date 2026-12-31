# Chapter 6: Explicit Errors, Enums, and Enum-Keyed Maps
PRPL has no hidden exceptions and no silent null crashes.
Handle fallible values at the call site with `or`, `or return`, or `or exit`.
> **Why PRPL does this:** Explicit error propagation makes every failure path visible in code review and static analysis.
## Common Errors
Putting a literal inside `Enum.Variant(...)` in an `if x is ...` check fails parsing.
Bind a variable name like `if outcome is ParseOutcome.Ready(v)` and test `v` inside the block.
## Step-by-Step: Config Parser and RBAC Policy Evaluator
1. Return a closed `enum` (`ParseOutcome`) from a config parser.
2. Narrow both `Ready(v)` and `Missing(reason)` branches explicitly.
3. Map `Role` keys in `std/map` and default unknown roles with `or`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dXNlIGBzdGQvbWFwYAplbnVtIFJvbGUgeyBBZG1pbiwgRWRpdG9yLCBWaWV3ZXIgfQpsZXQgcGVybXMgPSBtYXAubmV3KCkgfD4gbWFwLnNldChgZWRpdG9yYCwgYHdyaXRlLWRyYWZ0YCkKYXNzZXJ0KChtYXAuZ2V0KHBlcm1zLCBgZWRpdG9yYCkgb3IgYG5vbmVgKSA9PSBgd3JpdGUtZHJhZnRgKQpwcmludChgb2tgKQo&level=1).
## Exercise
Add a `Role.Editor` entry with `write-draft` and assert that lookup returns it.
<details><summary>Show solution</summary> `let perms2 = map.set(perms, role_key(Role.Editor), `write-draft`); assert((map.get(perms2, role_key(Role.Editor)) or `none`) == `write-draft`)`</details>

```prpl
use `std/map`

use `std/text`

enum Role { Admin, Editor, Viewer }

enum ParseOutcome { Ready(int), Missing(text) }

fn role_key(r: Role): text {
    if r is Role.Admin { return `admin` }
    if r is Role.Editor { return `editor` }
    return `viewer`
}

fn safe_delta(a: int, b: int): int {
    if b <= 0 { return 0 }
    return a - b
}

fn parse_timeout_ms(raw: int): ParseOutcome {
    if raw <= 0 || raw > 60000 { return ParseOutcome.Missing(`timeout must be between 1 and 60000 ms`) }
    return ParseOutcome.Ready(raw)
}

test `Explicit Errors, Enums, and Enum-Keyed Maps` {
    let good_cfg = parse_timeout_ms(2500)
    let bad_cfg = parse_timeout_ms(0)
    let mut timeout = 1000
    if good_cfg is ParseOutcome.Ready(v) { timeout = v } else if good_cfg is ParseOutcome.Missing(m) { timeout = 0 }
    let mut reason_text = ``
    if bad_cfg is ParseOutcome.Missing(reason) { reason_text = reason } else if bad_cfg is ParseOutcome.Ready(v) { reason_text = `` }
    let delta = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let perms = map.new() |> map.set(role_key(Role.Admin), `read-write`) |> map.set(role_key(Role.Viewer), `read-only`)
    let admin_p = map.get(perms, role_key(Role.Admin)) or `none`
    let editor_p = map.get(perms, role_key(Role.Editor)) or `none`
    assert(timeout == 2500 && delta == 42 && fallback == 0, `config parse and delta fallback`)
    assert(reason_text.contains(`1 and 60000`), `missing branch explains invalid timeout`)
    assert(admin_p == `read-write` && editor_p == `none`, `enum-keyed RBAC policy lookup`)
    print(`timeout={timeout} admin={admin_p} editor={editor_p}`)
}
```

Output:

```text
timeout=2500 admin=read-write editor=none
```

Verified test: `Explicit Errors, Enums, and Enum-Keyed Maps` (`82960f724be0`).
