" Vim syntax file for PRPL
" Language:   PRPL
" Maintainer: Radoslav Sandov (https://sndv.xyz)
" License:    MIT

if exists("b:current_syntax")
  finish
endif

let s:cpo_save = &cpo
set cpo&vim

" Keywords
syntax keyword prplKeyword      use export type struct enum fn extern const let mut test prove proof contract
syntax keyword prplConditional  if else match is
syntax keyword prplRepeat       for in while forever cap skip stop
syntax keyword prplControl      return yield defer exit assert or as xor
syntax keyword prplBoolean      true false
syntax keyword prplConstant     null auto
syntax keyword prplType         int float text bool void u64 Data Ring Board
syntax keyword prplTodo         contained TODO FIXME XXX NOTE HACK

" Decorators
syntax match prplDecorator      /@[a-zA-Z_][a-zA-Z0-9_]*/

" User-defined PascalCase types
syntax match prplUserType       /\<\u[a-zA-Z0-9_]*\>/

" Function declarations and calls
syntax match prplFunction       /\<\%(fn\s\+\)\@<=[a-zA-Z_][a-zA-Z0-9_]*\>/
syntax match prplFunctionCall   /\<\l[a-zA-Z0-9_]*\ze\s*(/

" Numbers: hex, binary, octal, float/decimal, integer, and unit suffixes (e.g. 32<MB>, 100<ms>)
syntax match prplNumberHex      /\<0[xX][0-9a-fA-F][0-9a-fA-F_]*\>/
syntax match prplNumberBin      /\<0[bB][01][01_]*\>/
syntax match prplNumberOct      /\<0[oO][0-7][0-7_]*\>/
syntax match prplNumberFloat    /\<\d[0-9_]*\.\d[0-9_]*\%([eE][+-]\?\d\+\)\?[dD]\?\>/
syntax match prplNumberFloat    /\<\d[0-9_]*[eE][+-]\?\d\+\>/
syntax match prplNumberInt      /\<\d[0-9_]*[dD]\?\>/
syntax match prplUnit           /\%([0-9dD]\)\@<=<[a-zA-Z0-9_/*^+-]\+>/

" Operators
syntax match prplOperator       /|>\|\.\.\.\|\.\.=\|\.\.\|=>\|<<<\|>>>\|<<\|>>\|==\|!=\|<=\|>=\|&&\|||\|+=\|-=\|\*=\|\/=\|[+\-*/%^=<>!?:~&|]/

" Escapes and unified backtick strings with {expr} interpolation
syntax match  prplEscape        contained /\\\%(u{\x\+}\|.\)/
syntax region prplInterpolation contained matchgroup=prplInterpDelim start=/{/ end=/}/
      \ contains=prplKeyword,prplConditional,prplRepeat,prplControl,prplBoolean,prplConstant,prplType,prplUserType,prplFunctionCall,prplNumberHex,prplNumberBin,prplNumberOct,prplNumberFloat,prplNumberInt,prplUnit,prplOperator,prplString,prplInterpolation
syntax region prplString        start=+`+ skip=+\\.+ end=+`+
      \ contains=prplEscape,prplInterpolation

" Comments (/// doc, // line, /* ... */ block)
syntax region prplDocComment    start=+///+ end=/$/ contains=prplTodo,@Spell
syntax region prplLineComment   start=+//+ end=/$/ contains=prplTodo,@Spell
syntax region prplBlockComment  start=+/\*+ end=+\*/+ contains=prplTodo,@Spell

" Highlight links
highlight default link prplKeyword      Keyword
highlight default link prplConditional  Conditional
highlight default link prplRepeat       Repeat
highlight default link prplControl      Statement
highlight default link prplBoolean      Boolean
highlight default link prplConstant     Constant
highlight default link prplType         Type
highlight default link prplUserType     Type
highlight default link prplDecorator    PreProc
highlight default link prplFunction     Function
highlight default link prplFunctionCall Function
highlight default link prplNumberHex    Number
highlight default link prplNumberBin    Number
highlight default link prplNumberOct    Number
highlight default link prplNumberFloat  Float
highlight default link prplNumberInt    Number
highlight default link prplUnit         Type
highlight default link prplOperator     Operator
highlight default link prplEscape       SpecialChar
highlight default link prplInterpDelim  Delimiter
highlight default link prplString       String
highlight default link prplDocComment   SpecialComment
highlight default link prplLineComment  Comment
highlight default link prplBlockComment Comment
highlight default link prplTodo         Todo

let b:current_syntax = "prpl"

let &cpo = s:cpo_save
unlet s:cpo_save
