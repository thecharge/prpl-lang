# Sized numbers keep their type

A `u8` value remembers that it is a `u8`. A copy keeps the same type.

## Recipe

```python
def sized_ints_keep_their_type(doc):
    import copy

    v = SInt(200, "u8")
    doc.show("type", v.ty)
    doc.show("copy type", copy.deepcopy(v).ty)
    assert copy.deepcopy(v).ty == "u8"
```

## Output

```console
type: u8
copy type: u8
```

---

Verified by the test `sized_ints_keep_their_type` in `test_unit.py` (line 105). Tier: unit. It passed with every other test of the VM. Fingerprint: `e7d5bddb7a0f`.

Back: [Equal means the same structure](../../01-unit/03-values/02-equal.md) · Next: [Quantities compare value and unit](../../01-unit/03-values/04-quantities.md)
