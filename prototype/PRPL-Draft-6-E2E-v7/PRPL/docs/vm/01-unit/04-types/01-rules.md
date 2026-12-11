# Type rules, one row each

Each row is a small program. The checker must give exactly the listed error codes, without running anything.

## Recipe

```python
def type_rules_by_example(doc):
    run_rows(doc, ROWS, lambda body: "fn t() {\n" + "\n".join("    " + ln for ln in body.split("\n")) + "\n}\n")
```

## Output

```console
int into int: ok no errors
int into float: ok ['E005']
float into int: ok ['E005']
text into int: ok ['E005']
unit into same unit: ok no errors
plain float into a unit: ok ['E005']
other unit: ok ['E012']
unit math: ok no errors
unit math wrong: ok ['E012']
unit power: ok no errors
unit add: ok ['E012']
unit compare: ok ['E012']
unit equal: ok ['E012']
int plus float: ok ['E010']
int times int: ok no errors
int divide: ok ['E009']
float divide: ok no errors
int power: ok no errors
float power int: ok no errors
int power float: ok ['E010']
modulo: ok no errors
text plus text: ok no errors
text plus int: ok ['E005']
compare text: ok no errors
compare bool: ok ['E005']
equal int text: ok ['E005']
and needs bool: ok ['E005']
or needs bool: ok ['E005']
not needs bool: ok ['E005']
minus needs number: ok ['E005']
if needs bool: ok ['E005']
for test needs bool: ok ['E005']
null into optional: ok no errors
null into int: ok ['E005']
optional math: ok ['E005']
optional into int: ok ['E005']
optional with or: ok no errors
optional field: ok ['E005']
result math: ok ['E006']
result field: ok ['E006']
result into int: ok ['E006']
result unused: ok ['E006']
result with or: ok no errors
or default type: ok ['E005']
or exit: ok no errors
as gives a result: ok ['E006']
as with or: ok no errors
record ok: ok no errors
record wrong field: ok ['E005']
record missing field: ok ['E005']
record unknown field read: ok ['E005']
record spread: ok no errors
field of int: ok ['E005']
value args same: ok no errors
value args differ: ok ['E005']
enum choice: ok no errors
enum payload: ok ['E005']
enum unknown choice: ok ['E005']
enum into other: ok ['E005']
list ok: ok no errors
list mixed: ok ['E005']
list int float: ok ['E010']
list into wrong: ok ['E005']
index by text: ok ['E005']
slice by float: ok ['E005']
index gives elem: ok no errors
slice gives list: ok no errors
text index: ok no errors
call arity: ok ['E005']
call not a function: ok ['E005']
generic binds: ok no errors
generic wrong: ok ['E005']
map lambda: ok no errors
map lambda wrong: ok ['E005']
filter needs bool: ok ['E005']
take needs int: ok ['E005']
first gives optional: ok ['E005']
sum of ints: ok no errors
div needs ints: ok ['E005']
sqrt needs float: ok ['E010']
range needs ints: ok ['E005']
assert needs bool: ok ['E005']
env gives optional: ok ['E005']
read gives a result: ok ['E006']
as passes an error on: ok no errors
as result unchecked: ok ['E006']
write unchecked: ok ['E006']
loop as value: ok no errors
loop as value wrong: ok ['E005']
loop walks a result: ok ['E006']
loop walks an optional: ok ['E005']
any outside a test: ok ['E005']
mock needs a body: ok ['E005']
mock status is int: ok ['E005']
run options are typed: ok ['E005']
run gives typed fields: ok ['E005']
run fields ok: ok no errors
unknown testing member: ok ['E002']
destructure gives field types: ok ['E005']
destructure unknown field: ok ['E005']
list destructure: ok no errors
list destructure wrong: ok ['E005']
generic list result: ok ['E005']
generic optional: ok ['E005']
lambda returns a type: ok ['E005']
lambda input typed: ok ['E005']
compound assign: ok ['E010']
assign wrong type: ok ['E005']
field assign wrong: ok ['E005']
mem.limit gives a result: ok ['E006']
mem.limit with or: ok no errors
mem.limit bytes are int: ok ['E005']
mem.limit result type: ok ['E005']
memory error payload: ok no errors
memory error unknown choice: ok ['E005']
memory error message: ok no errors
only ValidationError has a path: ok ['E005']
array literal fits its shape: ok no errors
array literal of a wrong shape: ok ['E005']
array of a wrong element type: ok ['E005']
array math with a number: ok no errors
array math with a wrong number type: ok ['E010']
array shapes conflict: ok ['E005']
a row broadcasts: ok no errors
size 1 broadcasts: ok no errors
broadcast result shape: ok ['E005']
unknown size is checked later: ok no errors
array units: ok ['E012']
one element: ok no errors
a row by slice: ok no errors
a column by slice: ok no errors
a column of a wrong size: ok ['E005']
too many positions: ok ['E005']
position outside an axis: ok ['E005']
matmul result shape: ok no errors
matmul shapes do not fit: ok ['E005']
matmul needs matrices: ok ['E005']
let mut list can grow: ok no errors
let list keeps its size: ok ['E005']
record rest has the other fields: ok no errors
record rest has no taken field: ok ['E005']
typed board: ok no errors
board needs its value type: ok ['E047']
board value type is checked: ok ['E005']
board get is optional: ok ['E005']
board get with a default: ok no errors
board needs a handle: ok ['E005']
boards of other types differ: ok ['E005']
ring of records: ok no errors
ring needs its value type: ok ['E047']
ring of text cannot be: ok ['E048']
ring of unsized lists cannot be: ok ['E048']
ring of sized arrays: ok no errors
ring push type: ok ['E005']
ring pop is optional: ok ['E005']
ring items: ok no errors
ring is not a board: ok ['E005']
env gives an optional: ok ['E005']
env name is checked: ok ['E005']
map result type: ok ['E005']
len of an optional list: ok no errors
sum of an optional list: ok ['E005']
sum of several values: ok no errors
sum of several values has their type: ok ['E005']
an int power stays int: ok no errors
a float power: ok no errors
generic std call without a declared type: ok ['E005']
```

---

Verified by the test `type_rules_by_example` in `test_typecheck.py` (line 301). Tier: unit. It passed with every other test of the VM. Fingerprint: `adb8f3c6f23f`.

Back: [Quantities compare value and unit](../../01-unit/03-values/04-quantities.md) · Next: [Narrowing, returns, generics, and overloads](../../01-unit/04-types/02-narrowing.md)
