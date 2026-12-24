# Climate controller

## Reproduce the checks

Run `python3 -B tests/hooks/test_climate.py target/debug/prpl -v`.
Four checks passed, including repeated generation, a broken link with query parameters, a damaged packer and the motion sweep.
The two VM memory engines and native C11 passed three tests each in `examples/design_tokens_tui/main.prpl`.
Formatting, spelling, both proofs and the generated palette check passed.

Run `node web/test_climate.mjs target/debug/prpl` against a fresh site.
Chromium replayed the terminal commands and compared text after stripping ANSI codes.
It checked settings, blocked input, cancellation, confirmation, keyboard focus and the announcement text.
It exercised tab and radio arrows, slider bounds, the switch, disclosure, tooltip, menu and native selector.
The loading indicator had no invented percentage. The palette selector exposed partial selection and associated headers.
Both locales fit at 320, 390 and 1440 pixels. Forced colors preserved a visible surface border.
The test checks the accessibility tree and DOM. Listening with a screen reader remains a separate check.

## Data and rendering

The [guide](../../../docs/guides/design-system-and-tui.md) follows one change through both views.
One generator resolves aliases, sRGB channels, spacing, font sizes and durations.
Changing a spacing value and a color alias changed both generated outputs.
Stale output, cycles and missing references failed before recovery.
The browser compared computed colors against PRPL for both themes and contrast settings.
It checked grid wrapping, visible keyboard focus after scrolling and motion preferences.

The source pane shows desktop, mobile and small display snippets.
The browser followed a temperature change into Slint and compared the MCU table with the selected motion samples.
Changing the spring preset changed the table. The blend reports CPU execution and missing GPU readback.
No physical GPU, desktop application, mobile application or display ran in this check.

## Bounds

The previous proof checked a constant maximum. The replacement calls the packer directly.
Z3 verified four packing conditions and one temperature condition.
A mask of 15 instead of 31 produced a counterexample. Restoring 31 passed.
Every channel also matched direct integer rounding at all 256 input values.

The previous spring calculation approximated decay without oscillation.
The replacement samples the unit step response for damping below, at and above one.
The native sweep checked 1064 slider combinations, each with 21 samples and 11 fixed point entries.
All samples stayed between zero and 1.373. Critical and overdamped samples were monotone.
Reduced motion used a linear fade. Disabled motion returned only ones.
These observations cover the sampled interval. They establish no settling deadline.

## Browser and native observations

Chromium checked the IDE command preserved Monaco focus and the performance panel matched the native receipt.
`node web/test_lessons.mjs` checked documentation keyboard order, invalid edits and recovery in both lessons.
The controls use the same generated theme on these pages.
The site builder matched 609 files with zero broken links.

One Chromium run reached the second animation frame after the first result in 196.4 ms.
Forty theme toggles took 33.3 ms at the median and 33.6 ms at the 95th percentile.
Timing includes two animation frame callbacks per toggle. This approximates presentation and excludes physical display latency.
JavaScript heap after forced collection went from 3071288 to 3079608 bytes.
This measurement excludes most native memory. It cannot establish leak freedom.

The [native receipt](../../../benchmarks/design_tokens_receipt.json) covers 100 launches including output capture.
The executable occupied 247600 bytes and averaged 0.466 ms per launch.
The arena reported zero retained bytes after each launch.
This value measures neither peak process memory nor browser performance.

## Packaging after the driver changes

`target/paired.XGsorKh6` holds two optimized compilers with digest `39d4b63d02395a7bd9e3acc846638821b882409a5840b8578f0841bfa3f624f1`.
`target/linux-install.aGB5mY5X` holds matching archives with digest `92ec26b7905945444867d14a8fef64bddea1d3b2753cdcfe129589abb4f673fa`.
The offline installer checked all three tools, VM execution and standalone compilation.
The installed CLI passed station analysis with the separately built archive helper in `target/station-install.pLvqp95v`.
All three tools still identify as alpha.7. Repeat packaging for the final candidate.
