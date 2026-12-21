# Chapter 5: Typed Schemas, Multi-Type Spreads, and Safe Validation
External input from files or HTTP arrives as untrusted `Data`.
Compose schemas by spreading multiple types (`...Identity`, `...Contact`).
Attach custom error messages to range bounds like `int(1, 9999, \`id out of bounds\`)`.

## Step-by-Step: Validate and Recover Safely
1. Compose a record schema from reusable types with `...TypeA` and `...TypeB`.
2. Validate untrusted input with `value as Schema`.
3. Recover cleanly with `or fallback` or `if res is ValidationError`.

```mermaid
flowchart LR
    Raw["Untrusted Input"] --> Cast["as Account"]
    Cast -->|Valid| Typed["Typed Account"]
    Cast -->|Invalid| Safe["or fallback / is ValidationError"]
```

## Verified Schema and Recovery Example

```prpl
type Identity = {
    id: int(1, 9999, `id must be between 1 and 9999`)
}

type Contact = {
    email: text(3, 120, `email length out of bounds`)
}

type Account = {
    ...Identity
    ...Contact
    active: bool = true
}

type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = `unknown`
}

@e2e

test `Multi-Type Spreads and Custom Validation Messages` {
    let people = read(`data/people.csv`) as Person[] or []
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
        }
    }
    let acc: Account = { id: 42, email: `ada@prpl.dev` }
    let bad = { id: 0, email: `ada@prpl.dev` } as Account
    let mut err_msg = `ok`
    if bad is ValidationError {
        err_msg = bad.message
    }
    let recovered = bad or { id: 1, email: `guest@prpl.dev`, active: false }
    assert(adults == 2 && acc.active, `CSV rows and default field`)
    assert(err_msg == `id must be between 1 and 9999`, `custom validation message`)
    assert(recovered.id == 1, `safe recovery without crashing`)
    print(`adults={adults} err={err_msg} recovered={recovered.id}`)
}
```

Output:

```text
adults=2 err=id must be between 1 and 9999 recovered=1
```

Verified test: `Multi-Type Spreads and Custom Validation Messages` (`1ecd203dc141`).
