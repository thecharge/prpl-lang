# Drawing data with std/plot

The baseline rejected the figure import with E002. Use the independent [plot cases](cases.md) for all operations.
Each call below returns a new scene record unless a different result appears.
Keep panel indices in row order, series in drawing order and source data in binary64.
Store labels and units as text. Use six hexadecimal digits after # for opaque RGB.
Initial domains cover zero through one. Set limits explicitly for other ranges. Expand a singleton by five percent or at least one.
Restrict the canvas to 4096 pixels per side, 64 panels, 1024 layers and 1048576 data entries.
Validate record contents at consumption. Allocate linearly in retained data and output size, including a pixel buffer for PNG.
Support hosted VM, native C, optimized native, LLVM and browser execution.
Reject MCU and GPU entry points. Headless output requires no installed renderer.
The viewer returns HTML for a browser. It opens no external process.

* `figure(width: float, height: float, dpi: int, background: text): record` Convert inches to pixels at the requested resolution. Supply a background such as #ffffff.
* `subplots(scene: record, rows: int, columns: int): record` Divide a blank canvas into panels in row order.
* `axes(scene: record, index: int): record` Select a panel by zero-based position. Subsequent marks use its viewport.
* `axis(scene: record, mode: text): record` Choose equal for square data units or auto for independent scales.
* `xlim(scene: record, start: float, end: float): record` Set the x domain. Reverse limits to flip it. A constant expands symmetrically.
* `xticks(scene: record, positions: float[], labels: text[]): record` Give one label for each x tick in display order.
* `xlabel(scene: record, label: text): record` Name the x axis and include its units.
* `ylim(scene: record, start: float, end: float): record` Set the y domain. Reverse limits to flip it. A constant expands symmetrically.
* `yticks(scene: record, positions: float[], labels: text[]): record` Give one label for each y tick in display order.
* `ylabel(scene: record, label: text): record` Name the y axis and include its units.
* `title(scene: record, label: text): record` Give the current panel a heading and accessible name.
* `text(scene: record, x: float, y: float, label: text): record` Center a note at a data coordinate.
* `legend(scene: record): record` List named series in drawing order.
* `tight_layout(scene: record): record` Reserve margins for adjacent panel labels.
* `plot(scene: record, x: float[], y: float?[], name: text, color: text): record` Connect samples in order. A null value breaks the line.
* `scatter(scene: record, x: float[], y: float[], name: text, colors: text[]): record` Color each point individually.
* `bar(scene: record, x: float[], y: float[], name: text, color: text): record` Draw bars from zero to signed heights.
* `hist(scene: record, samples: float[], edges: float[], name: text, color: text): record` Count samples between consecutive edges. Include the last endpoint.
* `boxplot(scene: record, samples: float[], name: text, color: text): record` Show linear quartiles and points beyond the 1.5 IQR fences.
* `imshow(scene: record, grid: float[][], low: float, high: float): record` Paint a rectangular grid from its top row down.
* `contour(scene: record, grid: float[][], level: float, name: text, color: text): record` Trace one level through a rectangular grid with linear edge interpolation.
* `errorbar(scene: record, x: float[], y: float[], error: float[], name: text, color: text): record` Draw symmetric vertical errors. Supply a nonnegative amount per point.
* `fill_between(scene: record, x: float[], lower: float?[], upper: float?[], name: text, color: text): record` Fill consecutive valid intervals. A missing bound starts a gap.
* `scatter_matrix(scene: record, table: record, names: text[]): record` Compare numeric columns in the requested order. Skip missing pairs.
* `linear_scale(value: float, low: float, high: float, start: float, end: float, inverse: bool): float` Map between data and screen coordinates linearly. Pass true to invert.
* `log_scale(value: float, low: float, high: float, start: float, end: float, inverse: bool): float` Map between data and screen coordinates using positive logarithmic domains. Pass true to invert.
* `colorbar(scene: record): record` Label the image color scale at both endpoints.
* `save_svg(scene: record): text` Return a standalone accessible vector drawing as text.
* `save_png(scene: record): int[]` Return a lossless RGBA image as PNG bytes.
* `show(scene: record): text` Prepare an interactive HTML viewer with a keyboard control and data table.

## Figure and SVG checks

