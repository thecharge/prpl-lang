"""JSON token types, Unicode text and ordered Board keys in both engines."""
import hashlib
from pathlib import Path
import sys
import unittest

from prpl_assets import asset_text
import test_engine_contracts as engines


class DataRules(engines.Engines):
    def test_decoded_text_in_record_union(self):
        self.verify(
            asset_text("hooks/test_json_text/decoded_text_in_record_union.prpl"),
            "true false\nfalse true\n",
        )

    def test_escaped_zero(self):
        self.verify(
            asset_text("hooks/test_json_text/escaped_zero.prpl"),
            '7\n"one\\u0000two"\n',
        )

    def test_quoted_integer(self):
        self.verify(
            asset_text("hooks/test_json_text/quoted_integer.prpl"),
            "-1\n1\n1\n",
        )

    def test_zero_round_trip(self):
        program = asset_text("hooks/test_json_text/zero_round_trip.prpl")
        encoded = '{"name":"a\\u0000Ω","nested":["\\u0000","\\u0000b","z\\u0000","\\u0000\\u0000"]}\n'
        output = encoded + 'a\0Ω\n\0\n"\\u0000Ω"\nfalse\ntrue\n' + encoded
        self.verify(program, output)
        self.sanitize(program, output)
        self.providers(program, output)

    def test_zero_operations(self):
        program = asset_text("hooks/test_json_text/zero_operations.prpl")
        output = ('8\n0\n66\n' + '" A\\u0000B猫 "\n" a\\u0000b猫 "\n' * 2
                  + '"a\\u0000B猫"\n' * 2 + 'true\nfalse\ntrue\ntrue\n'
                  + '"\\u0000B"\n" a-B猫 "\n" a\\u0000\\u0000猫 "\n[" a","B猫 "]\n'
                  + '" a\\u0000B猫 \\u0000x"\n"< a\\u0000B猫 >"\n"\\u0000\\u0000"\n')
        self.verify(program, output)
        self.sanitize(program, output)

    def test_zero_key(self):
        self.verify(
            asset_text("hooks/test_json_text/zero_key.prpl"),
            '{"a":1,"a\\u0000b":2,"a\\u0000":3}\n2\ntrue\n',
        )

    def test_malformed_zero(self):
        self.verify(
            asset_text("hooks/test_json_text/malformed_zero.prpl"),
            'true\n' * 5 + '-1\n',
        )

    def test_quoted_nested(self):
        self.verify(
            asset_text("hooks/test_json_text/quoted_nested.prpl"),
            "main\nmore.values[1]\nok\ntrue\n2\n",
        )

    def test_decoded_and_plain(self):
        self.verify(
            asset_text("hooks/test_json_text/decoded_and_plain.prpl"),
            'true\n-1\n1\n1\n1\n-1\n9\n1\ntrue\n',
        )

    def test_decoded_integer_fallback_range(self):
        self.verify(
            asset_text("hooks/test_json_text/decoded_integer_fallback_range.prpl"),
            "",
            "F005: must be from 0 to 9",
            3,
        )

    def test_zero_methods(self):
        program = asset_text("hooks/test_json_text/zero_methods.prpl")
        output = ('3\n"a\\u0000B"\n["a","\\u0000","B"]\n"B\\u0000a"\n'
                  '["a\\u0000","B"]\n["a\\u0000B"]\n["","a","\\u0000","B",""]\n'
                  '"-a-\\u0000-B-"\na%00B\n"a\\u0000B"\n"\'a\\u0000B\'"\n'
                  '"  a\\u0000B"\n' + hashlib.sha256(b"a\0B").hexdigest() + '\n')
        self.verify(program, output)
        self.sanitize(program, output)

    def test_finite_json(self):
        self.verify(
            asset_text("hooks/test_json_text/finite_json.prpl"),
            'false\nfalse\ntrue\ntrue\ntrue\ntrue\nfalse\nfalse\ntrue\ntrue\n',
        )

    def test_board_origin(self):
        self.verify(
            asset_text("hooks/test_json_text/board_origin.prpl"),
            '-1\n1\n' * 3,
        )

    def test_zero_function(self):
        program = asset_text("hooks/test_json_text/zero_function.prpl")
        output = '"a\\u0000ba\\u0000b"\ntrue\n'
        self.verify(program, output)
        self.providers(program, output)

    def test_zero_storage(self):
        program = asset_text("hooks/test_json_text/zero_storage.prpl")
        output = ('"a\\u0000b"\n"a"\n"a\\u0000b"\n["k","q","qa\\u0000b"]\n'
                  '["k","q"]\n') * 3
        self.verify(program, output)
        self.sanitize(program, output)

    def test_permutations(self):
        self.verify(
            asset_text("hooks/test_json_text/permutations.prpl"),
            '["","1","10","a","á","Ω","β"]\n' * 4,
        )

    def test_key_order(self):
        self.verify(
            asset_text("hooks/test_json_text/key_order.prpl"),
            '["a", "m", "z"]\n' * 2,
        )


if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()
    unittest.main()
