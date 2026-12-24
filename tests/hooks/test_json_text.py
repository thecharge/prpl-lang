"""JSON token types, Unicode text and ordered Board keys in both engines."""
from pathlib import Path
import sys
import unittest

import test_engine_contracts as engines


class DataRules(engines.Engines):
    def test_decoded_text_in_record_union(self):
        self.verify(r"""use `std/json`
type A = { city: text }
type B = { email: text }
type Contact = A | B
let doc = json.parse(`[\{"city":"Lima"},\{"email":"abc"}]`) or exit `bad json`
let contacts = doc as Contact[] or exit `bad`
for item in contacts {
    print(item is A, item is B)
}
""", "true false\nfalse true\n")

    def test_escaped_zero(self):
        self.verify(r"""use `std/json`
let data = json.parse(`"one\\u0000two"`) or exit `bad json`
let value = data as text or exit `bad text`
print(len(value))
print(json.format(value))
""", '7\n"one\\u0000two"\n')

    def test_quoted_integer(self):
        self.verify("""use `std/json`
let quoted = json.parse(`"1"`) or exit `bad json`
let number = json.parse(`1`) or exit `bad json`
print(quoted as int or -1)
print(number as int or -1)
print(`1` as int or -1)
""", "-1\n1\n1\n")

    def test_zero_round_trip(self):
        program = r"""use `std/json`
type Doc = { name: text(3,3), nested: text[] }
let raw = json.parse(`\{"name":"a\\u0000Ω","nested":["\\u0000","\\u0000b","z\\u0000","\\u0000\\u0000"]}`) or exit `bad json`
let doc = raw as Doc or exit `bad doc`
print(json.format(doc))
print(doc.name)
print(doc.name[1])
print(json.format(doc.name[1..3]))
print(doc.name == `a`)
print(doc.name > `a`)
let again = json.parse(json.format(doc)) or exit `bad round trip`
let next = again as Doc or exit `bad result`
print(json.format(next))
"""
        encoded = '{"name":"a\\u0000Ω","nested":["\\u0000","\\u0000b","z\\u0000","\\u0000\\u0000"]}\n'
        output = encoded + 'a\0Ω\n\0\n"\\u0000Ω"\nfalse\ntrue\n' + encoded
        self.verify(program, output)
        self.sanitize(program, output)
        self.providers(program, output)

    def test_zero_operations(self):
        program = r"""use `std/json`
use `std/text`
let raw = json.parse(`" a\\u0000B猫 "`) or exit `bad json`
let s = raw as text or exit `bad text`
let zero = s[2]
print(text.byte_len(s))
print(text.byte_at(s, 2))
print(text.byte_at(s, 3))
print(json.format(s.upper()))
print(json.format(s.lower()))
print(json.format(text.upper(s)))
print(json.format(text.lower(s)))
print(json.format(s.trim()))
print(json.format(text.trim(s)))
print(text.contains(s, `B`))
print(text.contains(s, zero + `Q`))
print(text.starts_with(s, ` a` + zero))
print(text.ends_with(s, `B猫 `))
print(json.format(text.slice(s, 2, 4)))
print(json.format(text.replace(s, zero, `-`)))
print(json.format(text.replace(s, `B`, zero)))
print(json.format(text.split(s, zero)))
print(json.format(text.join([s, `x`], zero)))
print(json.format(`<{s}>`))
print(json.format(zero.repeat(2)))
"""
        output = ('8\n0\n66\n' + '" A\\u0000B猫 "\n" a\\u0000b猫 "\n' * 2
                  + '"a\\u0000B猫"\n' * 2 + 'true\nfalse\ntrue\ntrue\n'
                  + '"\\u0000B"\n" a-B猫 "\n" a\\u0000\\u0000猫 "\n[" a","B猫 "]\n'
                  + '" a\\u0000B猫 \\u0000x"\n"< a\\u0000B猫 >"\n"\\u0000\\u0000"\n')
        self.verify(program, output)
        self.sanitize(program, output)

    def test_zero_key(self):
        self.verify(r"""use `std/json`
let data = json.decode(`\{"a":1,"a\\u0000b":2,"a\\u0000":3}`) or exit `bad json`
print(json.format(data))
let key = json.parse(`"a\\u0000b"`) or exit `bad key`
let name = key as text or exit `bad text`
print(data[name])
let raw = json.parse(`\{"a\\u0000b":2}`) or exit `bad json`
type Doc = { a: int }
let checked = raw as Doc
print(checked is ValidationError)
""", '{"a":1,"a\\u0000b":2,"a\\u0000":3}\n2\ntrue\n')

    def test_malformed_zero(self):
        self.verify(r"""use `std/json`
for raw in [`"\\u000"`, `"\\u000g"`, `"\\uD800\\u0000"`, `"\\udc00"`] {
    let bad = json.parse(raw)
    print(bad is ValidationError)
}
let raw = json.parse(`"1\\u0000x"`) or exit `bad json`
let text = raw as text or exit `bad text`
let bad = json.parse(text)
print(bad is ValidationError)
print(text as int or -1)
""", 'true\n' * 5 + '-1\n')

    def test_quoted_nested(self):
        self.verify(r"""use `std/json`
type Count = int(0,9)
type Row = { main: Count, more: { values: int[] } }
for raw in [`\{"main":"1","more":\{"values":[2]}}`,
            `\{"main":1,"more":\{"values":[2,"3"]}}`,
            `\{"main":1,"more":\{"values":[2,3]}}`] {
    let data = json.parse(raw) or exit `bad json`
    let row = data as Row
    if row is ValidationError { print(row.path) } else { print(`ok`) }
}
let raw = json.parse(`["1",2]`) or exit `bad json`
let items = raw as int[]
print(items is ValidationError)
let typed = json.parse(`"2"`) or exit `bad json`
let s = typed as text or exit `bad text`
print(s as int or -1)
""", "main\nmore.values[1]\nok\ntrue\n2\n")

    def test_decoded_and_plain(self):
        self.verify(r"""use `std/json`
let quoted = json.decode(`"1"`) or exit `bad json`
print(quoted is text)
print(quoted as int or -1)
let plain = quoted as text or exit `bad text`
print(plain as int or -1)
print(text(quoted) as int or -1)
let valid = json.decode(`1`) or exit `bad json`
print(valid as int or -1)
let decimal = json.parse(`1.0`) or exit `bad json`
print(decimal as int or -1)
let bad = json.parse(`"1"`) or exit `bad json`
print(bad as int(0,9) or 9)
print(valid as int(0,9) or 9)
let data = json.decode(`\{"value":"2"}`) or exit `bad json`
type Amount = { value: int }
let result = data as Amount
print(result is ValidationError)
""", 'true\n-1\n1\n1\n1\n-1\n9\n1\ntrue\n')

    def test_decoded_integer_fallback_range(self):
        self.verify(r"""use `std/json`
let bad = json.parse(`"1"`) or exit `bad json`
print(bad as int(0,9) or -1)
""", "", "F005: must be from 0 to 9", 3)

    def test_zero_methods(self):
        program = r"""use `std/json`
use `std/text`
let data = json.decode(`"a\\u0000B"`) or exit `bad json`
let s = data as text or exit `bad text`
print(byte_len(s))
print(json.format(text(s)))
print(json.format(s.chars))
print(json.format(s.reverse()))
print(json.format(s.chunks(2)))
print(json.format(s.lines))
print(json.format(text.split(s, ``)))
print(json.format(text.replace(s, ``, `-`)))
print(text.url_encode(s))
print(json.format(text.regex_escape(s)))
print(json.format(text.shell_escape(s)))
print(json.format(text.fmt(s, `>5`)))
print(text.sha256(s))
"""
        import hashlib
        output = ('3\n"a\\u0000B"\n["a","\\u0000","B"]\n"B\\u0000a"\n'
                  '["a\\u0000","B"]\n["a\\u0000B"]\n["","a","\\u0000","B",""]\n'
                  '"-a-\\u0000-B-"\na%00B\n"a\\u0000B"\n"\'a\\u0000B\'"\n'
                  '"  a\\u0000B"\n' + hashlib.sha256(b"a\0B").hexdigest() + '\n')
        self.verify(program, output)
        self.sanitize(program, output)

    def test_finite_json(self):
        self.verify(r"""use `std/json`
for token in [`1e308`, `1e309`, `[1.0e99999]`, `-2.0e300`, `-2e309`] {
    print(json.parse(token) is ValidationError)
    print(json.decode(token) is ValidationError)
}
""", 'false\nfalse\ntrue\ntrue\ntrue\ntrue\nfalse\nfalse\ntrue\ntrue\n')

    def test_board_origin(self):
        self.verify(r"""use `std/json`
use `std/board`
let quoted = json.decode(`"1"`) or exit `bad json`
for policy in [`exclusive`, `cow`, `dedup`] {
    let store: Board<text> = board.open({ storage: policy })
    board.put(store, `k`, quoted)
    board.put(store, `q`, `1`)
    print((board.get(store, `k`) or ``) as int or -1)
    print((board.get(store, `q`) or ``) as int or -1)
}
""", '-1\n1\n' * 3)

    def test_zero_function(self):
        program = r"""use `std/json`
fn join(a: text,b: text): text { return a + b }
fn smaller(a: text,b: text): bool { return a < b }
let raw = json.parse(`"a\\u0000b"`) or exit `bad json`
let s = raw as text or exit `bad text`
print(json.format(join(s,s)))
print(smaller(`a`,s))
"""
        output = '"a\\u0000ba\\u0000b"\ntrue\n'
        self.verify(program, output)
        self.providers(program, output)

    def test_zero_storage(self):
        program = r"""use `std/json`
use `std/board`
let raw = json.parse(`"a\\u0000b"`) or exit `bad json`
let s = raw as text or exit `bad text`
for policy in [`exclusive`, `cow`, `dedup`] {
    let store: Board<text> = board.open({ storage: policy })
    board.put(store, `k`, s)
    print(json.format(board.get(store, `k`) or ``))
    board.put(store, `q`, `a`)
    board.put(store, `q` + s, s)
    print(json.format(board.get(store, `q`) or ``))
    print(json.format(board.get(store, `q` + s) or ``))
    print(json.format(board.keys(store)))
    board.delete(store, `q` + s)
    print(json.format(board.keys(store)))
}
"""
        output = ('"a\\u0000b"\n"a"\n"a\\u0000b"\n["k","q","qa\\u0000b"]\n'
                  '["k","q"]\n') * 3
        self.verify(program, output)
        self.sanitize(program, output)

    def test_permutations(self):
        self.verify(r"""use `std/board`
use `std/json`
for keys in [[`Ω`, `β`, `10`, `1`, `a`, ``, `á`],
             [`a`, `1`, `10`, `á`, ``, `β`, `Ω`]] {
    let b: Board<int> = board.open()
    for k in keys { board.put(b, k, 1) }
    print(json.format(board.keys(b)))
    board.put(b, `Ω`, 2)
    board.delete(b, `10`)
    board.put(b, `10`, 3)
    print(json.format(board.keys(b)))
}
""", '["","1","10","a","á","Ω","β"]\n' * 4)

    def test_key_order(self):
        self.verify("""use `std/board`
let rows: Board<int> = board.open()
board.put(rows, `z`, 1)
board.put(rows, `a`, 2)
board.put(rows, `m`, 3)
print(board.keys(rows))
board.put(rows, `z`, 4)
board.delete(rows, `a`)
board.put(rows, `a`, 5)
print(board.keys(rows))
""", '["a", "m", "z"]\n' * 2)


if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()
    unittest.main()