The initial import failed with E002. The first chart also rejected a gap between two numbers with E005.
The list checker now retains optional elements in either order. The argument tests reject mixed types and nonnullable assignments.
The implementation spans the plot catalog, checker, PIR, VM and C runtime. Prerequisites were §22 and §23.
Run `python3 -B tests/hooks/test_plot.py target/debug/prpl -v` and `python3 -B tests/hooks/test_science_providers.py target/debug/prpl -v`.
Use the browser bundle built from the same sources. Replay the [program](../../../tests/language/plot.prpl) from a temporary project.

* 25.1–7 preserved the scene and selected panel three without changing the original.
  The two-inch canvas was 200 by 100 pixels. Four clips began at (0,0), (100,0), (0,50) and (100,50).
  Chromium decoded the equal-aspect line and measured red coverage from pixel 50 through 149.
  The reversed x axis mapped two to zero. A constant four mapped to the vertical center.
* 25.8–15 retained A, C, едно, две and both units. The heading appeared once.
  The escaped annotation landed at (20,70). The keys followed red A and blue B.
  Chromium measured nine labels within a 1000 by 400 drawing. No bounding boxes overlapped.
* 25.16–18, 25.23 and 25.29 preserved both disconnected line segments and four original samples.
  Two points retained their colors. Negative and positive bars met at row 50 from opposite sides.
  Error endpoints measured 80 and 60 pixels. A negative error failed before rendering.
* 25.26–27 mapped three to 30 and back. The three decades landed at 0, 50 and 100.
  Invalid span and logarithm arguments failed with F009.

All five plot tests passed. VM, C, optimized C and LLVM agreed byte for byte.
Each rejected 25 programs before running the repaired example. Chromium and GCC with ASan and UBSan passed independent checks.
The MCU and GPU cases returned E015 and E022. The next valid kernel checked successfully.
All three provider tests passed. The Linux C binary had no dynamic dependencies. LLVM used libc and libm.
Eight generated reference tests passed. The site had zero broken links. Compatibility replay matched 170 commands.

| First run | SHA-256 |
| --- | --- |
| CLI | `7d0f32a78535d089d91a503ea206cfead3c0d2bef09bb6c3014851bda7b08c6f` |
| plot.prpl | `4e387b9fc677360f0e584c1b1b0176347e240f654d06566e5f98e13bfadfedab` |
| plot.json | `389f74688e7ee9361e845d506269007339a92d3d7b28686803ba559a5192c443` |
| modules/plot.prpl | `4f7d1c1624d0bc8eb0b486a24db7e416c671bef7423248d94bc579acd8621e5e` |

## Remaining mark contracts

Use the supplied domain for histogram edges and counts. Place each box at the horizontal center.
Treat grid row zero as the top edge. Map the grid extent onto the viewport.
Use blue at the lower image endpoint and red at the upper one. Clamp outside samples.
Draw a contour for each edge straddling the requested level. Break a saddle tie along the first diagonal.
Commit one polygon per contiguous band of at least two valid sample pairs.

Use a blank canvas for a scatter matrix. Select one through eight numeric columns with at least one valid pair per panel.
Use requested names as horizontal and vertical units. Compute limits separately per column before dropping incomplete pairs.
Reject integers that cannot be represented exactly in binary64.

Return a standalone document from show. Use a single native dialog and responsive SVG with its original view box.
Keep a table of source data, including missing readings. Page long tables in groups of 100 rows.
User labels enter the document as escaped text. Provide no event handlers from those labels.

## Statistical marks and browser replay

The same plot commands passed for 25.19–22, 25.24–25, 25.28 and 25.31–32 with the new marks and viewer.
Run `python3 -B tests/hooks/test_module_aliases.py target/debug/prpl -v` for the import regression.
An earlier combined rejection replay exited with signal 15 twice. Splitting it by engine kept every input and assertion.
All eight plot tests passed separately with the CLI below. Each host and Chromium rejected 36 cases before valid execution.

* The histogram returned counts 1 and 2. The box covered quartiles 1 to 3 with whiskers 0 and 3.
  Exactly one outlier had value 100. Two polygons covered disjoint intervals with no connection across the missing sample.
