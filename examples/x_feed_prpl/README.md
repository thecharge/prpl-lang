# X's Home feed in PRPL 8.8

A port of X's published ranking code (github.com/xai-org/x-algorithm, Apache 2.0). Independent work, not affiliated with X or xAI.

```sh
prpl test feed_test.prpl
prpl build --backend llvm --release main.prpl -o feed
./feed 1000000 1000 1798440416          # posts, viewers, the time
./feed 1000000 3 1798440416 show        # print the pages
```

## How it works, in reading order

1. `post.prpl`, `store.prpl`: a post is four numbers side by side. Each author has a ring of posts, newest last.
2. `desk.prpl`: one fixed working area, made once and used again for every page. Building a page keeps no new memory.
3. `gather.prpl`: walk the rings of followed authors and mark each post as one bit. Read the bits from newest down. Sorted, nothing compared.
4. `sift.prpl`: every rule before ranking, in one pass.
5. `score.prpl`: 22 predictions times their weights, then the best 200 again, then a chance for a newcomer.
6. `choose.prpl`: 150 without repeats, then 50 that are good and different.
7. `rules.prpl`: who may see what. `page.prpl`: ads and cards.
8. `feed.prpl` puts it together. `world.prpl` makes up the posts, people and predictions.

## Measured (one core, 1,000,000 posts, median of 9 runs of 400 pages, taking turns)

| | X's Rust, as published | first port | this port |
| --- | ---: | ---: | ---: |
| One page | 24.3 ms | 10.4 ms | 2.1 ms |
| Memory while serving | 215 MB | 89 MB | 60 MB |
| Highest memory, while loading | 215 MB | 525 MB | 118 MB |
| Program | 1,092 KB | 1,131 KB | 590 KB |

6,000 pages at two times of day are identical to X's, post for post.

What to know about the comparison:
- X's time leaves out what our test setup does around it: filling in post details, predictions, splitting text. The PRPL time includes everything.
- X's code is built for live services that answer over a network. Here those answers are made up, the same ones for both.
- X's program and memory include the small test setup that feeds it.
- `--backend c11 --release` gives a 417 KB program at about 2.6 ms. `--simd avx2` gives 521 KB at the same speed.

## Notes for review

- Offsets are functions like `fn ROW(): int { return 8192 }` because a module-level `let` keeps a function from becoming a plain loop.
- `fill(n, 1 << 40)` then `clear`: a zero-filled list uses single bytes and copies on the first native write.
- From ordinary code, the desk is always passed as `mut`. Passing it read-only marks it shared, and the next write copies all of it.
- `math.log`, `math.exp` and `dot_i8` are not available in native loops yet, so `varied` and `gamma_of` step out for them.
