# Quantities compare value and unit

Two quantities are equal only when the number and the unit are both the same.

## Recipe

```python
def quantities_compare_value_and_unit(doc):
    from prplvm.values import Quantity

    same = doc.show("1 m and 1 m", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"m": 1})]))
    other = doc.show("1 m and 1 s", equal([Quantity(1.0, {"m": 1})], [Quantity(1.0, {"s": 1})]))
    assert same is True and other is False
```

## Output

```console
1 m and 1 m: True
1 m and 1 s: False
```

---

Verified by the test `quantities_compare_value_and_unit` in `test_unit.py` (line 154). Tier: unit. It passed with every other test of the VM. Fingerprint: `c047330fd213`.

Back: [Sized numbers keep their type](../../01-unit/03-values/03-sized.md) · Next: [Type rules, one row each](../../01-unit/04-types/01-rules.md)