* The two image rows started at 0 and 50 pixels. The scale matched blue at one and red at nine.
  The vertical contour crossed both edges at 50. Both diagonal choices passed, including a tie and a stronger second diagonal.
* Matrix labels followed b and a across four panels. Pairwise omission preserved three a samples and two complete pairs.
  Initially the C emitter interpreted df.read_csv as a method of a local variable called frame.
  Preserve the resolved receiver span in the checker and lower the qualified path at a collision.
  Seven alias tests passed, including independent access to frame.width and rejection of df.width.
* Chromium opened one dialog by keyboard and restored focus after Escape.
  The displayed width shrank at 390 pixels. The original 700 by 300 view box survived.
  All six centers matched table data and units. The seventh row preserved the missing reading.
  The browser ran its own program and loaded each of the four hosted exports.
  The manual preview led to tick guides, stronger lines and axis names in the table header.
* The native renderer is included only with its imported module in selective builds.
  Eight reference tests, 170 compatibility commands and 56 editor signatures passed.
  The full frame replay also passed 20 tests on the earlier Parquet build.

| Replay | SHA-256 |
| --- | --- |
| CLI | `dcf8ba08a01f39797979d6f0d076f60441c864af24ec46bf065a1abbaccf4de8` |
| plot.prpl | `457584b6a6a06718bb7c1ca7b6c5354bc24955dbfad88863e6f3f813393d1279` |
| plot.json | `a11f06898797bb577de868faf19110266638f75822ce4207bd13ae265b83d95b` |
| plot_view.prpl | `aba142da819f47b2b27264e76659f82446d76f6a3e1563d75fdcad31ee809ab1` |
| modules/plot.prpl | `f9dd9234c50d9ce88896d18639ffda86b9c596d1eb6796b84870831028c4f12f` |

## Raster contract for 25.30

Use the same panel and mark calculations as SVG. Draw solid pixel centers without antialiasing.
Clip to each data window before scanning a line or shape. Preserve label rotation with a small built-in bitmap alphabet.
Cover ASCII and Bulgarian letters. Draw a replacement box for other glyphs. Prefer SVG for full system typography.
Use [PNG](https://www.w3.org/TR/png-3/) RGBA8 without interlacing. Use an unfiltered row and fixed [DEFLATE](https://www.rfc-editor.org/rfc/rfc1951) codes.
Repeat matching pixels within a row. Include the [zlib checksum](https://www.rfc-editor.org/rfc/rfc1950) and each PNG chunk checksum.
Reject canvases above 4194304 pixels and encoded output above 4194304 bytes before expanding the integer list.
Compare decoded solid regions exactly with Pillow. Check identical PNG bytes on all five hosted execution paths.
Reject excessive work before scanning over 67108864 pixel candidates. Recheck a valid export after rejection.

## Lossless export results for 25.30 and 25.33

The eight tests above passed in four groups with Pillow 10.2.0 as the independent decoder.
Run the four repair tests separately from the other tests. Each host and Chromium rejected 39 invalid cases.
The new refusals cover a nine-megapixel image, missing color data and 21 overlapping bars on a 2048-square canvas.
The last case stays within the pixel cap and exhausts the drawing budget.

Each engine produced the same twelve byte streams. Pillow verified chunk checksums and decompressed all twelve images.
All solid regions matched exactly. The clipped red segment occupied columns 50 through 149.
The band left column 30 empty. The heat map contained four uniform 72 by 50 regions.
The matrix preserved four panels. The vertical contour occupied one column of 100 pixels.

The sanitized native run passed the same pixel checks. Three provider tests passed.
The native C executable had no dynamic dependencies. The LLVM executable listed libc and libm.
Neither exporter launches a browser or Python. The interactive page remains a separate return value from show.

| Input | SHA-256 |
| --- | --- |
| CLI | `a41181c2643534fd58aa233826c6325a3fe7ad311b356a1a533bb91c7b515954` |
| plot.prpl | `8b777274caf5d4bd2e622ed0154e049c4fd3c610c15406de02a996d3f83df8f8` |
| plot.json | `6c91fd693531502dcd038ca6e5a56c6ea9efe1e0bd7cc372f0ad0c4b964abcbf` |
| modules/plot.prpl | `e2aadef9f426df744c35635af2738375f0032e325190e480476c39c9fef76b73` |
