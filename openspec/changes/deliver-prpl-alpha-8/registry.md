# Offline identifiers and validation

## Registry checks for §8.1–9

The earlier syntax table named 17 operations. The compiler supplied 11 and the intersection contained ten.
The missing names were `language_tag`, `bic`, `ulid`, `cidr`, `mac_addr`, `hostname` and `mime_type`.
The table omitted `uuid_v4`. Keep unverified operations out of the public reference until their recovery cases pass.

### Inputs and replacement

Use [CLDR 49](https://cldr.unicode.org/downloads/cldr-49) data only.
The generator reads the following version 49.0.0 npm archives as named files without unpacking them onto disk.

| File | Download | SHA-256 |
| --- | --- | --- |
| `cldr-core.tgz` | [Mappings and currency periods](https://registry.npmjs.org/cldr-core/-/cldr-core-49.0.0.tgz) | `085b1c7d83f00692505c79d575c21eea89534466eb3e70b455688851a45c87bc` |
| `cldr-localenames-full.tgz` | [English territory names](https://registry.npmjs.org/cldr-localenames-full/-/cldr-localenames-full-49.0.0.tgz) | `d00bafb534848f142b3645d6046be81a1094fb00e809cd2c519f5e031198ba11` |
| `cldr-numbers-full.tgz` | [English currency names](https://registry.npmjs.org/cldr-numbers-full/-/cldr-numbers-full-49.0.0.tgz) | `753da9481ac5c0d0566a23ab89c3945d7e4cb1dae6f6d5a87c0329a8640e7593` |

The [Unicode license](https://www.unicode.org/license.txt) permits redistribution of data with its notice.
Preserve the complete upstream notice under `crates/prpl-stdlib/src/iso/UNICODE-LICENSE`, with generated C, distribution archives and the site.
The technical standard itself stays outside the inputs.
The archive scripts check for a matching notice. Verify the actual archives again at §39.

Review each new release, its license, npm integrity, changed memberships, minor units, names and historical dates before updating pins.
Keep the filters and exceptions in `scripts/generate_iso_registry.py` separate from CLDR display rounding.
Run `python3 scripts/generate_iso_registry.py ARCHIVES --write`, inspect every change and update the independent hashes in the Rust tests.
Repeat without `--write` for byte comparison. The compiler build needs no download.
Appending a byte to each input separately caused three rejections. Recovery reproduced all four output digests.

Country identifiers matched the 249 entries in the local iso-codes 3166-1 file, including padded numeric identifiers.
The 178 currency identifiers and precision values matched [SIX list one](https://www.six-group.com/en/products-services/financial-information/market-reference-data/data-standards.html) dated 2026-09-17.
The comparison file had SHA-256 `33139b438657d1cee116ba737807ea71d19d6de4b90f799a09c56f0cc6a1b0ff`.
These two comparison datasets are excluded from distribution.

| Generated content | SHA-256 |
| --- | --- |
| Countries | `7e78d2a6eda1180265d436b1cce6768f90caab1dde6afa10f4d971bf3b4d04b2` |
| Currencies | `77631dd07fba089524b5c344406ba9c535a4d67f595b31759bf698a7f787e5a0` |
| 464 periods | `83ca2c21289b2b7ba5e3f5cb10923df9d9697b7f04d695c34697b5bef1c1e113` |
| Notice | `65eb33419e22a297550a811b5b535f5e532f9a7e0114b516c0ea18afd53c3804` |

### Executed cases

Five Rust tests across `prpl-stdlib` and `prpl-lsp` checked snapshots, lookups, history, missing precision and alias completions.
Three tests in `tests/hooks/test_iso_registry.py` compared all rows on VM, C11 and optimized C11 with caching disabled.
The checker rejects unknown qualified codes, wrong argument counts, invalid fields and unhandled errors.
The constants lower to text. First-class nominal type annotations remain separate from this projection syntax.

The published `tests/language/modules/iso.prpl` passed the seven-test builtin reference suite.
Chromium rejected an unknown constant and replayed the example through `web/test_iso_registry.mjs`.
The exercise distinguishes zero precision from absent precision. It shows the last BGN date alongside the current EUR lookup.
Panama returned both PAB and USD. Legacy format checks still accept ZZ and ZZZ.
Strict lookups reject both and then recover.

### Invoice regression

The existing invoice test accepted a malformed IBAN. The file reader also ran in the wrong test tier.
Explicit error handling now rejects invalid email, IBAN, unassigned currency and lowercase rate keys.
Two fixture tests passed on both VM memory backends and native C11.
The example previously exited silently when file settings were empty. Both engines now print the four-invoice total `29381.318534244553`.

One optimized local run settled 10,000 repeated invoices in 66.88 ms.
The Python Decimal result matched `73453296.335611382500`. Both sides of the demonstration ledger use the same settlement amount.
These checks leave the independent public dataset and scale requirements open.

## Structured validation and replay for §8.10–20

The compiler catalog now supplies 32 operations. Both ISO fixtures together call every member.
The [structured cases](../../../tests/language/iso_parts.prpl) reject malformed input, then recover with valid values.
The CLI checks run both fixtures with caching disabled. VM, native C11, optimized C11, LLVM and Chromium matched expected output.
The C11 cases also ran under address and undefined behavior sanitizers.
Physical embedded execution remains unverified. The generated support table leaves that cell blank.

The phone check recognizes 206 geographic prefixes. It deliberately omits global service numbers and subscriber verification.
The ranges matched the geographic prefixes in [libphonenumber metadata](https://github.com/google/libphonenumber/blob/master/resources/PhoneNumberMetadata.xml).
The independent comparison input had SHA-256 `b6fc0945c4e1bf7c95e79ff3086c4a853bb5cd52d167283bdd9c5a18b82f82dd`.
Keep that file outside distribution. Shared prefixes cannot identify a unique country.

The IBAN check verifies an assigned country and Mod-97, then exposes the basic account number after four characters.
The [BIC layout](https://www.swift.com/standards/data-standards/bic-business-identifier-code) uses four institution characters, two country letters, two location characters and an optional three-character branch.
Neither establishes bank membership or validates every local account rule. The invoice fixture rejects an unassigned BIC country.
Email preserves the local part. UUID parsing checks [versions 1 through 8 and variant 10](https://www.rfc-editor.org/rfc/rfc9562.html).

HTTP address parsing keeps query and fragment boundaries. IP tests compare bytes against Python ipaddress, including IPv4 suffixes.
The [version checks](https://semver.org/spec/v2.0.0.html) cover 33 precedence comparisons, including numeric prereleases, long components and ignored build metadata.
Strict checks coexist with the original normalizers. The syntax table describes the limited format profiles.

The eight builtin reference tests include a missing C11 operation and a stale compiler diagnostic.
Restoring the operation and valid catalog entries recovered generation. The guide now draws its three diagnostic summaries from prpl-diag.
The [compatibility replay](../../../scripts/verify_alpha7_stderr.py) uses the pinned archive and original source tree.
All 59 diagnostic lookups and both catalog formats matched. The replay covered 167 original commands and three original ISO executions.
The first run revealed duplicated E005 for plain integer returns. Sharing that factory fixed it while preserving refined return diagnostics.
After replacing temporary path prefixes, 168 commands matched status and stderr exactly.
One formerly invalid import alias now succeeds. The telemetry case validates changing identifiers and timestamps and compares remaining fields.
The current VM suite passed 167 cases. All 127 paired VM and C11 comparisons passed.
Of those, 116 were identical. The existing contracts cover eight fault renderings, two scheduler traces and one telemetry case.
