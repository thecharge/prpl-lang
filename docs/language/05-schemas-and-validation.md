# Chapter 5: Typed Schemas, Multi-Type Spreads, and Safe Validation
External data from files, JSON, or HTTP arrives as untrusted `Data`.
Compose schemas by spreading reusable types (`...Identity`, `...Contact`).
Attach custom messages to bounds like `int(1, 9999, \`id must be between 1 and 9999\`)`.
> **Why PRPL does this:** Treating external payloads as untrusted `Data` forces validation at every system boundary.
## Common Errors
Using raw `Data` before validating with `as Schema` fails type checking (`E005`).
Always inspect `ValidationError` or supply a safe `or` fallback.
## Step-by-Step: Customer Signup and CSV Import Pipeline
1. Load `data/people.csv` and validate rows into `Person[]`.
2. Parse a JSON signup payload via `std/data` and validate into `Account`.
3. Catch invalid bounds with `if bad is ValidationError` and recover cleanly with `or`.
Try it live: [Open in Browser IDE](https://prpl.sndv.xyz/ide/#code=dHlwZSBBY2MgPSB7IGlkOiBpbnQoMSwgOTk5OSksIGVtYWlsOiB0ZXh0KDMsIDEyMCksIGFjdGl2ZTogYm9vbCA9IHRydWUgfQpsZXQgYSA9IHsgaWQ6IDcsIGVtYWlsOiBgYm9iQHBycGwuZGV2YCB9IGFzIEFjYyBvciBleGl0IGBiYWRgCmFzc2VydChhLmFjdGl2ZSkKcHJpbnQoYS5lbWFpbCkK&level=1).
## Exercise
Validate `{ id: 7, email: \`bob@prpl.dev\` }` as `Account` and assert `active == true`.
<details><summary>Show solution</summary> `let acc = { id: 7, email: `bob@prpl.dev` } as Account or exit `invalid``</details>

```prpl
use `std/json`

use `std/text`

use `std/data`

type Identity = { id: int(1, 9999, `id must be between 1 and 9999`) }

type Contact = { email: text(3, 120, `email length out of bounds`) }

type Account = { ...Identity, ...Contact, active: bool = true }

type Person = { name: text(1, 50), age: int(0, 150), city: text = `unknown` }

@e2e

test `Multi-Type Spreads and Custom Validation Messages` {
    let people = read(`data/people.csv`) as Person[] or []
    let mut adults = 0
    for p in people {
        if p.age >= 18 { adults += 1 }
    }
    let raw_signup = `\{"id":42,"email":"ada@prpl.dev"}`
    let decoded = data.parse(raw_signup, `json`) or exit `invalid signup json`
    let acc = decoded as Account or exit `invalid signup account`
    let bad = { id: 0, email: `ada@prpl.dev` } as Account
    let mut err_msg = `ok`
    if bad is ValidationError { err_msg = bad.message }
    let recovered = bad or { id: 1, email: `guest@prpl.dev`, active: false }
    assert(adults == 2 && acc.active && acc.id == 42, `CSV rows and JSON signup validated`)
    assert(err_msg == `id must be between 1 and 9999`, `custom validation message`)
    assert(recovered.id == 1, `safe recovery without crashing`)
    print(`adults={adults} err={err_msg} recovered={recovered.id}`)
}
```

Output:

```text
adults=2 err=id must be between 1 and 9999 recovered=1
```

Verified test: `Multi-Type Spreads and Custom Validation Messages` (`215edb73b7b2`).
