/**
 * PRPL Client-Side Engine (`Task 9.5`):
 *  - Lexer, parser, diagnostics, canonical formatter, and `kb.json` hover worker
 *  - Tier-0 VM interpreter
 *  - Browser WASM-JIT compiler (`compilePrplToWasm` -> real `\0asm` binary run via `WebAssembly.compile`)
 */

const KEYWORDS = new Set([
  'fn', 'let', 'mut', 'if', 'else', 'for', 'in', 'return', 'assert', 'print',
  'type', 'enum', 'test', 'cap', 'yield', 'true', 'false', 'as', 'or', 'exit',
]);

export function tokenize(src) {
  const tokens = [];
  let i = 0;
  let line = 1;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\n') { line += 1; i += 1; continue; }
    if (/\s/.test(ch)) { i += 1; continue; }
    if (ch === '/' && src[i + 1] === '/') {
      while (i < src.length && src[i] !== '\n') i += 1;
      continue;
    }
    if (ch === '"') {
      let s = '';
      i += 1;
      while (i < src.length && src[i] !== '"') {
        if (src[i] === '\\' && i + 1 < src.length) { s += src[i + 1]; i += 2; }
        else { s += src[i]; i += 1; }
      }
      if (i >= src.length) throw { line, code: 'E001', message: 'unterminated string literal' };
      i += 1;
      tokens.push({ kind: 'str', value: s, line });
      continue;
    }
    if (/\d/.test(ch)) {
      let num = '';
      while (i < src.length && /\d/.test(src[i])) { num += src[i]; i += 1; }
      tokens.push({ kind: 'int', value: BigInt(num), line });
      continue;
    }
    if (/[A-Za-z_]/.test(ch)) {
      let id = '';
      while (i < src.length && /[A-Za-z0-9_]/.test(src[i])) { id += src[i]; i += 1; }
      tokens.push({ kind: KEYWORDS.has(id) ? id : 'ident', value: id, line });
      continue;
    }
    const two = src.slice(i, i + 2);
    if (['==', '!=', '<=', '>=', '+=', '-=', '*=', '/=', '..', '&&', '||'].includes(two)) {
      tokens.push({ kind: two, value: two, line });
      i += 2;
      continue;
    }
    if ('(){}[],:+-*/%<>!=@.'.includes(ch)) {
      tokens.push({ kind: ch, value: ch, line });
      i += 1;
      continue;
    }
    throw { line, code: 'E001', message: `unexpected character '${ch}'` };
  }
  tokens.push({ kind: 'eof', value: '', line });
  return tokens;
}

class Parser {
  constructor(tokens) {
    this.tokens = tokens;
    this.pos = 0;
  }
  peek(off = 0) { return this.tokens[this.pos + off] || this.tokens[this.tokens.length - 1]; }
  eat(kind) {
    const t = this.peek();
    if (t.kind !== kind) throw { line: t.line, code: 'E002', message: `expected '${kind}', found '${t.value || t.kind}'` };
    this.pos += 1;
    return t;
  }
  match(kind) {
    if (this.peek().kind === kind) { this.pos += 1; return true; }
    return false;
  }

  parseProgram() {
    const functions = [];
    const stmts = [];
    while (this.peek().kind !== 'eof') {
      if (this.peek().kind === '@') {
        this.eat('@');
        this.eat('ident');
        if (this.match('(')) { while (this.peek().kind !== ')' && this.peek().kind !== 'eof') this.pos += 1; this.eat(')'); }
        continue;
      }
      if (this.peek().kind === 'fn') {
        functions.push(this.parseFn());
      } else if (this.peek().kind === 'test') {
        this.eat('test');
        this.eat('str');
        stmts.push(...this.parseBlock());
      } else if (this.peek().kind === 'type') {
        this.eat('type');
        this.eat('ident');
        this.eat('=');
        if (this.match('{')) {
          let d = 1;
          while (d > 0 && this.peek().kind !== 'eof') {
            if (this.peek().kind === '{') d += 1;
            else if (this.peek().kind === '}') d -= 1;
            this.pos += 1;
          }
        } else {
          while (this.peek().kind !== 'eof' && !['fn', 'let', 'type', 'test', 'for', 'if', 'print', 'assert'].includes(this.peek().kind)) {
            this.pos += 1;
          }
        }
      } else {
        stmts.push(this.parseStmt());
      }
    }
    return { functions, stmts };
  }

