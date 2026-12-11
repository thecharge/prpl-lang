# PRPL Language

> Intuition follows form. Form follows function.

PRPL is a strictly typed, zero-GC compiled systems language under the MIT license.
Every example below comes from a passing native E2E test.

## Quick Start

```bash
cargo build -p prpl-cli
./target/debug/prpl run prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl
./target/debug/prpl build prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl -o /tmp/adults
./target/debug/prpl test docs/readme_doc_test.prpl
./target/debug/prpl doc --readme --check
```

## Verified Native Math and Functions
PRPL compiles typed functions directly to native machine code through strict ISO C11.
Whole-number math checks overflow on every step.

```prpl
test "compiled native functions" {
    let mut total = 0
    for i in 1..5 {
        total += double(i)
    }
    assert(total == 20, "sum of doubles is 20")
    print("total = {total}")
}
```

Output:

```text
total = 20
```

Verified native test: `compiled native functions` (fingerprint `1c33304c8f3c`).

## Verified CSV Validation at Native Speed
Types validate outside data in one pass with limits and defaults.

```prpl
test "native csv validation matches oracle" {
    let people = read("../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/data/people.csv") as Person[] or exit "Cannot read people.csv"
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
            print("{p.name} from {p.city} is an adult")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("{adults} adults out of {len(people)} people")
}
```

Output:

```text
Ada from London is an adult
Chen from Taipei is an adult
2 adults out of 4 people
```

Verified native test: `native csv validation matches oracle` (fingerprint `d59fbe304d78`).

## Standards and Guides

- Coding guidelines: `docs/guidelines/CODING_GUIDELINES.md`
- STRIDE threat model: `docs/guidelines/THREAT_MODEL.md`
- Local setup guide: `docs/dev/LOCAL_SETUP.md`
- Local workflow guide: `docs/dev/WORKFLOW.md`
- OpenSpec v1.0 blueprint: `openspec/changes/deliver-compiled-prpl/design.md`
