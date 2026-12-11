# Equal means the same structure

Two records are equal when every field is equal. Lists must also have the same order.

## Recipe

```python
def equal_compares_structure(doc):
    same = doc.show("same records", equal(Record(a=1, b=[1, 2]), Record(a=1, b=[1, 2])))
    order = doc.show("lists in another order", equal([1, 2], [2, 1]))
    assert same is True and order is False
```

## Output

```console
same records: True
lists in another order: False
```

---

Verified by the test `equal_compares_structure` in `test_unit.py` (line 96). Tier: unit. It passed with every other test of the VM. Fingerprint: `44bfa57e02f7`.

Back: [Values print the way you write them](../../01-unit/03-values/01-show.md) · Next: [Sized numbers keep their type](../../01-unit/03-values/03-sized.md)