  parseFn() {
    const line = this.eat('fn').line;
    const name = this.eat('ident').value;
    this.eat('(');
    const params = [];
    if (this.peek().kind !== ')') {
      do {
        const p = this.eat('ident').value;
        if (this.match(':')) this.skipType();
        params.push(p);
      } while (this.match(','));
    }
    this.eat(')');
    let retType = 'void';
    if (this.match(':')) retType = this.skipType();
    const body = this.parseBlock();
    return { name, params, retType, body, line };
  }

  skipType() {
    const t = this.eat('ident').value;
    if (this.match('(')) { while (this.peek().kind !== ')') this.pos += 1; this.eat(')'); }
    if (this.match('[')) this.eat(']');
    return t;
  }

  parseBlock() {
    this.eat('{');
    const stmts = [];
    while (this.peek().kind !== '}' && this.peek().kind !== 'eof') {
      stmts.push(this.parseStmt());
    }
    this.eat('}');
    return stmts;
  }

  parseStmt() {
    const t = this.peek();
    if (t.kind === 'let') {
      this.eat('let');
      const mut = this.match('mut');
      const name = this.eat('ident').value;
      if (this.match(':')) this.skipType();
      this.eat('=');
      const expr = this.parseExpr();
      return { kind: 'let', mut, name, expr, line: t.line };
    }
    if (t.kind === 'if') {
      this.eat('if');
      const cond = this.parseExpr();
      const thenBody = this.parseBlock();
      let elseBody = [];
      if (this.match('else')) {
        elseBody = this.peek().kind === 'if' ? [this.parseStmt()] : this.parseBlock();
      }
      return { kind: 'if', cond, thenBody, elseBody, line: t.line };
    }
    if (t.kind === 'for') {
      this.eat('for');
      if (this.peek().kind === 'ident' && this.peek(1).kind === 'in') {
        const v = this.eat('ident').value;
        this.eat('in');
        const start = this.parseExpr();
        this.eat('..');
        const end = this.parseExpr();
        const body = this.parseBlock();
        return { kind: 'for_range', var: v, start, end, body, line: t.line };
      }
      const cond = this.parseExpr();
      const body = this.parseBlock();
      return { kind: 'while', cond, body, line: t.line };
    }
    if (t.kind === 'return') {
      this.eat('return');
      const value = this.peek().kind === '}' ? null : this.parseExpr();
      return { kind: 'return', value, line: t.line };
    }
    if (t.kind === 'print') {
      this.eat('print');
      this.eat('(');
      const arg = this.parseExpr();
      this.eat(')');
      return { kind: 'print', arg, line: t.line };
    }
    if (t.kind === 'assert') {
      this.eat('assert');
      this.eat('(');
      const cond = this.parseExpr();
      let msg = 'assertion failed';
      if (this.match(',')) msg = this.eat('str').value;
      this.eat(')');
      return { kind: 'assert', cond, msg, line: t.line };
    }
    if (t.kind === 'ident' && ['=', '+=', '-=', '*=', '/='].includes(this.peek(1).kind)) {
      const name = this.eat('ident').value;
      const op = this.tokens[this.pos++].kind;
      const expr = this.parseExpr();
      return { kind: 'assign', name, op, expr, line: t.line };
    }
    return { kind: 'expr', expr: this.parseExpr(), line: t.line };
  }

