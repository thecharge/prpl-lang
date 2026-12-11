# Values print the way you write them

Text inside a record has quotes. Decimals always show a point.

## Recipe

```python
def values_print_as_source(doc):
    text = doc.show("record", show(Record(name="Ada", age=36)))
    num = doc.show("float", show(6.0))
    assert text == '{ name: "Ada", age: 36 }' and num == "6.0"
```

## Output

```console
record: { name: "Ada", age: 36 }
float: 6.0
```

---

Verified by the test `values_print_as_source` in `test_unit.py` (line 87). Tier: unit. It passed with every other test of the VM. Fingerprint: `f9370605507a`.

Back: [A field name can be a keyword](../../01-unit/02-parser/06-keyword-fields.md) · Next: [Equal means the same structure](../../01-unit/03-values/02-equal.md)
