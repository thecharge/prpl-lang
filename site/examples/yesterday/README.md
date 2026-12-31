# Yesterday

Can Conway's Life draw the PRPL logo in one tick?

A live cell survives with two or three live neighbors.
A dead cell becomes live with exactly three.
All cells update together. Cells outside the frame stay dead.

Run these commands from the repository root with the local PRPL compiler on your path.

```sh
prpl run examples/yesterday/main.prpl
```

```text
YESTERDAY  /  60 cells  /  1152921504606846976 possible pasts
Impossible   Minimum edits = 4   Best pasts = 3   Fixed cells = 58

Target            Yesterday         One tick later    Shared past
###.###.###.#..   ##.#.##.###.#..   ###..##.###.#..   ##.#.##.###.#..
#.#.#.#.#.#.#..   #.#...#.#..##..   #.#.#.#.#.#.#..   #.#...#.#..##..
###.##..###.#..   .#...#..#...#.#   ###.##..###.#..   .#...#..#...#.#
#...#.#.#...###   #..#.#.#.#.#..#   ....#.#.#....#.   #..#.#.#.#.#.??

# alive   . dead   ? varies across best pasts
Replay verified with 27 starting cells.
```

No starting board produces the target exactly. Three boards miss by just four pixels.
The second panel shows the sparsest winner, with 27 live cells.
The third panel shows what it actually draws.

Look at the two question marks in the last panel.
They mark the only cells where the three winners disagree.
Those two cells allow four combinations, but only three win. Both cannot be dead together.

## Reverse the result

Pass the third panel back as the target. Quote each row so the shell preserves every hash.

```sh
prpl run --vm examples/yesterday/main.prpl -- '###..##.###.#..' '#.#.#.#.#.#.#..' '###.##..###.#..' '....#.#.#....#.'
```

Now the image has exactly one past. All 60 cells match the previous run's second panel.

Try your own image with four equal rows of 1 to 15 cells.
A hash marks a live cell. A dot marks a dead cell.
For a smaller surprise, try a square that already survives unchanged.

```sh
prpl run examples/yesterday/main.prpl -- '..' '##' '##' '..'
```

The square has 21 possible pasts. Three live cells suffice to draw it.

## How the search works

Read [main.prpl](main.prpl) starting at `report`.

1. `read_image` packs each column into four bits. The top cell occupies the lowest bit.
2. `transitions` computes all 4,096 ways three adjacent columns can produce the middle column.
3. `rewind` scans left to right. Only the last two columns can change the next output column.
4. `extend` keeps the fewest pixel errors for each of the 256 column pairs.
   A worse prefix cannot catch up because both prefixes have identical choices ahead.
5. Equal scores add their history counts. Bitwise AND and OR track cells that always or sometimes live.
   The solver favors fewer live cells, then the smaller packed board, when choosing a witness.
6. `replay` counts neighbors directly. It checks the witness against the minimum error count.

The search considers at most 4,096 transitions per column, plus 16 final comparisons.
Fifteen columns fit in 60 bits. Even the full history count fits in a signed 64-bit integer.

## Verify

```sh
prpl test --vm examples/yesterday/main.prpl
prpl test examples/yesterday/main.prpl
prpl prove examples/yesterday/main.prpl
```

The tests compare every transition with direct simulation and every one-column target with exhaustive search.
The proof covers only the local Life rule. It checks that counting the center cell preserves the result.