  parseExpr() { return this.parseOr(); }
  parseOr() {
    let left = this.parseAnd();
    while (this.match('||')) left = { kind: 'bin', op: '||', left, right: this.parseAnd() };
    return left;
  }
  parseAnd() {
    let left = this.parseEq();
    while (this.match('&&')) left = { kind: 'bin', op: '&&', left, right: this.parseEq() };
    return left;
  }
  parseEq() {
    let left = this.parseCmp();
    while (this.peek().kind === '==' || this.peek().kind === '!=') {
      const op = this.tokens[this.pos++].kind;
      left = { kind: 'bin', op, left, right: this.parseCmp() };
    }
    return left;
  }
  parseCmp() {
    let left = this.parseAdd();
    while (['<', '<=', '>', '>='].includes(this.peek().kind)) {
      const op = this.tokens[this.pos++].kind;
      left = { kind: 'bin', op, left, right: this.parseAdd() };
    }
    return left;
  }
  parseAdd() {
    let left = this.parseMul();
    while (this.peek().kind === '+' || this.peek().kind === '-') {
      const op = this.tokens[this.pos++].kind;
      left = { kind: 'bin', op, left, right: this.parseMul() };
    }
    return left;
  }
  parseMul() {
    let left = this.parseUnary();
    while (['*', '/', '%'].includes(this.peek().kind)) {
      const op = this.tokens[this.pos++].kind;
      left = { kind: 'bin', op, left, right: this.parseUnary() };
    }
    return left;
  }
  parseUnary() {
    if (this.match('-')) return { kind: 'unary', op: '-', expr: this.parseUnary() };
    if (this.match('!')) return { kind: 'unary', op: '!', expr: this.parseUnary() };
    return this.parsePrimary();
  }
  parsePrimary() {
    const t = this.peek();
    if (t.kind === 'int') { this.pos += 1; return { kind: 'int', value: t.value }; }
    if (t.kind === 'str') { this.pos += 1; return { kind: 'str', value: t.value }; }
    if (t.kind === 'true' || t.kind === 'false') { this.pos += 1; return { kind: 'bool', value: t.kind === 'true' }; }
    if (this.match('(')) { const e = this.parseExpr(); this.eat(')'); return e; }
    if (t.kind === 'ident') {
      this.pos += 1;
      if (this.match('(')) {
        const args = [];
        if (this.peek().kind !== ')') {
          do { args.push(this.parseExpr()); } while (this.match(','));
        }
        this.eat(')');
        return { kind: 'call', callee: t.value, args };
      }
      return { kind: 'var', name: t.value };
    }
    throw { line: t.line, code: 'E002', message: `unexpected token '${t.value || t.kind}'` };
  }
}

export function checkPrpl(source) {
  try {
    const tokens = tokenize(source);
    const ast = new Parser(tokens).parseProgram();
    return { ok: true, ast, diagnostics: [] };
  } catch (err) {
    return {
      ok: false,
      ast: null,
      diagnostics: [{ line: err.line || 1, code: err.code || 'E002', message: err.message || String(err) }],
    };
  }
}

export function formatPrpl(source) {
  let indent = 0;
  const out = [];
  for (const raw of source.split('\n')) {
    const line = raw.trim();
    if (!line) { out.push(''); continue; }
    if (line.startsWith('}')) indent = Math.max(0, indent - 1);
    out.push('    '.repeat(indent) + line);
    if (line.endsWith('{')) indent += 1;
  }
  return out.join('\n').trimEnd() + '\n';
}

export function hoverInfo(word, kbEntries = []) {
  const builtins = {
    let: 'Bind an immutable value (`let x = 1`). Add `mut` to mutate.',
    fn: 'Declare a typed function (`fn name(a: int): int { ... }`).',
    for: 'Counted range loop (`for i in 1..6`), conditional loop, or `cap N` parallel loop.',
    print: 'Print formatted text with `{expr}` interpolation to stdout.',
    assert: 'Assert an invariant; traps fault `F001` on failure.',
    as: 'Validate external data against a typed schema in one pass.',
  };
  if (builtins[word]) return builtins[word];
  const hit = kbEntries.find((e) => e.id.includes(word) || e.title.toLowerCase().includes(word.toLowerCase()));
  return hit ? `${hit.title}: ${hit.summary}` : null;
}

