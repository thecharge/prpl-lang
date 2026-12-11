# Narrowing, returns, generics, and overloads

A check with `is` changes what a name can be in the code after it. Returns and generic bodies are checked too.

## Recipe

```python
def narrowing_and_functions(doc):
    run_rows(doc, NARROW, lambda body: body + "\n")
```

## Output

```console
text | null is optional: ok ['E005']
rest inputs take the element type: ok ['E005']
rest inputs of the right type: ok no errors
generic type args per use: ok ['E005']
generic type args match: ok no errors
union after is: ok no errors
union rest is not int: ok ['E005']
union inside is: ok no errors
else-if chain leaves: ok no errors
generator may not return a value: ok no errors
void function returns nothing: ok ['E005']
null check then use: ok no errors
no null check: ok ['E005']
null check without leaving: ok ['E005']
else branch is not null: ok no errors
error check then use: ok no errors
every choice handled: ok no errors
one choice handled: ok ['E006']
variant binds payload: ok no errors
variant payload type: ok ['E005']
return in a result function: ok no errors
return of a wrong type: ok ['E005']
or return passes the error: ok no errors
generator yields its type: ok no errors
generator yields a wrong type: ok ['E005']
generic body per use: ok ['E005']
overload picks a version: ok no errors
overload with no version: ok ['E005']
value-parameter generic: ok ['E005']
```

---

Verified by the test `narrowing_and_functions` in `test_typecheck.py` (line 308). Tier: unit. It passed with every other test of the VM. Fingerprint: `84f8cf2ea8d1`.

Back: [Type rules, one row each](../../01-unit/04-types/01-rules.md) · Next: [Messages name both types](../../01-unit/04-types/03-messages.md)
