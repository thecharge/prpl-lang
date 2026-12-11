# A unit sticks to its number

`9.81<m/s^2>` is one token. The unit has no space before it.
A number with a unit is always a decimal.

## Recipe

```python
def units_stick_to_numbers(doc):
    from prplvm.lexer import lex

    tok = [t for t in lex("let g = 9.81<m/s^2>") if t.kind == "NUM"][0]
    doc.show("value", tok.val)
    doc.show("unit", tok.unit)
    assert tok.val == 9.81 and tok.unit == {"m": 1, "s": -2}
```

## Output

```console
value: 9.81
unit: {'m': 1, 's': -2}
```

---

Verified by the test `units_stick_to_numbers` in `test_unit.py` (line 18). Tier: unit. It passed with every other test of the VM. Fingerprint: `e4663c5bb31f`.

Back: [Numbers can have underscores](../../01-unit/01-lexer/01-numbers.md) · Next: [Keywords are reserved](../../01-unit/01-lexer/03-keywords.md)
