"""Independent expected cleanup order, status and source line for each target."""
CASES = {
    "jumps": ("""fn g(k: int): int {
    let name = `res{k}`
    defer print(`closing {name}`)
    for i in 0..5 {
        defer print(`d{i}`)
        if i == 1 { skip }
        if i == 2 { stop }
        print(`tick{i}`)
    }
    return k
}
print(g(4))
let xs = [1]
print(xs[2])
""", "tick0\nd0\nd1\nd2\nclosing res4\n4\n", 14),
    "mutation": ("""fn bad(i: int): int {
    let name = `item{i}`
    let mut x = 1
    defer print(`first {name} {x}`)
    defer print(`second`)
    x = 42
    let xs = [1]
    return xs[i]
}
print(bad(2))
""", "second\nfirst item2 42\n", 8),
    "nested": ("""fn bad(i: int): int {
    defer print(`outer`)
    for n in 0..4 {
        defer print(`inner {n}`)
        if n == 1 {
            let xs = [9]
            return xs[i]
        }
    }
    return -1
}
print(bad(2))
""", "inner 0\ninner 1\nouter\n", 7),
    "script": ("""let mut x = 1
defer print(`end {x}`)
x = 2
defer print(`last`)
print(`running`)
""", "running\nlast\nend 2\n", None),
    "early": ("""defer print(`end`)
print(`running`)
return
defer print(`never`)
""", "running\nend\n", None),
    "fault": ("""let xs = [1]
defer print(`one`)
defer print(`two`)
print(xs[2])
defer print(`unreachable`)
""", "two\none\n", 4),
    "main": ("""defer print(`end`)
print(`running`)
fn main() { print(`main`) }
""", "running\nend\nmain\n", None),
}


def expected_error(line):
    return f"F003: index 2 out of bounds for length 1 (line {line})\n" if line else ""
