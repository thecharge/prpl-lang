# PRPL Formal Grammar

This page defines the canonical PRPL grammar in GBNF notation.
The grammar matches `tests/grammar/prpl.gbnf` line for line.
Canonical PRPL is the exact output format of `prpl fmt`.

## Grammar Rules

1. Every statement ends with a newline.
2. Backtick strings handle both single-line and multiline text literals.
3. The parser rejects reserved keywords as variable or type names.
4. Both `llama.cpp` and `llguidance` validate this grammar for constrained decoding.

## Canonical GBNF Specification

```gbnf
# PRPL canonical grammar, Draft 6 (GBNF)
#
# This grammar accepts canonical PRPL only. Canonical PRPL is the exact output of prpl fmt.
# The compiler also accepts loose spacing. It then asks you to run prpl fmt.
# GBNF cannot reserve keywords. The compiler and the checker reject keywords as names.
# The rules ident and name match the longest possible word.
# Tested with a character-level checker, like llama.cpp, and with llguidance.

root ::= blank (top-item (stmt-sep top-item)*)? blank

# 1. Top level ---------------------------------------------------------------

top-item ::= decorators? top-core
top-core ::= use-decl | export-decl | decl | test-decl | prove-decl | stmt
decl ::= type-decl | enum-decl | fn-decl | extern-decl

decorators ::= (decorator eol blank)+
decorator ::= "@" ident ("(" blank arg-list blank ")")?

use-decl ::= "use " string-lit (" as " ident)?
export-decl ::= "export " (type-decl | enum-decl | fn-decl | let-stmt)
test-decl ::= "test " string-lit (" for " bind-pat " in " expr)? " " block
prove-decl ::= "prove " string-lit " " block

type-decl ::= "type " ident type-params? " = " type-expr
enum-decl ::= "enum " ident type-params? " {" blank variant (item-sep variant)* item-sep? blank "}"
variant ::= ident ("(" type-expr (", " type-expr)* ")")?

fn-decl ::= "fn " ident type-params? "(" blank param-list? blank ")" ret-type? " " block
extern-decl ::= "extern fn " ident "(" blank param-list? blank ")" ret-type?
param-list ::= param (item-sep param)* item-sep?
param ::= "..." ident ": " type-expr | ("mut ")? bind-pat "?"? ": " type-expr (" = " expr)?
ret-type ::= ": " ("yield ")? type-expr (" or " type-expr)?

type-params ::= "<" type-param (", " type-param)* ">"
type-param ::= ident (": " type-expr)?

# 2. Types -------------------------------------------------------------------

type-expr ::= type-inter (" |" blank type-inter)*
type-inter ::= type-postfix (" & " type-postfix)*
type-postfix ::= type-atom type-suffix*
type-suffix ::= "[]" | "[" dim (", " dim)* "]" | "?" | limits | check
dim ::= int-lit | ident
limits ::= "(" limit ", " limit (", " string-lit)? ")"
limit ::= "-"? (float-lit | int-lit) | ident
check ::= " check(" ident " => " expr ", " string-lit ")"

type-atom ::= "null" | type-literal | fn-type | record-type | "(" type-expr ")" | type-name type-args?
type-literal ::= static-text | "-"? int-lit | "true" | "false"
static-text ::= "`" ([^`\\{] | escape)* "`"
type-name ::= ident ("." ident)?
type-args ::= "<" blank type-arg ("," blank type-arg)* blank ">"
type-arg ::= type-expr | unit-expr | "-"? (float-lit | int-lit) | string-lit
fn-type ::= "fn(" (type-expr (", " type-expr)*)? ")" (": " type-expr (" or " type-expr)?)?

record-type ::= "{" blank (mapped-body | field-decl (item-sep field-decl)* item-sep?)? blank "}"
mapped-body ::= (("+" | "-")? "readonly ")? "[" ident " in " "keyof "? type-expr (" as " string-lit)? "]" (("+" | "-")? "?")? ": " type-expr ","?
field-decl ::= "..." type-expr | field-key "?"? ": " type-expr (" = " expr)? | "[" ident ": text]: " type-expr
field-key ::= name | static-text | "[" static-text (" + " static-text)* "]"

unit-expr ::= unit-term (("*" | "/") unit-term)*
unit-term ::= (ident | "1") ("^" "-"? [0-9]+)?

# 3. Statements --------------------------------------------------------------

block ::= "{" blank (stmt (stmt-sep stmt)*)? blank "}"

stmt ::= decorators? stmt-core
stmt-core ::= let-stmt | if-stmt | return-stmt | yield-stmt | defer-stmt | exit-stmt | "skip" | "stop" | assign-stmt | expr

let-stmt ::= "let " ("mut ")? bind-pat (": " type-expr)? " = " expr
assign-stmt ::= postfix-expr (" = " | " += " | " -= " | " *= " | " /= ") expr

if-stmt ::= "if " expr " " block (" else " (if-stmt | block))?
return-stmt ::= "return " expr | "return"
yield-stmt ::= "yield " expr
defer-stmt ::= "defer " expr
exit-stmt ::= "exit " expr | "exit"

# 4. Expressions, lowest precedence first -----------------------------------

expr ::= lambda | for-expr | or-expr

lambda ::= lambda-params " => " (block | expr)
lambda-params ::= ident | "(" (lambda-param (", " lambda-param)*)? ")"
lambda-param ::= bind-pat (": " type-expr)?

# The only loop. Forms: each item, each item with a cap, while a condition holds, and forever.
for-expr ::= "for " bind-pat " in " expr cap? " " block | "for " expr " " block | "for " block
cap ::= " cap " ("auto" | int-lit)

# The word or stays on the same line as its left side.
or-expr ::= ternary (" or " ternary)* (" or " or-action)?
ternary ::= pipe-expr (" ?" op-end expr " :" op-end ternary)?
or-action ::= "return " expr | "return" | "exit " expr | "exit" | "skip" | "stop"

# A line that starts with |> continues the line above.
pipe-expr ::= logic-or (pipe-join logic-or)*
pipe-join ::= (" " | eol blank) "|> "

logic-or ::= logic-and (" ||" op-end logic-and)*
logic-and ::= bit-or (" &&" op-end bit-or)*
bit-or ::= bit-xor (" |" op-end bit-xor)*
bit-xor ::= bit-and (" xor" op-end bit-and)*
bit-and ::= equality (" &" op-end equality)*
equality ::= comparison ((" ==" | " !=") op-end comparison)?
comparison ::= range-expr ((" <=" | " >=" | " <" | " >") op-end range-expr | " is " is-target)?
is-target ::= "null" | ident ("." ident)? ("(" bind-pat (", " bind-pat)* ")")?
range-expr ::= int-dots cast-expr | cast-expr (".." cast-expr)?
cast-expr ::= shift (" as " type-expr)?
shift ::= additive ((" <<" | " >>>" | " >>") op-end additive)*
additive ::= multiplicative ((" +" | " -") op-end multiplicative)*
multiplicative ::= unary ((" *" | " /" | " %") op-end unary)*
unary ::= ("-" | "!" | "~") unary | power
power ::= postfix-expr (" ^" op-end unary)?

# A line that ends with an operator continues on the next line.
op-end ::= " " | eol blank

postfix-expr ::= primary (call-suffix | index-suffix | field-suffix)*
call-suffix ::= "(" blank arg-list? blank ")"
arg-list ::= arg (item-sep arg)* item-sep?
arg ::= "..." expr | "mut " ident | expr
index-suffix ::= "[" index-item (", " index-item)* "]"
index-item ::= expr? ":" expr? | expr
field-suffix ::= "." name

primary ::= number | string-lit | "true" | "false" | "null" | list-lit | record-lit | "(" blank expr blank ")" | ident

list-lit ::= "[" blank (list-elem (item-sep list-elem)* item-sep?)? blank "]"
list-elem ::= "..." expr | expr
record-lit ::= "{" blank (rec-field (item-sep rec-field)* item-sep?)? blank "}"
rec-field ::= "..." expr | name ": " expr | ident

# 5. Destructuring patterns -----------------------------------------------

bind-pat ::= ident | rec-bind | list-bind
rec-bind ::= "{" blank (rec-bind-field (item-sep rec-bind-field)* item-sep?)? blank "}"
rec-bind-field ::= "..." ident | name ": " bind-pat (" = " expr)? | ident (" = " expr)?
list-bind ::= "[" blank (list-bind-elem (item-sep list-bind-elem)* item-sep?)? blank "]"
list-bind-elem ::= "..." ident | bind-pat (" = " expr)?


# 6. Literals ----------------------------------------------------------------

number ::= (dec-lit | float-lit | int-lit) unit-suffix?
unit-suffix ::= "<" unit-expr ">"
int-dots ::= digits ".."
int-lit ::= "0x" [0-9a-fA-F] [0-9a-fA-F_]* | "0b" [01] [01_]* | digits
float-lit ::= digits "." digits exponent? | digits exponent
dec-lit ::= (digits "." digits | digits) [dD]
digits ::= [0-9] ([0-9_]* [0-9])?
exponent ::= [eE] [+-]? [0-9]+

string-lit ::= "`" str-char* "`"
str-char ::= [^`\\{] | escape | interp
escape ::= "\\" [`\\nrt{}0"'] | "\\u{" [0-9a-fA-F]+ "}"
interp ::= "{" expr "}"

# 7. Lexical -----------------------------------------------------------------

ident ::= [a-zA-Z_] [a-zA-Z0-9_]*
name ::= [a-zA-Z_] [a-zA-Z0-9_]*

item-sep ::= "," blank | eol blank
stmt-sep ::= eol blank
eol ::= [ \t]* ("//" [^\n]*)? "\r"? "\n"
blank ::= ([ \t\r\n] | "//" [^\n]*)*
```

## Verification

Run `prpl fmt --check <file.prpl>` to verify canonical grammar compliance.
Run `python3 scripts/verify_docs_excellence.py --section manual` to confirm grammar sync.
