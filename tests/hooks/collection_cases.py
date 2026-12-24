"""Exercise updates through retained values and subsequent reads."""

UPDATES = {
    "pushgrowth": (r"""use `std/mem`
fn make(n: int): int[] {
    let mut xs: int[] = []
    for i in 0..n { xs = xs.push(i) }
    return xs
}
fn size(n: int): int {
    let xs = make(n)
    return len(xs) + xs[n - 1]
}
let failed = mem.limit(50<KB>, () => size(17000)) or -1
let good = mem.limit(2<MB>, () => size(17000)) or -1
print(failed, good)
let mut xs = make(8192)
let old = xs
xs = xs.push(8192)
xs[4095] = 100
print(xs[2048], xs[4095], xs[8192], old[4095], len(old))
let mut n = 0
for v in old { n += v }
print(n)""", "-1 33999\n2048 100 8192 4095 8192\n33550336\n"),
    "mapalias": (r"""use `std/map`
let mut m = map.new()
for i in 0..64 { m = map.set(m, `k{i}`, i) }
let before = m
let nested = { state: m }
let saved = [m]
let lookup = (k: text) => map.get(m, k) or -1
m = map.set(m, `k1`, 88)
m = map.set(m, `added`, 99)
print(map.get(before, `k1`), map.get(nested.state, `k1`), map.get(saved[0], `k1`), lookup(`k1`))
print(map.len(m), map.len(before), map.has(before, `added`), map.get(m, `k1`))
let after = map.remove(m, `k1`)
print(map.has(m, `k1`), map.has(after, `k1`), map.keys(after)[1], map.keys(after)[63])""", "1 1 1 1\n65 64 false 88\ntrue false k2 added\n"),
    "mapself": (r"""use `std/map`
let mut m = map.new()
m = map.set(m, `a`, 1)
m = map.set(m, `child`, m)
m = map.set(m, `a`, 2)
let prior = map.get(m, `child`) or {}
print(map.get(m, `a`), map.get(prior, `a`), map.len(prior))""", "2 1 1\n"),
    "mapnul": (r"""use `std/map`
let mut m = map.new()
m = map.set(m, `a`, 1)
m = map.set(m, `a\0b`, 2)
m = map.set(m, `a\0c`, 3)
m = map.set(m, ``, 4)
m = map.set(m, `Да`, 5)
print(map.len(m), map.get(m, `a`), map.get(m, `a\0b`), map.get(m, `a\0c`), map.get(m, ``), map.get(m, `Да`))""", "5 1 2 3 4 5\n"),
    "mapmerge": (r"""use `std/map`
let mut m = map.new()
for i in 0..80 { m = map.set(m, `k{i}`, i) }
let patch = map.set(map.set(map.new(), `k2`, 88), `k100`, 100)
let both = map.merge(m, patch)
print(map.len(both), map.get(m, `k2`), map.get(both, `k2`), map.keys(both)[80])
let next = map.remove(both, `k100`)
print(map.len(next), map.get(next, `k79`), map.has(both, `k100`))""", "81 2 88 k100\n80 79 true\n"),
    "mapwords": (r"""use `std/map`
let mut m = map.new()
for i in 0..1200 {
    let k = `customer-{i % 31}`
    let prev = map.get(m, k) or 0
    m = map.set(m, k, prev + i)
}
let mut total = 0
for key in map.keys(m) { total += map.get(m, key) or 0 }
print(map.len(m), total, map.get(m, `customer-0`), map.get(m, `customer-30`))""", "31 719400 22971 22933\n"),
    "mapfail": (r"""use `std/map`
use `std/mem`
fn work(): int {
    let mut m = map.new()
    for i in 0..6000 { m = map.set(m, `k{i}`, i) }
    return map.len(m)
}
let failed = mem.limit(64<KB>, () => work()) or -1
print(failed, work())""", "-1 6000\n"),
    "mapcap": (r"""use `std/map`
let mut m = map.new()
for i in 0..120 { m = map.set(m, `k{i}`, i) }
let owners = for i in 0..64 cap 4 { yield m }
m = map.set(m, `k0`, 777)
print(map.get(owners[0], `k0`), map.get(owners[63], `k0`), map.get(m, `k0`))""", "0 0 777\n"),
    "mapwrap": (r"""use `std/map`
let mut m = map.new()
for i in 0..2200 { m = map.set(m, `k{i}`, i) }
let mut saved = map.new()
for i in 2200..4600 {
    if i == 3800 { saved = m }
    m = map.set(m, `k{i}`, i)
}
let mut sum = 0
for i in 0..4600 { sum += map.get(m, `k{i}`) or -1 }
print(sum, map.len(saved), map.has(saved, `k3800`), map.get(saved, `k3799`))""", "10577700 3800 false 3799\n"),
    "pushalias": (r"""let mut a: int[] = []
for i in 0..90 { a = a.push(i) }
let before = a
let boxed = { old: a }
let fnsize = (n: int) => len(a) + n
let saved = for j in 0..8 cap 3 { yield a }
a = a.push(a[11])
print(len(a), a[90], len(before), len(boxed.old), fnsize(0), len(saved[0]), len(saved[7]))""", "91 11 90 90 90 90 90\n"),
}

