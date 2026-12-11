"""PRPL parser. Builds the AST for the grammar in prpl.gbnf (S-SYN-1), with loose spacing (S-SYN-3)."""

from .lexer import lex
from .errors import CompileError


class N:
    """An AST node. `kind` names the node. Other fields are set by keyword."""

    def __init__(self, kind, line, **kw):
        self.kind, self.line = kind, line
        self.__dict__.update(kw)

    def __repr__(self):
        fields = {k: v for k, v in self.__dict__.items() if k not in ("kind", "line")}
        return f"{self.kind}{fields}"


ASSIGN_OPS = {"=", "+=", "-=", "*=", "/="}


class Parser:
    def __init__(self, toks, file=None):
        self.t, self.i, self.file = toks, 0, file

    # ---- helpers
    def peek(self, k=0):
        return self.t[min(self.i + k, len(self.t) - 1)]

    def next(self):
        tok = self.t[self.i]
        self.i += 1
        return tok

    def at(self, kind, val=None, k=0):
        tok = self.peek(k)
        return tok.kind == kind and (val is None or tok.val == val)

    def op(self, val, k=0):
        return self.at("OP", val, k)

    def kw(self, val, k=0):
        return self.at("KW", val, k)

    def err(self, tok, msg=None, why="The grammar does not allow this here.", fix="Check this line against PRPL-Syntax."):
        shown = tok.val if tok.val is not None else ("text" if tok.kind == "STR" else tok.kind)
        if tok.kind == "NL":
            shown = "end of line"
        raise CompileError("E001", tok.line, msg or f"unexpected {shown!r}", why, fix, file=self.file)

    def expect_op(self, val):
        if not self.op(val):
            self.err(self.peek(), f"expected {val!r}")
        return self.next()

    def expect_kw(self, val):
        if not self.kw(val):
            self.err(self.peek(), f"expected {val!r}")
        return self.next()

    def name(self, allow_kw=False):
        tok = self.peek()
        if tok.kind == "NAME" or (allow_kw and tok.kind == "KW"):
            return self.next().val
        if tok.kind == "KW":
            self.err(tok, f"{tok.val} is a keyword", "Keywords cannot be names.", f"Choose another name, such as {tok.val}_value.")
        self.err(tok, "expected a name")

    def skip_nl(self):
        while self.at("NL"):
            self.next()

    def end_stmt(self):
        if self.at("NL"):
            self.skip_nl()
        elif not (self.op("}") or self.at("EOF")):
            self.err(self.peek(), why="Each statement must end the line.", fix="Put the next statement on a new line.")

    def sep(self, close):
        """Separator in lists, records, args: comma or new line."""
        if self.op(","):
            self.next()
            self.skip_nl()
            return True
        if self.at("NL"):
            self.skip_nl()
            return not self.op(close)
        return False

    # ---- program
    def program(self):
        items = []
        self.skip_nl()
        while not self.at("EOF"):
            items.append(self.top_item())
            self.end_stmt()
        return N("Program", 1, items=items, file=self.file)

    def decorators(self):
        decs = []
        while self.op("@"):
            line = self.next().line
            name = self.name()
            args = []
            if self.op("("):
                args = self.call_args()
            decs.append(N("Decorator", line, name=name, args=args))
            if not self.at("NL"):
                self.err(self.peek(), why="A decorator goes on its own line.", fix="Put the declaration on the next line.")
            self.skip_nl()
        return decs

    def top_item(self):
        decs = self.decorators()
        tok = self.peek()
        if self.kw("use"):
            self.next()
            path = self.string_literal()
            alias = None
            if self.kw("as"):
                self.next()
                alias = self.name()
            return N("Use", tok.line, path=path, alias=alias)
        export = False
        if self.kw("export"):
            self.next()
            export = True
        if self.kw("type"):
            return self.type_decl(decs, export)
        if self.kw("enum"):
            return self.enum_decl(decs, export)
        if self.kw("fn"):
            return self.fn_decl(decs, export)
        if self.kw("extern"):
            self.next()
            return self.fn_decl(decs, export, extern=True)
        if self.kw("test") or self.kw("prove"):
            kind = self.next().val
            name_tok = self.peek()
            if kind == "test" and name_tok.kind == "STR" and self.kw("for", 1):
                # S-TST-7: one test per case. The name may use the case: "apply {c.label}"
                name_expr = self.primary()
                name = "".join(p if isinstance(p, str) else "{" + name_tok.parts[i][1] + "}" for i, p in enumerate(name_expr.parts))
                self.next()  # for
                pat = self.bind_pattern()
                if not self.kw("in"):
                    self.err(self.peek(), "expected `in` after the case name")
                self.next()
                cases = self.expr()
                body = self.block()
                end_line = self.t[self.i - 1].line
                return N(
                    "Test", tok.line, name=name, name_expr=name_expr, pat=pat, cases=cases, body=body, decorators=decs, end_line=end_line
                )
            name = self.string_literal()
            body = self.block()
            end_line = self.t[self.i - 1].line
            return N(
                "Test" if kind == "test" else "Prove",
                tok.line,
                name=name,
                body=body,
                decorators=decs,
                end_line=end_line,
                name_expr=None,
                pat=None,
                cases=None,
            )
        if export:
            if self.kw("let"):
                node = self.stmt()
                node.export = True
                return node
            self.err(self.peek(), "export needs a declaration")
        node = self.stmt()
        node.decorators = decs
        return node

    def string_literal(self):
        tok = self.peek()
        if tok.kind != "STR" or len(tok.parts) != 1 or not isinstance(tok.parts[0], str):
            self.err(tok, "expected plain text in quotes")
        self.next()
        return tok.parts[0]

    def type_params(self):
        params = []
        if self.op("<"):
            self.next()
            while True:
                line = self.peek().line
                name = self.name()
                vtype = None
                if self.op(":"):
                    self.next()
                    vtype = self.type_expr()
                params.append(N("TParam", line, name=name, vtype=vtype))
                if self.op(","):
                    self.next()
                    continue
                break
            self.expect_op(">")
        return params

    def type_decl(self, decs, export):
        line = self.next().line
        name = self.name()
        params = self.type_params()
        self.expect_op("=")
        self.skip_nl()
        t = self.type_expr()
        return N("TypeDecl", line, name=name, params=params, type=t, export=export, decorators=decs, end_line=self.t[self.i - 1].line)

    def enum_decl(self, decs, export):
        line = self.next().line
        name = self.name()
        params = self.type_params()
        self.expect_op("{")
        self.skip_nl()
        variants = []
        while not self.op("}"):
            vline = self.peek().line
            vname = self.name()
            types = []
            if self.op("("):
                self.next()
                while not self.op(")"):
                    types.append(self.type_expr())
                    if self.op(","):
                        self.next()
                self.expect_op(")")
            variants.append(N("Variant", vline, name=vname, types=types))
            if not self.sep("}"):
                break
        self.expect_op("}")
        return N(
            "EnumDecl", line, name=name, params=params, variants=variants, export=export, decorators=decs, end_line=self.t[self.i - 1].line
        )

    def fn_decl(self, decs, export, extern=False):
        line = self.expect_kw("fn").line
        name = self.name()
        tparams = self.type_params()
        self.expect_op("(")
        self.skip_nl()
        params = []
        while not self.op(")"):
            params.append(self.param())
            if not self.sep(")"):
                break
        self.expect_op(")")
        ret = err = None
        is_gen = False
        if self.op(":"):
            self.next()
            if self.kw("yield"):
                self.next()
                is_gen = True
            ret = self.type_expr()
            if self.kw("or"):
                self.next()
                err = self.type_expr()
        body = None
        end_line = line
        if not extern:
            body = self.block()
            end_line = self.t[self.i - 1].line
        return N(
            "FnDecl",
            line,
            name=name,
            tparams=tparams,
            params=params,
            ret=ret,
            err=err,
            is_gen=is_gen,
            body=body,
            export=export,
            decorators=decs,
            extern=extern,
            end_line=end_line,
        )

    def param(self):
        line = self.peek().line
        if self.op("..."):
            self.next()
            name = self.name()
            self.expect_op(":")
            return N(
                "Param", line, pat=N("PName", line, name=name), type=self.type_expr(), optional=False, default=None, mut=False, rest=True
            )
        mut = False
        if self.kw("mut"):
            self.next()
            mut = True
        pat = self.bind_pattern()
        optional = False
        if self.op("?"):
            self.next()
            optional = True
        self.expect_op(":")
        t = self.type_expr()
        default = None
        if self.op("="):
            self.next()
            default = self.expr()
        return N("Param", line, pat=pat, type=t, optional=optional, default=default, mut=mut, rest=False)

    # ---- types
    def type_expr(self):
        t = self.type_inter()
        if self.op("|"):
            ts = [t]
            while self.op("|"):
                self.next()
                ts.append(self.type_inter())
            t = N("TUnion", ts[0].line, types=ts)
        return t

    def type_inter(self):
        t = self.type_postfix()
        if self.op("&"):
            ts = [t]
            while self.op("&"):
                self.next()
                ts.append(self.type_postfix())
            t = N("TInter", ts[0].line, types=ts)
        return t

    def type_postfix(self):
        t = self.type_atom()
        while True:
            if self.op("[") and self.op("]", 1):
                self.next()
                self.next()
                t = N("TList", t.line, elem=t)
            elif self.op("["):
                self.next()
                dims = []
                while not self.op("]"):
                    tok = self.next()
                    dims.append(tok.val)
                    if self.op(","):
                        self.next()
                self.expect_op("]")
                t = N("TArray", t.line, elem=t, dims=dims)
            elif self.op("?"):
                self.next()
                t = N("TOpt", t.line, inner=t)
            elif self.op("("):
                self.next()
                lo = self.limit()
                self.expect_op(",")
                hi = self.limit()
                msg = None
                if self.op(","):
                    self.next()
                    msg = self.string_literal()
                self.expect_op(")")
                t = N("TLimits", t.line, base=t, lo=lo, hi=hi, msg=msg)
            elif self.at("NAME", "check") and self.op("(", 1):
                self.next()
                self.next()
                fn = self.expr()
                self.expect_op(",")
                msg = self.string_literal()
                self.expect_op(")")
                t = N("TCheck", t.line, base=t, fn=fn, msg=msg)
            else:
                return t

    def limit(self):
        tok = self.peek()
        if self.op("-"):
            self.next()
            return -self.next().val
        if tok.kind == "NUM":
            return self.next().val
        if tok.kind == "NAME":
            self.next()
            return None if tok.val == "_" else ("param", tok.val)
        self.err(tok, "expected a number or _ in limits")

    def type_atom(self):
        tok = self.peek()
        if self.kw("fn"):
            self.next()
            self.expect_op("(")
            params = []
            while not self.op(")"):
                params.append(self.type_expr())
                if self.op(","):
                    self.next()
            self.expect_op(")")
            ret = err = None
            if self.op(":"):
                self.next()
                ret = self.type_expr()
                if self.kw("or"):
                    self.next()
                    err = self.type_expr()
            return N("TFn", tok.line, params=params, ret=ret, err=err)
        if self.op("{"):
            return self.record_type()
        if self.op("("):
            self.next()
            t = self.type_expr()
            self.expect_op(")")
            return t
        if self.kw("null"):
            self.next()
            return N("TName", tok.line, name="null", qual=None, args=[])
        name = self.name()
        qual = None
        if self.op(".") and self.at("NAME", k=1):
            self.next()
            qual, name = name, self.name()
        args = []
        if self.op("<"):
            self.next()
            unit_ctx = name in ("float", "f32", "f64", "f16", "bf16")
            while True:
                args.append(self.unit_arg() if unit_ctx else self.type_arg())
                if self.op(","):
                    self.next()
                    continue
                break
            self.expect_op(">")
        return N("TName", tok.line, name=name, qual=qual, args=args)

    def type_arg(self):
        tok = self.peek()
        if tok.kind == "NUM" or self.op("-"):
            neg = 1
            if self.op("-"):
                self.next()
                neg = -1
            return N("TLit", tok.line, value=neg * self.next().val)
        if tok.kind == "STR":
            return N("TLit", tok.line, value=self.string_literal())
        return self.type_expr()

    def unit_arg(self):
        line = self.peek().line
        dims, sign = {}, 1
        while True:
            tok = self.next()
            if tok.kind == "NAME":
                base = tok.val
            elif tok.kind == "NUM" and tok.val == 1:
                base = None
            else:
                self.err(tok, "expected a unit name")
            power = 1
            if self.op("^"):
                self.next()
                neg = 1
                if self.op("-"):
                    self.next()
                    neg = -1
                power = neg * self.next().val
            if base:
                dims[base] = dims.get(base, 0) + sign * power
            if self.op("*") or self.op("/"):
                sign = 1 if self.next().val == "*" else -1
                continue
            break
        return N("TUnit", line, dims={k: v for k, v in dims.items() if v})

    def record_type(self):
        line = self.expect_op("{").line
        self.skip_nl()
        fields = []
        while not self.op("}"):
            fline = self.peek().line
            if self.op("..."):
                self.next()
                fields.append(N("TSpread", fline, type=self.type_atom()))
            else:
                fname = self.name(allow_kw=True)
                optional = False
                if self.op("?"):
                    self.next()
                    optional = True
                self.expect_op(":")
                t = self.type_expr()
                default = None
                if self.op("="):
                    self.next()
                    default = self.expr()
                fields.append(N("TField", fline, name=fname, type=t, optional=optional, default=default))
            if not self.sep("}"):
                break
        self.expect_op("}")
        return N("TRecord", line, fields=fields)

    # ---- patterns
    def bind_pattern(self):
        tok = self.peek()
        if self.op("{"):
            self.next()
            self.skip_nl()
            fields = []
            while not self.op("}"):
                fline = self.peek().line
                if self.op("..."):
                    self.next()
                    fields.append(N("PRest", fline, name=self.name()))
                else:
                    key = self.name(allow_kw=True)
                    sub = N("PName", fline, name=key)
                    if self.op(":"):
                        self.next()
                        sub = self.bind_pattern()
                    elif self.peek(-1).kind == "KW":
                        self.err(
                            self.peek(-1),
                            f"{key} is a keyword",
                            "A keyword field needs a new name here.",
                            f"Write {{ {key}: {key}_value }}.",
                        )
                    default = None
                    if self.op("="):
                        self.next()
                        default = self.expr()
                    fields.append(N("PField", fline, key=key, pat=sub, default=default))
                if not self.sep("}"):
                    break
            self.expect_op("}")
            return N("PRecord", tok.line, fields=fields)
        if self.op("["):
            self.next()
            self.skip_nl()
            elems = []
            while not self.op("]"):
                eline = self.peek().line
                if self.op("..."):
                    self.next()
                    elems.append(N("PRest", eline, name=self.name()))
                else:
                    sub = self.bind_pattern()
                    default = None
                    if self.op("="):
                        self.next()
                        default = self.expr()
                    elems.append(N("PElem", eline, pat=sub, default=default))
                if not self.sep("]"):
                    break
            self.expect_op("]")
            return N("PList", tok.line, elems=elems)
        return N("PName", tok.line, name=self.name())

    # ---- statements
    def block(self):
        line = self.expect_op("{").line
        self.skip_nl()
        stmts = []
        while not self.op("}"):
            if self.at("EOF"):
                self.err(self.peek(), "block has no closing brace", fix="Add } at the end of the block.")
            decs = self.decorators()
            s = self.stmt()
            s.decorators = decs
            stmts.append(s)
            self.end_stmt()
        end = self.next().line
        return N("Block", line, stmts=stmts, end_line=end)

    def stmt(self):
        tok = self.peek()
        if self.kw("let"):
            self.next()
            mut = False
            if self.kw("mut"):
                self.next()
                mut = True
            pat = self.bind_pattern()
            t = None
            if self.op(":"):
                self.next()
                t = self.type_expr()
            self.expect_op("=")
            value = self.expr()
            return N("Let", tok.line, pat=pat, mut=mut, type=t, value=value, export=False)
        if self.kw("if"):
            return self.if_stmt()
        if self.kw("return"):
            self.next()
            value = None if self.at_stmt_end() else self.expr()
            return N("Return", tok.line, value=value)
        if self.kw("yield"):
            self.next()
            return N("Yield", tok.line, value=self.expr())
        if self.kw("defer"):
            self.next()
            return N("Defer", tok.line, expr=self.expr())
        if self.kw("exit"):
            self.next()
            value = None if self.at_stmt_end() else self.expr()
            return N("Exit", tok.line, value=value)
        if self.kw("skip"):
            self.next()
            return N("Skip", tok.line)
        if self.kw("stop"):
            self.next()
            return N("Stop", tok.line)
        if self.kw("for"):
            return self.for_expr()
        e = self.expr()
        if self.at("OP") and self.peek().val in ASSIGN_OPS:
            op = self.next().val
            value = self.expr()
            if e.kind not in ("Name", "Field", "Index"):
                self.err(tok, "cannot assign here", "Only names, fields, and items can change.", "Assign to a name.")
            return N("Assign", tok.line, target=e, op=op, value=value)
        return N("ExprStmt", tok.line, expr=e)

    def at_stmt_end(self):
        return self.at("NL") or self.op("}") or self.at("EOF") or self.op(")") or self.op(",")

    def if_stmt(self):
        line = self.expect_kw("if").line
        cond = self.expr()
        then = self.block()
        els = None
        if self.kw("else"):
            self.next()
            els = self.if_stmt() if self.kw("if") else self.block()
        return N("If", line, cond=cond, then=then, els=els)

    def for_expr(self):
        line = self.expect_kw("for").line
        if self.op("{") and not self.pattern_then_in():
            return N("For", line, form="forever", pat=None, iter=None, cap=None, cond=None, body=self.block())
        if self.pattern_then_in():
            pat = self.bind_pattern()
            self.expect_kw("in")
            it = self.expr()
            cap = None
            if self.kw("cap"):
                self.next()
                tok = self.next()
                if tok.kind == "NAME" and tok.val == "auto":
                    cap = "auto"
                elif tok.kind == "NUM" and isinstance(tok.val, int) and tok.val > 0:
                    cap = tok.val
                else:
                    self.err(tok, "cap needs a positive number or auto")
            return N("For", line, form="each", pat=pat, iter=it, cap=cap, cond=None, body=self.block())
        cond = self.expr()
        return N("For", line, form="cond", pat=None, iter=None, cap=None, cond=cond, body=self.block())

    def pattern_then_in(self):
        """True when the tokens after `for` are a binding pattern followed by `in`."""
        j = self.i
        tok = self.t[j]
        if tok.kind == "NAME":
            return self.t[j + 1].kind == "KW" and self.t[j + 1].val == "in"
        if tok.kind == "OP" and tok.val in "{[":
            depth = 0
            while j < len(self.t):
                tk = self.t[j]
                if tk.kind == "OP" and tk.val in "{[(":
                    depth += 1
                elif tk.kind == "OP" and tk.val in "}])":
                    depth -= 1
                    if depth == 0:
                        nxt = self.t[j + 1]
                        return nxt.kind == "KW" and nxt.val == "in"
                elif tk.kind == "NL" and depth == 1 and tok.val == "{" and j == self.i + 1:
                    return False
                j += 1
        return False

    # ---- expressions
    def expr(self):
        if self.lambda_start():
            return self.lambda_expr()
        if self.kw("for"):
            f = self.for_expr()
            f.as_value = True
            return f
        return self.or_expr()

    def lambda_start(self):
        if self.at("NAME") and self.op("=>", 1):
            return True
        if self.op("("):
            depth, j = 0, self.i
            while j < len(self.t):
                tk = self.t[j]
                if tk.kind == "OP" and tk.val in "([{":
                    depth += 1
                elif tk.kind == "OP" and tk.val in ")]}":
                    depth -= 1
                    if depth == 0:
                        return self.t[j + 1].kind == "OP" and self.t[j + 1].val == "=>"
                elif tk.kind == "EOF":
                    return False
                j += 1
        return False

    def lambda_expr(self):
        line = self.peek().line
        params = []
        if self.at("NAME"):
            params.append(
                N("Param", line, pat=N("PName", line, name=self.next().val), type=None, optional=False, default=None, mut=False, rest=False)
            )
        else:
            self.expect_op("(")
            while not self.op(")"):
                pline = self.peek().line
                pat = self.bind_pattern()
                t = None
                if self.op(":"):
                    self.next()
                    t = self.type_expr()
                params.append(N("Param", pline, pat=pat, type=t, optional=False, default=None, mut=False, rest=False))
                if self.op(","):
                    self.next()
            self.expect_op(")")
        self.expect_op("=>")
        body = self.block() if self.op("{") else self.expr()
        return N("Lambda", line, params=params, body=body)

    def or_expr(self):
        e = self.pipe_expr()
        if not self.kw("or"):
            return e
        alts, action = [], None
        while self.kw("or"):
            line = self.next().line
            if self.kw("return"):
                self.next()
                action = N("Return", line, value=None if self.at_stmt_end() else self.expr())
                break
            if self.kw("exit"):
                self.next()
                action = N("Exit", line, value=None if self.at_stmt_end() else self.expr())
                break
            if self.kw("skip"):
                self.next()
                action = N("Skip", line)
                break
            if self.kw("stop"):
                self.next()
                action = N("Stop", line)
                break
            alts.append(self.pipe_expr())
        return N("Or", e.line, value=e, alts=alts, action=action)

    def pipe_expr(self):
        e = self.binary(0)
        while self.op("|>"):
            line = self.next().line
            r = self.binary(0)
            if r.kind == "Name":
                r = N("Call", r.line, fn=r, args=[])
            if r.kind != "Call":
                self.err(self.peek(), "a pipeline step must be a call", "x |> f(y) means f(x, y).", "Write a call after |>.")
            e = N("Call", line, fn=r.fn, args=[e] + r.args)
        return e

    LEVELS = [["||"], ["&&"], ["==", "!="], ["<", "<=", ">", ">=", "is"], [".."], ["as"], ["+", "-"], ["*", "/", "%"]]

    def binary(self, level):
        if level == len(self.LEVELS):
            return self.unary()
        ops = self.LEVELS[level]
        left = self.binary(level + 1)
        count = 0
        while True:
            tok = self.peek()
            if "is" in ops and self.kw("is"):
                self.next()
                left = N("Is", tok.line, value=left, target=self.is_target())
                count += 1
            elif "as" in ops and self.kw("as"):
                self.next()
                left = N("As", tok.line, value=left, type=self.type_expr())
                return left
            elif tok.kind == "OP" and tok.val in ops:
                self.next()
                if tok.val in ("<", "<=", ">", ">=", "==", "!=", ".."):
                    count += 1
                right = self.binary(level + 1)
                kind = "Range" if tok.val == ".." else "Bin"
                left = N(kind, tok.line, op=tok.val, left=left, right=right)
            else:
                return left
            if count > 1:
                self.err(tok, "comparisons cannot chain", "a < b < c is not allowed.", "Write a < b && b < c.")

    def is_target(self):
        tok = self.peek()
        if self.kw("null"):
            self.next()
            return N("IsNull", tok.line)
        name = self.name()
        if self.op("."):
            self.next()
            variant = self.name()
            binds = []
            if self.op("("):
                self.next()
                while not self.op(")"):
                    binds.append(self.bind_pattern())
                    if self.op(","):
                        self.next()
                self.expect_op(")")
            return N("IsVariant", tok.line, enum=name, variant=variant, binds=binds)
        return N("IsType", tok.line, type=name)

    def unary(self):
        tok = self.peek()
        if self.op("-") or self.op("!"):
            self.next()
            return N("Unary", tok.line, op=tok.val, value=self.unary())
        return self.power()

    def power(self):
        base = self.postfix()
        if self.op("^"):
            tok = self.next()
            return N("Bin", tok.line, op="^", left=base, right=self.unary())
        return base

    def postfix(self):
        e = self.primary()
        while True:
            tok = self.peek()
            if self.op("("):
                e = N("Call", tok.line, fn=e, args=self.call_args())
            elif self.op("["):
                self.next()
                items = []
                while True:
                    items.append(self.index_item())
                    if self.op(","):
                        self.next()
                        continue
                    break
                self.expect_op("]")
                e = N("Index", tok.line, value=e, items=items)
            elif self.op("."):
                self.next()
                e = N("Field", tok.line, value=e, name=self.name(allow_kw=True))
            else:
                return e

    def index_item(self):
        tok = self.peek()
        lo = hi = None
        if self.op(":"):
            self.next()
            if not (self.op(",") or self.op("]")):
                hi = self.or_expr()
            return N("Slice", tok.line, lo=lo, hi=hi)
        e = self.or_expr()
        if self.op(":"):
            self.next()
            if not (self.op(",") or self.op("]")):
                hi = self.or_expr()
            return N("Slice", tok.line, lo=e, hi=hi)
        return e

    def call_args(self):
        self.expect_op("(")
        self.skip_nl()
        args = []
        while not self.op(")"):
            if self.op("..."):
                line = self.next().line
                args.append(N("Spread", line, value=self.expr()))
            else:
                args.append(self.expr())
            if not self.sep(")"):
                break
        self.skip_nl()
        self.expect_op(")")
        return args

    def primary(self):
        tok = self.peek()
        if tok.kind == "NUM":
            self.next()
            return N("Num", tok.line, value=tok.val, unit=tok.unit)
        if tok.kind == "STR":
            self.next()
            parts = []
            for p in tok.parts:
                if isinstance(p, str):
                    parts.append(p)
                else:
                    sub = Parser(lex(p[1], p[2]), self.file)
                    sub.skip_nl()
                    e = sub.expr()
                    sub.skip_nl()
                    if not sub.at("EOF"):
                        sub.err(sub.peek(), "bad value inside text")
                    parts.append(e)
            return N("Str", tok.line, parts=parts)
        if self.kw("true") or self.kw("false"):
            self.next()
            return N("Bool", tok.line, value=tok.val == "true")
        if self.kw("null"):
            self.next()
            return N("Null", tok.line)
        if self.op("["):
            self.next()
            self.skip_nl()
            elems = []
            while not self.op("]"):
                if self.op("..."):
                    line = self.next().line
                    elems.append(N("Spread", line, value=self.expr()))
                else:
                    elems.append(self.expr())
                if not self.sep("]"):
                    break
            self.skip_nl()
            self.expect_op("]")
            return N("List", tok.line, elems=elems)
        if self.op("{"):
            self.next()
            self.skip_nl()
            fields = []
            while not self.op("}"):
                fline = self.peek().line
                if self.op("..."):
                    self.next()
                    fields.append(N("Spread", fline, value=self.expr()))
                else:
                    key = self.name(allow_kw=True)
                    if self.op(":"):
                        self.next()
                        fields.append(N("RField", fline, key=key, value=self.expr()))
                    else:
                        fields.append(N("RField", fline, key=key, value=N("Name", fline, name=key)))
                if not self.sep("}"):
                    break
            self.skip_nl()
            self.expect_op("}")
            return N("Record", tok.line, fields=fields)
        if self.op("("):
            self.next()
            self.skip_nl()
            e = self.expr()
            self.skip_nl()
            self.expect_op(")")
            return e
        if tok.kind == "NAME":
            self.next()
            return N("Name", tok.line, name=tok.val)
        if tok.kind == "KW":
            self.err(tok, f"{tok.val} cannot start a value here", "Keywords have fixed places.", "Check the syntax table for this keyword.")
        self.err(tok)


def parse(src, file=None):
    try:
        return Parser(lex(src), file).program()
    except CompileError as e:
        e.file = e.file or file
        raise
