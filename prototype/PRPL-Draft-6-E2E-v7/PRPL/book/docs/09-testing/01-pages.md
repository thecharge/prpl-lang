# How this book is made

Each page of this book is a test. `@doc` gives the page its place.
The `///` lines above the test become the text of the page.
`prpl doc` runs every test first. If one fails, it writes no pages.
So the code and output on every page are real.

## Recipe

```prpl
test "how this book is made" {
    let pages_need_passing_tests = true
    print(pages_need_passing_tests)
    assert(pages_need_passing_tests)
}
```

## Output

```console
true
```

---

Verified by the test `how this book is made` in `09_testing_test.prpl` (line 7). It passes in the tree and slab backends. Fingerprint: `5462e72aa529`.

Back: [Keep the last values in a ring](../08-together/03-ring-queue.md)
