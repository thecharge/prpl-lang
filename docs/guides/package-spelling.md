# Configure package spelling

Put project spelling rules in `pkg.toml`.

```toml
[spell]
extra_words = ["qubit"]
ignore = ["mux"]
forbidden_words = ["GPU"]
dictionary_file = "words.txt"
exclude_paths = ["generated/**"]
```

List accepted terms in the dictionary, one per line.
The example uses this `words.txt` file.

```text
# Accepted project terms
flux
```

The editor updates open documents when you save the dictionary.

The following source contains a typo.

```prpl
// prpl-spell:ignore lut
// 🌍 Check qubit performace.
// Read the flux from the lut and mux.
```

The editor reports this warning.

```text
W010: possible spelling error 'performace' in comment: Word 'performace' at line 2 column 21 looks misspelled. (Replace 'performace' with 'performance'.)
```

Run `prpl spell --fix src/main.prpl` to apply the correction.

```prpl
// prpl-spell:ignore lut
// 🌍 Check qubit performance.
// Read the flux from the lut and mux.
```

Run `prpl spell --check src/main.prpl` again.

```text
Spell check passed: 0 issue(s) across 1 file(s).
```
