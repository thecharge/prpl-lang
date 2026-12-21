# Hopf Loom

Start the local site with `./scripts/dev_pages.sh`. Open **Hopf Loom** under **Examples & Patterns**.
Select **Isolate two**, then **Split**. The orange and blue rings separate.
Return to **Bloom** and try **4D orbit**. Turn on **Play** if you prefer reduced motion.

## Run the same kernel locally

Use the repository root and a PRPL compiler from this checkout.

```sh
prpl run --vm examples/hopf_loom/main.prpl -- 48 5 80 0
prpl run examples/hopf_loom/main.prpl -- 48 5 80 500
prpl test --vm examples/hopf_loom/main.prpl
prpl test examples/hopf_loom/main.prpl
prpl prove examples/hopf_loom/main.prpl
```

The four integers set the ring count, wave count, wave depth and separation.
Depth and separation use hundredths of a model unit.
Without arguments the program uses 48 rings, five waves, depth 80 and zero separation.

PRPL generates two perpendicular axes and a center for each circle.
The path generator returns 128 points per ring. The renderer joins the last point to the first.
PRPL checks every pair using the continuous circles. This avoids counting crossings in a flat picture.
The test counts a link when one intersection lies inside the disk and the other lies outside.
Near contact and tangency, the program marks the result uncertain.

All 1,128 pairs link in the initial design. Splitting the design leaves two groups of 24 and 552 links.
The bounded index proof covers the ring limit. It does not prove floating point accuracy or physical clearance.
Run `python3 -B scripts/verify_loom.py target/release/prpl` to check five designs against an independent polygon calculation.

## Export editable solids

```sh
prpl build --optimize examples/hopf_loom/main.prpl -o /tmp/loom-kernel
/tmp/loom-kernel --cad > /tmp/hopf-loom.json
solidcraft-cli run /tmp/hopf-loom.json --save /tmp/bloom.solidcraft --out /tmp/bloom.step
```

The CAD script creates one solid per ring. The shared wire radius starts at 0.24 mm.
One model unit equals 20 mm. The web STL uses display thickness and model units.
Check clearances and scale before any physical use.

## Rebuild the six-second film

Use Blender 5.3 and FFmpeg with the native kernel above. Start with empty output directories.
The second pass samples halfway between frames. Interleaving preserves all 192 distinct poses.

```sh
blender -b --factory-startup --python-exit-code 1 -P scripts/render_loom.py -- /tmp/loom-kernel /tmp/loom-even 96 3 0
blender -b --factory-startup --python-exit-code 1 -P scripts/render_loom.py -- /tmp/loom-kernel /tmp/loom-odd 96 3 0.5
ffmpeg -framerate 16 -i /tmp/loom-even/%04d.png -framerate 16 -i /tmp/loom-odd/%04d.png -filter_complex "[0:v][1:v]interleave,setpts=N/(32*TB),crop=800:532,format=yuv420p" -r 32 -movflags +faststart -c:v libx264 -crf 17 /tmp/loom.mp4
ffmpeg -i /tmp/loom-even/0000.png -quality 92 /tmp/loom.webp
```

The site generator copies the film, poster and default CAD files from `scripts/pages_assets/`.
The live browser worker runs the editable PRPL source separately. WebGL handles lighting and the four-dimensional camera.