# The two text keys in setcollide have the same complete 32-bit FNV-1a hash.
SETS = {
    "setalias": (r"""use `std/set`
let mut s = set.new()
for i in 0..18 { s = set.add(s, i % 9) }
let before = s
let nested = { state: s }
let saved = [s]
let old = (k: int) => set.has(s, k)
s = set.add(s, 9)
s = set.add(s, 0)
print(s, before, nested.state, saved[0], old(9))
let others = set.from_list([3,3,7,10])
print(set.union(s, others), set.intersection(s, others), set.difference(s, others))
print(set.remove(s, 8), set.has(s, 8), set.len(before))""",
        "[0, 1, 2, 3, 4, 5, 6, 7, 8, 9] [0, 1, 2, 3, 4, 5, 6, 7, 8] [0, 1, 2, 3, 4, 5, 6, 7, 8] [0, 1, 2, 3, 4, 5, 6, 7, 8] false\n[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] [3, 7] [0, 1, 2, 4, 5, 6, 8, 9]\n[0, 1, 2, 3, 4, 5, 6, 7, 9] true 9\n"),
    "setmixed": (r"""use `std/set`
let mut s: any[] = []
s = set.add(s, 1)
s = set.add(s, `1`)
s = set.add(s, true)
s = set.add(s, `true`)
s = set.add(s, 1.0)
s = set.add(s, -0.0)
s = set.add(s, 0.0)
s = set.add(s, null)
s = set.add(s, true)
s = set.add(s, { x: 7 })
s = set.add(s, { x: 7 })
s = set.add(s, [1, 2])
s = set.add(s, [1, 2])
print(s, set.len(s))
print(set.has(s, 0), set.has(s, 0.0), set.has(s, 1.0))""",
        "[1, \"1\", true, \"true\", 1.0, 0.0, null, { x: 7 }, [1, 2]] 9\nfalse true true\n"),
    "setwrites": (r"""use `std/set`
let mut s = [2, 1, 2, 5]
s = set.add(s, 1)
print(s)
s[0] = 5
s = set.add(s, 2)
print(s)
s = s.push(2)
s = set.add(s, 1)
print(s)
s = set.add(s, 3)
let t = set.add(s, 4)
print(s, t)""",
        "[2, 1, 5]\n[5, 1, 2]\n[5, 1, 2]\n[5, 1, 2, 3] [5, 1, 2, 3, 4]\n"),
    "setself": (r"""use `std/set`
let mut s = set.new()
for i in 0..18 { s = set.add(s, `k{i % 9}`) }
print(s)
s = set.add(s, s)
print(s)""",
        "[\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\"]\n[\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\", [\"k0\", \"k1\", \"k2\", \"k3\", \"k4\", \"k5\", \"k6\", \"k7\", \"k8\"]]\n"),
    "setcollide": (r"""use `std/set`
let mut s = set.new()
s = set.add(s, `liquid`)
s = set.add(s, `costarring`)
s = set.add(s, `liquid`)
for i in 0..200 { s = set.add(s, `n{i}`) }
print(set.len(s), s[0], s[1], set.has(s, `costarring`), set.has(s, `liquid`))
let t = set.remove(s, `costarring`)
print(set.len(t), set.has(t, `costarring`), set.has(t, `liquid`), t[0])""",
        "202 liquid costarring true true\n201 false true liquid\n"),
    "setcap": (r"""use `std/set`
let mut s = set.new()
for i in 0..256 { s = set.add(s, i) }
let retained = for j in 0..8 cap 3 { yield s }
s = set.add(s, 256)
print(set.len(s), set.len(retained[0]), set.len(retained[7]), set.has(retained[0], 256))""",
        "257 256 256 false\n"),
    "setreplace": (r"""use `std/set`
let mut s = set.new()
let mut t = set.new()
for i in 0..300 {
    s = set.add(s, i)
    t = set.add(t, i % 2)
}
s = [1, 1, 9]
s = set.add(s, 0)
print(s, t, set.has(s, 2), set.has(s, 9))""",
        "[1, 9, 0] [0, 1] false true\n"),
}
