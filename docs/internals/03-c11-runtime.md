# Follow cleanup through a loop
A deferred call waits until execution leaves its scope.
The native runtime tracks the calls registered in each active block.
Each iteration below registers two calls. The last registered call runs first.
Skipping the first iteration still runs both calls before the second iteration begins.

```prpl
test `Observe cleanup after skip` {
    for n in 1..3 {
        defer print(`close {n}`)
        defer print(`flush {n}`)
        if n == 1 { skip }
        print(`write {n}`)
    }
}
```

Output:

```text
flush 1
close 1
write 2
flush 2
close 2
```

Verified test: `Observe cleanup after skip` (`0be09cc2273a`).
