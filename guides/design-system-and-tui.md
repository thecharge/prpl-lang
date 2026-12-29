# Build a thermostat with two views

Open the [climate controller](../design-system.html). Raise the temperature to 22 °C.
The slider moves and the terminal bar grows by one block.
Both views get the new temperature from [the PRPL program](../examples/design_tokens_tui/main.prpl).

## Cancel a reset

1. Focus **Control** and press the right arrow to open **Settings**.
2. Enable **Eco mode** with Space. Move to **Heat** with the arrow keys.
3. Enter `31` and press Enter. The field keeps focus and explains the valid range.
4. Enter `22` and press Enter. Open **Reset** and press Escape.
5. Check that the terminal still shows 22 °C on **Control**. Settings retains Eco and Heat.
6. Open **Reset** again. Choose **Confirm reset** to return to 21 °C, Auto and Eco off.

The example changes only its own state. It has no connection to a heating system.

## Replay the same choices

Run these commands from the PRPL checkout. Each invocation starts at 21 °C and prints the final frame.

```bash
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset cancel control
prpl run --vm examples/design_tokens_tui/main.prpl -- --terminal + settings eco heat reset confirm
```

The first frame shows `22 °C`, a filled circle and `heat`. The second shows `21 °C`, an empty circle and `auto`.
Omit the last word to inspect the preceding screen.

Follow `action` in the program. It turns a key such as `+` into the intent `Intent.Increment`.
The function `climate_step` applies that change and clamps the temperature.
During reset it accepts only cancellation or confirmation.
The browser passes each action to the same program in WebAssembly and updates existing controls to preserve focus.

## Try another theme

Choose **Light theme** and then **More contrast**. The text changes to black in both views.
Choose **Български** to check how longer labels fit. Change **Motion** to **Off** to skip movement.

The [token source](../examples/design_tokens_tui/brand.tokens.json) defines colors, sizes, spacing and durations.
A role connects a purpose to a color. For example, `role.accent.dark` points to `color.accent.dark`.
Edit that reference to `{color.blue.dark}` to try the blue accent.
Run the generator again after restoring your choice.

```bash
python3 scripts/design_tokens.py --write
python3 scripts/design_tokens.py
```

The first command updates the PRPL palette and editor stylesheet.
The second checks for stale output. The site builder reads the same roles for documentation and benchmarks.

## Read the source previews

Choose **Desktop** under **Source previews**. Move the slider and find the new value in `target-c`.
The mobile samples use the selected surface color. The MCU snippet packs red, green and blue into 5, 6 and 5 bits.
The motion table stores every second sample as an integer. Divide a value by 16384 to recover its approximate position.

The desktop, mobile and MCU snippets have no running target here.
The color blend uses the CPU. The page has no GPU readback for this calculation.

## Check the limits

```bash
prpl test examples/design_tokens_tui/main.prpl
prpl prove examples/design_tokens_tui/main.prpl
python3 examples/design_tokens_tui/bench_design_system.py
```

The tests compare each channel with integer rounding.
Z3 checks the packed range and all three extracted channels for every 8-bit RGB input.
It also checks the temperature clamp for inputs from −50 to 120 °C.

The graph shows 21 positions over the selected duration. Full motion uses a unit mass starting at rest.
A lightly damped spring can travel beyond the target and still be moving at the last sample.
Reduced motion changes opacity in place. Off shows the final state immediately.

The [benchmark](../benchmarks.html?suite=design_tokens_tui) times native process startup, terminal output and source generation together.
It measures 100 launches. Browser rendering and physical display updates need separate measurements.