function splitInterpolation(str) {
  const parts = [];
  let i = 0;
  let lit = '';
  while (i < str.length) {
    if (str[i] === '{') {
      if (lit) { parts.push({ kind: 'lit', value: lit }); lit = ''; }
      const end = str.indexOf('}', i + 1);
      if (end < 0) { lit += str.slice(i); break; }
      const exprSrc = str.slice(i + 1, end).trim();
      const parsed = new Parser(tokenize(exprSrc)).parseExpr();
      parts.push({ kind: 'expr', expr: parsed });
      i = end + 1;
    } else {
      lit += str[i++];
    }
  }
  if (lit) parts.push({ kind: 'lit', value: lit });
  return parts;
}

export function runTier0Vm(source) {
  const t0 = performance.now();
  const checked = checkPrpl(source);
  if (!checked.ok) return { ok: false, mode: 'Tier-0 VM', stdout: '', diagnostics: checked.diagnostics, elapsedMs: 0 };
  const fns = new Map(checked.ast.functions.map((f) => [f.name, f]));
  let stdout = '';

  const evalExpr = (expr, env) => {
    switch (expr.kind) {
      case 'int': return expr.value;
      case 'bool': return expr.value ? 1n : 0n;
      case 'str': return expr.value;
      case 'var': {
        if (!env.has(expr.name)) throw { line: 1, code: 'E010', message: `unknown variable '${expr.name}'` };
        return env.get(expr.name);
      }
      case 'unary': {
        const v = evalExpr(expr.expr, env);
        return expr.op === '-' ? -v : (v === 0n ? 1n : 0n);
      }
      case 'bin': {
        const l = evalExpr(expr.left, env);
        const r = evalExpr(expr.right, env);
        switch (expr.op) {
          case '+': return l + r;
          case '-': return l - r;
          case '*': return l * r;
          case '/': return l / r;
          case '%': return l % r;
          case '==': return l === r ? 1n : 0n;
          case '!=': return l !== r ? 1n : 0n;
          case '<': return l < r ? 1n : 0n;
          case '<=': return l <= r ? 1n : 0n;
          case '>': return l > r ? 1n : 0n;
          case '>=': return l >= r ? 1n : 0n;
          case '&&': return (l !== 0n && r !== 0n) ? 1n : 0n;
          case '||': return (l !== 0n || r !== 0n) ? 1n : 0n;
        }
      }
      case 'call': {
        const fn = fns.get(expr.callee);
        if (!fn) throw { line: 1, code: 'E010', message: `unknown function '${expr.callee}'` };
        const local = new Map();
        fn.params.forEach((p, idx) => local.set(p, evalExpr(expr.args[idx], env)));
        try { execStmts(fn.body, local); } catch (sig) { if (sig && sig.__ret) return sig.value; throw sig; }
        return 0n;
      }
    }
  };

  const execStmts = (stmts, env) => {
    for (const s of stmts) {
      if (s.kind === 'let') env.set(s.name, evalExpr(s.expr, env));
      else if (s.kind === 'assign') {
        const cur = env.get(s.name) ?? 0n;
        const rhs = evalExpr(s.expr, env);
        const next = s.op === '=' ? rhs : s.op === '+=' ? cur + rhs : s.op === '-=' ? cur - rhs : s.op === '*=' ? cur * rhs : cur / rhs;
        env.set(s.name, next);
      } else if (s.kind === 'if') {
        execStmts(evalExpr(s.cond, env) !== 0n ? s.thenBody : s.elseBody, env);
      } else if (s.kind === 'for_range') {
        const a = evalExpr(s.start, env), b = evalExpr(s.end, env);
        for (let v = a; v < b; v += 1n) { env.set(s.var, v); execStmts(s.body, env); }
      } else if (s.kind === 'while') {
        while (evalExpr(s.cond, env) !== 0n) execStmts(s.body, env);
      } else if (s.kind === 'return') {
        throw { __ret: true, value: s.value ? evalExpr(s.value, env) : 0n };
      } else if (s.kind === 'assert') {
        if (evalExpr(s.cond, env) === 0n) throw { line: s.line, code: 'F001', message: s.msg };
      } else if (s.kind === 'print') {
        if (s.arg.kind === 'str') {
          let line = '';
          for (const p of splitInterpolation(s.arg.value)) {
            line += p.kind === 'lit' ? p.value : String(evalExpr(p.expr, env));
          }
          stdout += line + '\n';
        } else {
          stdout += String(evalExpr(s.arg, env)) + '\n';
        }
      } else if (s.kind === 'expr') {
        evalExpr(s.expr, env);
      }
    }
  };

  try {
    execStmts(checked.ast.stmts, new Map());
    return { ok: true, mode: 'Tier-0 VM', stdout, diagnostics: [], elapsedMs: +(performance.now() - t0).toFixed(2) };
  } catch (err) {
    return {
      ok: false,
      mode: 'Tier-0 VM',
      stdout,
      diagnostics: [{ line: err.line || 1, code: err.code || 'F001', message: err.message || String(err) }],
      elapsedMs: +(performance.now() - t0).toFixed(2),
    };
  }
}

