# Validate a CSV field

Use the first row for field names. Declare the expected field types in a PRPL record.
Edit the count and select Run. Reset restores the sample data.

```csv
station,count,online
North,42,true
```

Run this program beside `readings.csv`.

```prpl
use "std/data"
type Reading = { station: text, count: int, online: bool }

let contents = read("readings.csv") or exit "cannot read readings.csv"
let document = data.parse(contents, "csv") or exit "cannot parse readings"
let checked = document as Reading[]
if checked is ValidationError { exit "{checked.path}: {checked.message}" }
let rows = checked or exit "invalid reading"
let row = rows[0]
let { station, count, online } = row
let name: text = station
let total: int = count
let active: bool = online
print("{name}: {total}, online={active}")

@integration
test "reject a count that contains text" {
    let bad = data.parse("station,count,online\nNorth,bad,true\n", "csv") or exit "cannot parse row"
    let result = bad as Reading[]
    assert(result is ValidationError, "reject invalid count with a validation error")
    if result is ValidationError { assert(result.path == "[0].count", "locate the rejected field") }
}
```

The valid row prints this line.

```text
North: 42, online=true
```

Try a word in the count field.

```csv
station,count,online
North,bad,true
```

The program reports the first row and the field that failed validation.

```text
[0].count: expected int
```

[Edit the full program in the IDE](../ide/index.html#project=csv_rows).

## Explore a typed row

Add a line after the last assignment. Type `row.` to see `station`, `count`, and `online`.
Hover over their uses to see `text`, `int`, and `bool`, respectively.
Type `station.upp` to find `upper`. Remove the unfinished line before continuing.

Rename `station` to `city` in the record. Type `row.` again and check that `city` replaces `station`.
Correct the remaining references. Type `city.upp` to find the same method. Undo the changes.

Open the AST panel. Change the first field in the destructuring assignment to `station: label`.
The binding changes to `label`. Its span gives the starting byte and the first byte after the name.
Use `label` in the next assignment. Type `label.upp` to check the text method again.
Undo the edits and check that the original binding returns.
