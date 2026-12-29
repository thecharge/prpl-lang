// Generated from prpl.gbnf (113 GBNF productions, Task 9.2, B-TOOL-2).
module.exports = grammar({
  name: "prpl",
  extras: $ => [/[ \t\r]+/, $.comment],
  rules: {
    source_file: $ => repeat($._item),
    _item: $ => choice($.doc_comment, $.decorator, $.statement, $.newline),
    comment: _ => token(seq("//", /.*/)),
    doc_comment: _ => token(seq("///", /.*/)),
    decorator: $ => seq("@", $.identifier, optional(seq("(", repeat($._token), ")"))),
    statement: $ => prec.left(repeat1($._token)),
    _token: $ => choice(
      $.keyword,
      $.string,
      $.number,
      $.identifier,
      $.operator,
      $.delimiter
    ),
    keyword: _ => choice("use", "export", "type", "enum", "fn", "extern", "let", "mut", "if", "else", "is", "for", "in", "cap", "return", "yield", "defer", "skip", "stop", "exit", "or", "as", "test", "prove", "true", "false", "null"),
    string: $ => seq(
      "`",
      repeat(choice(
        $.string_content,
        $.escape_sequence,
        $.interpolation
      )),
      "`"
    ),
    string_content: _ => token.immediate(prec(1, /[^`\\{]+/)),
    escape_sequence: _ => token.immediate(/\\(?:u\{[0-9a-fA-F]+\}|.)/),
    interpolation: $ => seq("{", repeat($._token), "}"),
    number: _ => token(choice(/0x[0-9a-fA-F_]+/, /[0-9][0-9_]*\.[0-9][0-9_]*/, /[0-9][0-9_]*/)),
    identifier: _ => /[a-zA-Z_][a-zA-Z0-9_]*/,
    operator: _ => choice("|>", "=>", "...", "..", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "+", "-", "*", "/", "%", "^", "=", "<", ">", "!", "?", ":"),
    delimiter: _ => choice("(", ")", "[", "]", "{", "}", ",", "."),
    newline: _ => /\n+/,
  }
});