/* ---------- Browser WASM-JIT binary encoder (WebAssembly 1.0) ---------- */
function uleb(out, v) {
  do { let b = v & 0x7f; v >>>= 7; if (v !== 0) b |= 0x80; out.push(b); } while (v !== 0);
}
function sleb64(out, v) {
  let val = BigInt(v);
  while (true) {
    const b = Number(val & 0x7fn);
    val >>= 7n;
    const done = (val === 0n && (b & 0x40) === 0) || (val === -1n && (b & 0x40) !== 0);
    out.push(done ? b : (b | 0x80));
    if (done) break;
  }
}
function strBytes(out, s) {
  const bytes = new TextEncoder().encode(s);
  uleb(out, bytes.length);
  for (const b of bytes) out.push(b);
}
function section(out, id, payload) {
  out.push(id);
  uleb(out, payload.length);
  for (const b of payload) out.push(b);
}

export function compilePrplToWasm(source) {
  const checked = checkPrpl(source);
  if (!checked.ok) throw checked.diagnostics[0];
  const { functions, stmts } = checked.ast;
  const IMPORTS = 3;
  const fnIdx = new Map(functions.map((f, idx) => [f.name, IMPORTS + idx]));
  const dataBytes = [];
  const intern = (s) => {
    const off = dataBytes.length;
    const enc = new TextEncoder().encode(s);
    for (const b of enc) dataBytes.push(b);
    return [off, enc.length];
  };

  const compileBody = (params, bodyStmts, returnsI64) => {
    const locals = new Map(params.map((p, i) => [p, i]));
    let nextLocal = params.length;
    const getLocal = (n) => { if (!locals.has(n)) locals.set(n, nextLocal++); return locals.get(n); };
    const code = [];
    const emitExpr = (e) => {
      if (e.kind === 'int') { code.push(0x42); sleb64(code, e.value); }
      else if (e.kind === 'bool') { code.push(0x42); sleb64(code, e.value ? 1n : 0n); }
      else if (e.kind === 'var') { code.push(0x20); uleb(code, getLocal(e.name)); }
      else if (e.kind === 'unary') {
        if (e.op === '-') { code.push(0x42, 0x00); emitExpr(e.expr); code.push(0x7d); }
        else { emitExpr(e.expr); code.push(0x50, 0xac); }
      } else if (e.kind === 'bin') {
        emitExpr(e.left); emitExpr(e.right);
        const ops = { '+': [0x7c], '-': [0x7d], '*': [0x7e], '/': [0x7f], '%': [0x81],
          '==': [0x51, 0xac], '!=': [0x52, 0xac], '<': [0x53, 0xac], '>': [0x55, 0xac],
          '<=': [0x57, 0xac], '>=': [0x59, 0xac], '&&': [0x83], '||': [0x84] };
        code.push(...ops[e.op]);
      } else if (e.kind === 'call') {
        for (const a of e.args) emitExpr(a);
        const idx = fnIdx.get(e.callee);
        if (idx === undefined) throw { line: 1, code: 'E010', message: `unknown function '${e.callee}'` };
        code.push(0x10); uleb(code, idx);
      } else { code.push(0x42, 0x00); }
    };
    const emitBool = (e) => { emitExpr(e); code.push(0x42, 0x00, 0x52); };
    const emitList = (list) => {
      for (const s of list) {
        if (s.kind === 'let') { emitExpr(s.expr); code.push(0x21); uleb(code, getLocal(s.name)); }
        else if (s.kind === 'assign') {
          const idx = getLocal(s.name);
          if (s.op === '=') emitExpr(s.expr);
          else {
            code.push(0x20); uleb(code, idx); emitExpr(s.expr);
            code.push({ '+=': 0x7c, '-=': 0x7d, '*=': 0x7e, '/=': 0x7f }[s.op]);
          }
          code.push(0x21); uleb(code, idx);
        } else if (s.kind === 'if') {
          emitBool(s.cond); code.push(0x04, 0x40); emitList(s.thenBody);
          if (s.elseBody.length) { code.push(0x05); emitList(s.elseBody); }
          code.push(0x0b);
        } else if (s.kind === 'for_range') {
          const vi = getLocal(s.var), ei = nextLocal++;
          emitExpr(s.start); code.push(0x21); uleb(code, vi);
          emitExpr(s.end); code.push(0x21); uleb(code, ei);
          code.push(0x02, 0x40, 0x03, 0x40);
          code.push(0x20); uleb(code, vi); code.push(0x20); uleb(code, ei); code.push(0x59, 0x0d, 0x01);
          emitList(s.body);
          code.push(0x20); uleb(code, vi); code.push(0x42, 0x01, 0x7c, 0x21); uleb(code, vi);
          code.push(0x0c, 0x00, 0x0b, 0x0b);
        } else if (s.kind === 'while') {
          code.push(0x02, 0x40, 0x03, 0x40); emitBool(s.cond); code.push(0x45, 0x0d, 0x01);
          emitList(s.body); code.push(0x0c, 0x00, 0x0b, 0x0b);
        } else if (s.kind === 'return') {
          if (s.value) emitExpr(s.value); else if (returnsI64) code.push(0x42, 0x00);
          code.push(0x0f);
        } else if (s.kind === 'assert') {
          emitBool(s.cond); code.push(0x45, 0x04, 0x40, 0x00, 0x0b);
        } else if (s.kind === 'print') {
          if (s.arg.kind === 'str') {
            for (const p of splitInterpolation(s.arg.value)) {
              if (p.kind === 'lit') {
                const [off, len] = intern(p.value);
                code.push(0x41); sleb64(code, off); code.push(0x41); sleb64(code, len); code.push(0x10, 0x01);
              } else { emitExpr(p.expr); code.push(0x10, 0x00); }
            }
          } else { emitExpr(s.arg); code.push(0x10, 0x00); }
          code.push(0x10, 0x02);
        } else if (s.kind === 'expr') { emitExpr(s.expr); code.push(0x1a); }
      }
    };
    emitList(bodyStmts);
    if (returnsI64) code.push(0x42, 0x00);
    const extra = nextLocal - params.length;
    const body = [];
    if (extra > 0) { uleb(body, 1); uleb(body, extra); body.push(0x7e); } else uleb(body, 0);
    body.push(...code, 0x0b);
    const framed = []; uleb(framed, body.length); framed.push(...body);
    return framed;
  };

  const bodies = functions.map((f) => compileBody(f.params, f.body, f.retType !== 'void'));
  bodies.push(compileBody([], stmts, true));

  const wasm = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const tySec = []; uleb(tySec, IMPORTS + functions.length + 1);
  tySec.push(0x60, 0x01, 0x7e, 0x00, 0x60, 0x02, 0x7f, 0x7f, 0x00, 0x60, 0x00, 0x00);
  for (const f of functions) {
    tySec.push(0x60); uleb(tySec, f.params.length);
    for (let i = 0; i < f.params.length; i++) tySec.push(0x7e);
    if (f.retType === 'void') tySec.push(0x00); else tySec.push(0x01, 0x7e);
  }
  tySec.push(0x60, 0x00, 0x01, 0x7e);
  section(wasm, 1, tySec);

  const impSec = []; uleb(impSec, 3);
  [['print_i64', 0], ['print_str', 1], ['print_nl', 2]].forEach(([n, t]) => {
    strBytes(impSec, 'env'); strBytes(impSec, n); impSec.push(0x00); uleb(impSec, t);
  });
  section(wasm, 2, impSec);

  const fnSec = []; uleb(fnSec, functions.length + 1);
  for (let i = 0; i <= functions.length; i++) uleb(fnSec, IMPORTS + i);
  section(wasm, 3, fnSec);
  section(wasm, 5, [0x01, 0x00, 0x01]);

  const expSec = []; uleb(expSec, functions.length + 2);
  strBytes(expSec, 'memory'); expSec.push(0x02, 0x00);
  functions.forEach((f, i) => { strBytes(expSec, f.name); expSec.push(0x00); uleb(expSec, IMPORTS + i); });
  strBytes(expSec, 'main'); expSec.push(0x00); uleb(expSec, IMPORTS + functions.length);
  section(wasm, 7, expSec);

  const codeSec = []; uleb(codeSec, bodies.length);
  for (const b of bodies) codeSec.push(...b);
  section(wasm, 10, codeSec);

  if (dataBytes.length) {
    const dataSec = [0x01, 0x00, 0x41, 0x00, 0x0b];
    uleb(dataSec, dataBytes.length);
    dataSec.push(...dataBytes);
    section(wasm, 11, dataSec);
  }
  return new Uint8Array(wasm);
}

