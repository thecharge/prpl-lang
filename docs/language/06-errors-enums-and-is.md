# Chapter 6: Explicit Errors, Enums, and Enum-Keyed Maps
PRPL has no hidden exceptions and no silent null crashes.
Handle fallible values directly at the call site with `or`.

## Step-by-Step: Enums, Pattern Narrowing, and Enum-Keyed Maps
1. Declare closed states with `enum Role { Admin, Editor, Viewer }`.
2. Unpack payloads safely with `if val is ParseOutcome.Ready(v)`.
3. Map enum keys cleanly with `std/map` and recover missing keys with `or`.

```prpl
use `std/map`

enum Role {
    Admin
    Editor
    Viewer
}

fn role_key(r: Role): text {
    if r is Role.Admin {
        return `admin`
    }
    if r is Role.Editor {
        return `editor`
    }
    return `viewer`
}

fn safe_delta(a: int, b: int): int {
    if b <= 0 {
        return 0
    }
    return a - b
}

enum ParseOutcome {
    Ready(int)
    Missing(text)
}

test `Explicit Errors, Enums, and Enum-Keyed Maps` {
    let ok_val = safe_delta(50, 8)
    let fallback = safe_delta(50, 0)
    let outcome = ParseOutcome.Ready(ok_val)
    let mut extracted = 0
    if outcome is ParseOutcome.Ready(v) {
        extracted = v
    } else if outcome is ParseOutcome.Missing(reason) {
        assert(reason.len > 0, `missing values carry an explanation`)
        extracted = fallback
    }
    let perms = map.new()
        |> map.set(role_key(Role.Admin), `read-write`)
        |> map.set(role_key(Role.Viewer), `read-only`)
    let admin_p = map.get(perms, role_key(Role.Admin)) or `none`
    let editor_p = map.get(perms, role_key(Role.Editor)) or `none`
    assert(extracted == 42 && fallback == 0, `enum matching and safe fallback`)
    assert(admin_p == `read-write` && editor_p == `none`, `enum-keyed map lookup and fallback`)
    print(`extracted={extracted} admin={admin_p} editor={editor_p}`)
}
```

Output:

```text
extracted=42 admin=read-write editor=none
```

Verified test: `Explicit Errors, Enums, and Enum-Keyed Maps` (`363b4c4734d8`).