export async function runWasmJit(source) {
  const t0 = performance.now();
  try {
    const bytes = compilePrplToWasm(source);
    const mod = await WebAssembly.compile(bytes);
    const compileMs = +(performance.now() - t0).toFixed(2);
    let mem;
    let stdout = '';
    const dec = new TextDecoder('utf-8');
    const inst = await WebAssembly.instantiate(mod, {
      env: {
        print_i64: (v) => { stdout += v.toString(); },
        print_str: (ptr, len) => { stdout += dec.decode(new Uint8Array(mem.buffer, ptr, len)); },
        print_nl: () => { stdout += '\n'; },
      },
    });
    mem = inst.exports.memory;
    const tRun = performance.now();
    inst.exports.main();
    return {
      ok: true,
      mode: 'Browser WASM-JIT',
      stdout,
      wasmBytes: bytes.length,
      compileMs,
      elapsedMs: +(performance.now() - tRun).toFixed(2),
      diagnostics: [],
    };
  } catch (err) {
    return {
      ok: false,
      mode: 'Browser WASM-JIT',
      stdout: '',
      wasmBytes: 0,
      diagnostics: [{ line: err.line || 1, code: err.code || 'F001', message: err.message || String(err) }],
      elapsedMs: +(performance.now() - t0).toFixed(2),
    };
  }
}
