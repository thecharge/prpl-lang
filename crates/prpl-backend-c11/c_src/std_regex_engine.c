/* ---- Linear-Time Thompson NFA Regex Engine (O(N * M), zero ReDoS) ---- */

typedef enum {
    RX_BYTE = 0,
    RX_ANY,
    RX_CLASS,
    RX_BOL,
    RX_EOL,
    RX_WORD_BOUND,
    RX_NOT_WORD_BOUND,
    RX_SPLIT,
    RX_MATCH
} prpl_rx_op_t;

typedef struct {
    prpl_rx_op_t op;
    uint8_t ch;
    bool negated;
    uint8_t bits[32];
    int out1;
    int out2;
} prpl_rx_inst_t;

typedef struct {
    prpl_rx_inst_t insts[PRPL_RX_MAX_STATES];
    int count;
    int start;
    bool icase;
    bool dotall;
    bool is_pure_lit;
    uint8_t lit[256];
    size_t lit_len;
    bool ok;
    uint8_t extended_literal[];
} prpl_rx_prog_t;

typedef struct {
    int start;
    int outs[PRPL_RX_MAX_STATES];
    uint8_t out_slot[PRPL_RX_MAX_STATES];
    int out_len;
} prpl_rx_frag_t;

static inline uint8_t prpl_ascii_low(uint8_t b) {
    return (b >= 'A' && b <= 'Z') ? (uint8_t)(b + 32u) : b;
}

static inline bool prpl_is_word_byte(uint8_t b) {
    return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9') || b == '_';
}

static inline void prpl_rx_bit_set(uint8_t bits[32], uint8_t b) {
    bits[b >> 3u] |= (uint8_t)(1u << (b & 7u));
}

static inline bool prpl_rx_bit_get(const uint8_t bits[32], uint8_t b) {
    return (bits[b >> 3u] & (uint8_t)(1u << (b & 7u))) != 0u;
}

static int prpl_rx_emit(prpl_rx_prog_t *p, prpl_rx_op_t op) {
    if (p->count >= (int)PRPL_RX_MAX_STATES) {
        p->ok = false;
        return -1;
    }
    int idx = p->count++;
    memset(&p->insts[idx], 0, sizeof(prpl_rx_inst_t));
    p->insts[idx].op = op;
    p->insts[idx].out1 = -1;
    p->insts[idx].out2 = -1;
    return idx;
}

static void prpl_rx_patch(prpl_rx_prog_t *p, const prpl_rx_frag_t *f, int target) {
    for (int i = 0; i < f->out_len; ++i) {
        int s = f->outs[i];
        if (s < 0 || s >= p->count)
            continue;
        if (f->out_slot[i] == 0u)
            p->insts[s].out1 = target;
        else
            p->insts[s].out2 = target;
    }
}

static void prpl_rx_frag_append(prpl_rx_prog_t *p, prpl_rx_frag_t *dst, const prpl_rx_frag_t *src) {
    for (int i = 0; i < src->out_len; ++i) {
        if (dst->out_len < (int)PRPL_RX_MAX_STATES) {
            dst->outs[dst->out_len] = src->outs[i];
            dst->out_slot[dst->out_len] = src->out_slot[i];
            dst->out_len++;
        } else {
            p->ok = false;
        }
    }
}

typedef struct {
    const uint8_t *pat;
    size_t len;
    size_t pos;
    int depth;
    prpl_rx_prog_t *prog;
} prpl_rx_parser_t;

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps);

static bool prpl_rx_is_shorthand(uint8_t escape) {
    return escape != 0 && strchr("dDwWsS", escape) != NULL;
}

static bool prpl_rx_class_member(uint8_t kind, uint8_t byte) {
    switch (kind) {
    case 'd':
        return byte >= '0' && byte <= '9';
    case 'w':
        return prpl_is_word_byte(byte);
    case 's':
        return byte == ' ' || (byte >= '\t' && byte <= '\r');
    default:
        return false;
    }
}

static void prpl_rx_fill_shorthand(uint8_t bits[32], uint8_t escape) {
    uint8_t kind = prpl_ascii_low(escape);
    bool inverted = kind != escape;
    for (int c = 0; c < 256; ++c) {
        if (prpl_rx_class_member(kind, (uint8_t)c) != inverted)
            prpl_rx_bit_set(bits, (uint8_t)c);
    }
}

static uint8_t prpl_rx_decode_esc_byte(uint8_t e) {
    if (e == 'n')
        return '\n';
    if (e == 'r')
        return '\r';
    if (e == 't')
        return '\t';
    return e;
}

static uint8_t prpl_rx_range_high(prpl_rx_parser_t *ps) {
    uint8_t c = ps->pat[ps->pos++];
    if (c == '\\' && ps->pos < ps->len)
        return prpl_rx_decode_esc_byte(ps->pat[ps->pos++]);
    return c;
}

static prpl_rx_frag_t prpl_rx_parse_class(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    int s = prpl_rx_emit(ps->prog, RX_CLASS);
    if (s < 0)
        return f;
    bool neg = false;
    if (ps->pos < ps->len && ps->pat[ps->pos] == '^') {
        neg = true;
        ps->pos++;
    }
    ps->prog->insts[s].negated = neg;
    bool first = true;
    while (ps->pos < ps->len) {
        uint8_t c = ps->pat[ps->pos++];
        if (c == ']' && !first) {
            f.start = s;
            f.outs[0] = s;
            f.out_slot[0] = 0u;
            f.out_len = 1;
            return f;
        }
        first = false;
        if (c == '\\' && ps->pos < ps->len) {
            uint8_t e = ps->pat[ps->pos++];
            if (prpl_rx_is_shorthand(e)) {
                prpl_rx_fill_shorthand(ps->prog->insts[s].bits, e);
                continue;
            }
            c = prpl_rx_decode_esc_byte(e);
        }
        if (ps->pos + 1u < ps->len && ps->pat[ps->pos] == '-' && ps->pat[ps->pos + 1u] != ']') {
            ps->pos++;
            uint8_t hi = prpl_rx_range_high(ps);
            for (int v = (int)c; v <= (int)hi; ++v)
                prpl_rx_bit_set(ps->prog->insts[s].bits, (uint8_t)v);
        } else {
            prpl_rx_bit_set(ps->prog->insts[s].bits, c);
        }
    }
    ps->prog->ok = false;
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_group(prpl_rx_parser_t *ps) {
    if (ps->pos + 1u < ps->len && ps->pat[ps->pos] == '?' && ps->pat[ps->pos + 1u] == ':') {
        ps->pos += 2u; /* non-capturing group (?:...) */
    }
    ps->depth++;
    prpl_rx_frag_t f = prpl_rx_parse_alt(ps);
    ps->depth--;
    if (ps->pos >= ps->len || ps->pat[ps->pos] != ')') {
        ps->prog->ok = false;
        return f;
    }
    ps->pos++;
    return f;
}

static int prpl_rx_emit_escape(prpl_rx_parser_t *ps) {
    int s;
    if (ps->pos >= ps->len) {
        ps->prog->ok = false;
        return -1;
    }
    uint8_t e = ps->pat[ps->pos++];
    if (e == 'b') {
        s = prpl_rx_emit(ps->prog, RX_WORD_BOUND);
    } else if (e == 'B') {
        s = prpl_rx_emit(ps->prog, RX_NOT_WORD_BOUND);
    } else if (prpl_rx_is_shorthand(e)) {
        s = prpl_rx_emit(ps->prog, RX_CLASS);
        if (s >= 0)
            prpl_rx_fill_shorthand(ps->prog->insts[s].bits, e);
    } else {
        s = prpl_rx_emit(ps->prog, RX_BYTE);
        if (s >= 0)
            ps->prog->insts[s].ch = prpl_rx_decode_esc_byte(e);
    }
    return s;
}

static prpl_rx_frag_t prpl_rx_parse_atom(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    if (ps->pos >= ps->len || !ps->prog->ok) {
        ps->prog->ok = false;
        return f;
    }
    if (ps->depth >= PRPL_RX_MAX_DEPTH) {
        ps->prog->ok = false;
        return f;
    }
    uint8_t b = ps->pat[ps->pos++];
    if (b == '(')
        return prpl_rx_parse_group(ps);
    if (b == '[')
        return prpl_rx_parse_class(ps);
    int s = -1;
    if (b == '.') {
        s = prpl_rx_emit(ps->prog, RX_ANY);
    } else if (b == '^') {
        s = prpl_rx_emit(ps->prog, RX_BOL);
    } else if (b == '$') {
        s = prpl_rx_emit(ps->prog, RX_EOL);
    } else if (b == '\\') {
        s = prpl_rx_emit_escape(ps);
    } else {
        s = prpl_rx_emit(ps->prog, RX_BYTE);
        if (s >= 0)
            ps->prog->insts[s].ch = b;
    }
    if (s >= 0) {
        f.start = s;
        f.outs[0] = s;
        f.out_slot[0] = 0u;
        f.out_len = 1;
    }
    return f;
}

static bool prpl_rx_repeat_count(prpl_rx_parser_t *ps, size_t *pos, int *count) {
    size_t start = *pos;
    int value = 0;
    while (*pos < ps->len && ps->pat[*pos] >= '0' && ps->pat[*pos] <= '9') {
        value = value * 10 + (ps->pat[(*pos)++] - '0');
        if (value > (int)PRPL_RX_MAX_STATES) {
            ps->prog->ok = false;
            return false;
        }
    }
    *count = value;
    return *pos != start;
}

static bool prpl_rx_try_parse_brace(prpl_rx_parser_t *ps, int *min_out, int *max_out,
                                    bool *unbounded) {
    size_t p = ps->pos;
    if (p >= ps->len || ps->pat[p++] != '{')
        return false;
    int lo;
    if (!prpl_rx_repeat_count(ps, &p, &lo))
        return false;
    int hi = lo;
    bool open = false;
    if (p < ps->len && ps->pat[p] == ',') {
        p++;
        open = p < ps->len && ps->pat[p] == '}';
        if (!open && (!prpl_rx_repeat_count(ps, &p, &hi) || hi < lo))
            return false;
    }
    if (p >= ps->len || ps->pat[p] != '}')
        return false;
    ps->pos = p + 1;
    *min_out = lo;
    *max_out = hi;
    *unbounded = open;
    return true;
}

static prpl_rx_frag_t prpl_rx_make_empty(prpl_rx_prog_t *prog) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    int sp = prpl_rx_emit(prog, RX_SPLIT);
    if (sp >= 0) {
        f.start = sp;
        f.outs[0] = sp;
        f.out_slot[0] = 0u;
        f.outs[1] = sp;
        f.out_slot[1] = 1u;
        f.out_len = 2;
    }
    return f;
}

static void prpl_rx_join(prpl_rx_prog_t *prog, prpl_rx_frag_t *left, const prpl_rx_frag_t *right) {
    prpl_rx_patch(prog, left, right->start);
    left->out_len = 0;
    prpl_rx_frag_append(prog, left, right);
}

static void prpl_rx_repeat(prpl_rx_prog_t *prog, prpl_rx_frag_t *atom, uint8_t quantifier) {
    int split = prpl_rx_emit(prog, RX_SPLIT);
    if (split < 0)
        return;
    prog->insts[split].out1 = atom->start;
    if (quantifier != '?') {
        prpl_rx_patch(prog, atom, split);
        atom->out_len = 0;
    }
    if (atom->out_len == PRPL_RX_MAX_STATES) {
        prog->ok = false;
        return;
    }
    atom->outs[atom->out_len] = split;
    atom->out_slot[atom->out_len++] = 1u;
    if (quantifier != '+')
        atom->start = split;
}

static void prpl_rx_braced(prpl_rx_parser_t *ps, size_t atom_start, prpl_rx_frag_t *first, int lo,
                           int hi, bool unbounded) {
    size_t resume = ps->pos;
    int count = unbounded ? lo + 1 : hi;
    if (!count) {
        *first = prpl_rx_make_empty(ps->prog);
        return;
    }
    if (!lo)
        prpl_rx_repeat(ps->prog, first, unbounded ? '*' : '?');
    for (int i = 1; i < count && ps->prog->ok; ++i) {
        ps->pos = atom_start;
        prpl_rx_frag_t next = prpl_rx_parse_atom(ps);
        if (i >= lo)
            prpl_rx_repeat(ps->prog, &next, unbounded ? '*' : '?');
        prpl_rx_join(ps->prog, first, &next);
    }
    ps->pos = resume;
}

static prpl_rx_frag_t prpl_rx_parse_quant(prpl_rx_parser_t *ps) {
    size_t atom_start = ps->pos;
    prpl_rx_frag_t f = prpl_rx_parse_atom(ps);
    while (ps->pos < ps->len && ps->prog->ok) {
        uint8_t q = ps->pat[ps->pos];
        if (q == '{') {
            int lo, hi;
            bool unbounded;
            if (!prpl_rx_try_parse_brace(ps, &lo, &hi, &unbounded))
                break;
            prpl_rx_braced(ps, atom_start, &f, lo, hi, unbounded);
        } else if (q == '*' || q == '+' || q == '?') {
            ps->pos++;
            prpl_rx_repeat(ps->prog, &f, q);
        } else
            break;
        if (ps->pos < ps->len && ps->pat[ps->pos] == '?')
            ps->pos++;
    }
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_concat(prpl_rx_parser_t *ps) {
    bool has = false;
    prpl_rx_frag_t cur;
    memset(&cur, 0, sizeof(cur));
    while (ps->pos < ps->len && ps->prog->ok) {
        uint8_t b = ps->pat[ps->pos];
        if (b == '|' || b == ')')
            break;
        prpl_rx_frag_t nxt = prpl_rx_parse_quant(ps);
        if (!has) {
            cur = nxt;
            has = true;
        } else {
            prpl_rx_join(ps->prog, &cur, &nxt);
        }
    }
    if (!has)
        return prpl_rx_make_empty(ps->prog);
    return cur;
}

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t left = prpl_rx_parse_concat(ps);
    while (ps->pos < ps->len && ps->pat[ps->pos] == '|' && ps->prog->ok) {
        ps->pos++;
        prpl_rx_frag_t right = prpl_rx_parse_concat(ps);
        int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
        if (sp < 0)
            break;
        ps->prog->insts[sp].out1 = left.start;
        ps->prog->insts[sp].out2 = right.start;
        prpl_rx_frag_append(ps->prog, &left, &right);
        left.start = sp;
    }
    return left;
}

typedef struct {
    uint8_t bytes[sizeof(((prpl_rx_prog_t *)0)->lit)];
    size_t len;
} prpl_rx_literal_run;

static void prpl_rx_end_run(prpl_rx_prog_t *prog, prpl_rx_literal_run *run) {
    if (run->len > prog->lit_len) {
        memcpy(prog->lit, run->bytes, run->len);
        prog->lit_len = run->len;
    }
    run->len = 0;
}

/* Return the first byte after the class. An initial ']' belongs to the class. */
static size_t prpl_rx_after_class(const char *pat, size_t pos, size_t len) {
    if (pos < len && pat[pos] == '^')
        ++pos;
    if (pos < len && pat[pos] == ']')
        ++pos;
    while (pos < len) {
        char c = pat[pos++];
        if (c == ']')
            break;
        if (c == '\\' && pos < len)
            ++pos;
    }
    return pos;
}

static size_t prpl_rx_after_group(const char *pat, size_t pos, size_t len) {
    size_t depth = 1;
    while (pos < len && depth) {
        switch (pat[pos++]) {
        case '\\':
            if (pos < len)
                ++pos;
            break;
        case '[':
            pos = prpl_rx_after_class(pat, pos, len);
            break;
        case '(':
            ++depth;
            break;
        case ')':
            --depth;
            break;
        }
    }
    return pos;
}

static size_t prpl_rx_after_quantifier(const char *pat, size_t pos, size_t len,
                                       prpl_rx_literal_run *run) {
    char c = pat[pos++];
    bool optional = c == '*' || c == '?';
    if (c == '{') {
        optional = pos < len && pat[pos] == '0';
        while (pos < len && pat[pos++] != '}') {
        }
    }
    if (optional && run->len)
        --run->len;
    return pos;
}

static void prpl_rx_push_literal(prpl_rx_literal_run *run, uint8_t byte, bool icase) {
    if (run->len < sizeof(run->bytes))
        run->bytes[run->len++] = icase ? prpl_ascii_low(byte) : byte;
}

static void prpl_rx_extract_prefilter(prpl_rx_prog_t *prog, const char *pat, size_t len,
                                      bool icase) {
    prpl_rx_literal_run run = {0};
    for (size_t pos = 0; pos < len;) {
        uint8_t c = (uint8_t)pat[pos++];
        switch (c) {
        case '|': /* No literal from one alternative is mandatory in the other. */
            prog->lit_len = 0;
            return;
        case '[':
            pos = prpl_rx_after_class(pat, pos, len);
            break;
        case '(':
            pos = prpl_rx_after_group(pat, pos, len);
            break;
        case '*':
        case '?':
        case '{':
            pos = prpl_rx_after_quantifier(pat, pos - 1, len, &run);
            break;
        case '\\':
            if (pos == len)
                break;
            c = (uint8_t)pat[pos++];
            if (strchr("dDwWsSbBn", c))
                break;
            c = prpl_rx_decode_esc_byte(c);
            prpl_rx_push_literal(&run, c, icase);
            continue;
        default:
            if (strchr(".^$+\n", c))
                break;
            prpl_rx_push_literal(&run, c, icase);
            continue;
        }
        prpl_rx_end_run(prog, &run);
    }
    prpl_rx_end_run(prog, &run);
}

static bool prpl_rx_folded_equal(const uint8_t *str, const uint8_t *lower, size_t len) {
    for (size_t i = 0; i < len; ++i)
        if (prpl_ascii_low(str[i]) != lower[i])
            return false;
    return true;
}

static const uint8_t *prpl_memmem_icase_simd(const uint8_t *hay, size_t hlen,
                                             const uint8_t *needle_low, size_t nlen) {
    if (nlen == 0u)
        return hay;
    if (nlen > hlen)
        return NULL;
    uint8_t f0 = needle_low[0];
    uint8_t fl = needle_low[nlen - 1u];
    uint8_t f0_fold = (uint8_t)(f0 | 0x20u);
    uint8_t fl_fold = (uint8_t)(fl | 0x20u);
    size_t lim = hlen - nlen + 1u;
    size_t i = 0u;
#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m256i vmask = _mm256_set1_epi8(0x20);
    __m256i vf = _mm256_set1_epi8((char)f0_fold);
    __m256i vl = _mm256_set1_epi8((char)fl_fold);
    for (; i + 32u <= lim; i += 32u) {
        __m256i cf = _mm256_or_si256(_mm256_loadu_si256((const __m256i *)(hay + i)), vmask);
        __m256i cl =
            _mm256_or_si256(_mm256_loadu_si256((const __m256i *)(hay + i + nlen - 1u)), vmask);
        uint32_t m = (uint32_t)_mm256_movemask_epi8(
            _mm256_and_si256(_mm256_cmpeq_epi8(cf, vf), _mm256_cmpeq_epi8(cl, vl)));
        while (m != 0u) {
            unsigned bit = (unsigned)__builtin_ctz(m);
            size_t off = i + (size_t)bit;
            if (prpl_rx_folded_equal(hay + off, needle_low, nlen))
                return hay + off;
            m &= (m - 1u);
        }
    }
#elif (defined(__SSE2__) || defined(_M_X64)) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m128i vmask = _mm_set1_epi8(0x20);
    __m128i vf = _mm_set1_epi8((char)f0_fold);
    __m128i vl = _mm_set1_epi8((char)fl_fold);
    for (; i + 16u <= lim; i += 16u) {
        __m128i cf = _mm_or_si128(_mm_loadu_si128((const __m128i *)(hay + i)), vmask);
        __m128i cl = _mm_or_si128(_mm_loadu_si128((const __m128i *)(hay + i + nlen - 1u)), vmask);
        uint32_t m = (uint32_t)_mm_movemask_epi8(
            _mm_and_si128(_mm_cmpeq_epi8(cf, vf), _mm_cmpeq_epi8(cl, vl)));
        while (m != 0u) {
            unsigned bit = (unsigned)__builtin_ctz(m);
            size_t off = i + (size_t)bit;
            if (prpl_rx_folded_equal(hay + off, needle_low, nlen))
                return hay + off;
            m &= (m - 1u);
        }
    }
#endif
    for (; i < lim; ++i) {
        if ((uint8_t)(hay[i] | 0x20u) == f0_fold &&
            (uint8_t)(hay[i + nlen - 1u] | 0x20u) == fl_fold) {
            if (prpl_rx_folded_equal(hay + i, needle_low, nlen))
                return hay + i;
        }
    }
    return NULL;
}

static bool prpl_rx_has_meta(const char *pat) {
    for (; *pat; ++pat) {
        if (strchr(".^$*+?()[]{}|\\", *pat))
            return true;
    }
    return false;
}

static size_t prpl_rx_size(const char *pattern) {
    size_t len = strlen(pattern);
    size_t extra = len > sizeof(((prpl_rx_prog_t *)0)->lit) ? len : 0;
    if (extra > SIZE_MAX - sizeof(prpl_rx_prog_t))
        return 0;
    return sizeof(prpl_rx_prog_t) + extra;
}

static prpl_rx_prog_t *prpl_rx_new(const char *pattern) {
    size_t bytes = prpl_rx_size(pattern);
    return bytes ? malloc(bytes) : NULL;
}

static const uint8_t *prpl_rx_needle(const prpl_rx_prog_t *prog) {
    return prog->lit_len > sizeof(prog->lit) ? prog->extended_literal : prog->lit;
}

static bool prpl_rx_compile(prpl_rx_prog_t *prog, const char *pat, bool icase, bool fixed) {
    memset(prog, 0, sizeof(*prog));
    prog->icase = icase;
    prog->ok = true;
    size_t plen = strlen(pat);
    if (fixed || !prpl_rx_has_meta(pat)) {
        uint8_t *literal = plen > sizeof(prog->lit) ? prog->extended_literal : prog->lit;
        prog->is_pure_lit = true;
        prog->lit_len = plen;
        for (size_t i = 0; i < plen; ++i) {
            literal[i] = icase ? prpl_ascii_low((uint8_t)pat[i]) : (uint8_t)pat[i];
        }
        return true;
    }
    prpl_rx_parser_t ps = {(const uint8_t *)pat, plen, 0u, 0, prog};
    prpl_rx_frag_t f = prpl_rx_parse_alt(&ps);
    if (ps.pos != plen || !prog->ok) {
        prog->ok = false;
        return false;
    }
    int m = prpl_rx_emit(prog, RX_MATCH);
    prpl_rx_patch(prog, &f, m);
    prog->start = f.start;
    if (prog->ok)
        prpl_rx_extract_prefilter(prog, pat, plen, icase);
    return prog->ok;
}

typedef struct {
    int list_a[PRPL_RX_MAX_STATES];
    int list_b[PRPL_RX_MAX_STATES];
    uint32_t seen[PRPL_RX_MAX_STATES];
    uint32_t gen;
} prpl_rx_vm_t;

static inline bool prpl_at_word_bound(const uint8_t *buf, size_t len, size_t pos) {
    bool left = (pos > 0u) && prpl_is_word_byte(buf[pos - 1u]);
    bool right = (pos < len) && prpl_is_word_byte(buf[pos]);
    return left != right;
}

static inline void prpl_rx_push_unseen(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, int pc,
                                       int *stack, int *sp) {
    if (pc < 0 || pc >= p->count || vm->seen[pc] == vm->gen || *sp >= (int)PRPL_RX_MAX_STATES)
        return;
    vm->seen[pc] = vm->gen;
    stack[(*sp)++] = pc;
}

static void prpl_rx_add_state(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, int *list, int *llen,
                              int pc, const uint8_t *buf, size_t len, size_t pos) {
    int stack[PRPL_RX_MAX_STATES];
    int sp = 0;
    prpl_rx_push_unseen(p, vm, pc, stack, &sp);
    while (sp > 0) {
        int s = stack[--sp];
        const prpl_rx_inst_t *in = &p->insts[s];
        if (in->op == RX_SPLIT) {
            prpl_rx_push_unseen(p, vm, in->out2, stack, &sp);
            prpl_rx_push_unseen(p, vm, in->out1, stack, &sp);
        } else if (in->op == RX_BOL) {
            if (pos == 0u || buf[pos - 1u] == '\n')
                prpl_rx_push_unseen(p, vm, in->out1, stack, &sp);
        } else if (in->op == RX_EOL) {
            if (pos == len || buf[pos] == '\n')
                prpl_rx_push_unseen(p, vm, in->out1, stack, &sp);
        } else if (in->op == RX_WORD_BOUND || in->op == RX_NOT_WORD_BOUND) {
            if (prpl_at_word_bound(buf, len, pos) == (in->op == RX_WORD_BOUND))
                prpl_rx_push_unseen(p, vm, in->out1, stack, &sp);
        } else {
            list[(*llen)++] = s;
        }
    }
}

static bool prpl_rx_step_inst(const prpl_rx_prog_t *p, const prpl_rx_inst_t *in, uint8_t b) {
    if (in->op == RX_BYTE) {
        return p->icase ? (prpl_ascii_low(b) == prpl_ascii_low(in->ch)) : (b == in->ch);
    }
    if (in->op == RX_ANY)
        return p->dotall || (b != '\n');
    if (in->op == RX_CLASS) {
        bool h = prpl_rx_bit_get(in->bits, b);
        if (!h && p->icase) {
            h = prpl_rx_bit_get(in->bits, prpl_ascii_low(b)) ||
                prpl_rx_bit_get(in->bits, (b >= 'a' && b <= 'z') ? (uint8_t)(b - 32u) : b);
        }
        return in->negated ? !h : h;
    }
    return false;
}

typedef struct {
    int *current;
    int *next;
    int count;
} prpl_rx_frontier;

static void prpl_rx_next_generation(prpl_rx_vm_t *vm) {
    if (++vm->gen == 0) {
        memset(vm->seen, 0, sizeof(vm->seen));
        vm->gen = 1;
    }
}

static bool prpl_rx_accepting(const prpl_rx_prog_t *p, const prpl_rx_frontier *states) {
    for (int i = 0; i < states->count; ++i)
        if (p->insts[states->current[i]].op == RX_MATCH)
            return true;
    return false;
}

static void prpl_rx_advance(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, prpl_rx_frontier *states,
                            const uint8_t *buf, size_t len, size_t pos) {
    int count = 0;
    prpl_rx_next_generation(vm);
    for (int i = 0; i < states->count; ++i) {
        const prpl_rx_inst_t *inst = &p->insts[states->current[i]];
        if (prpl_rx_step_inst(p, inst, buf[pos]) && inst->out1 >= 0)
            prpl_rx_add_state(p, vm, states->next, &count, inst->out1, buf, len, pos + 1);
    }
    int *old = states->current;
    states->current = states->next;
    states->next = old;
    states->count = count;
}

static const uint8_t *prpl_rx_literal_hit(const prpl_rx_prog_t *p, const uint8_t *buf, size_t len) {
    return p->icase ? prpl_memmem_icase_simd(buf, len, prpl_rx_needle(p), p->lit_len)
                    : prpl_memmem_simd(buf, len, prpl_rx_needle(p), p->lit_len);
}

static bool prpl_rx_match_line(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, const uint8_t *buf,
                               size_t len) {
    if (p->is_pure_lit)
        return !p->lit_len || prpl_rx_literal_hit(p, buf, len) != NULL;
    prpl_rx_frontier states = {vm->list_a, vm->list_b, 0};
    prpl_rx_next_generation(vm);
    for (size_t pos = 0; pos <= len; ++pos) {
        prpl_rx_add_state(p, vm, states.current, &states.count, p->start, buf, len, pos);
        if (prpl_rx_accepting(p, &states))
            return true;
        if (pos == len)
            break;
        prpl_rx_advance(p, vm, &states, buf, len, pos);
    }
    return false;
}

static bool prpl_rx_end_allowed(const uint8_t *buf, size_t len, size_t pos, bool word, bool line) {
    return pos == len || (!line && !(word && prpl_is_word_byte(buf[pos])));
}

static bool prpl_rx_start_allowed(const uint8_t *buf, size_t pos, bool word, bool line) {
    return pos == 0 || (!line && !(word && prpl_is_word_byte(buf[pos - 1])));
}

static bool prpl_rx_literal_span(const prpl_rx_prog_t *p, const uint8_t *buf, size_t len,
                                 size_t pos, bool word, bool line, size_t *start, size_t *end) {
    if (!p->lit_len) {
        if (line && len)
            return false;
        *start = *end = pos;
        return true;
    }
    while (p->lit_len <= len - pos) {
        const uint8_t *hit = prpl_rx_literal_hit(p, buf + pos, len - pos);
        if (!hit)
            break;
        size_t begin = (size_t)(hit - buf);
        size_t after = begin + p->lit_len;
        if (prpl_rx_start_allowed(buf, begin, word, line) &&
            prpl_rx_end_allowed(buf, len, after, word, line)) {
            *start = begin;
            *end = after;
            return true;
        }
        pos = begin + 1;
    }
    return false;
}

static bool prpl_rx_longest_at(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, const uint8_t *buf,
                               size_t len, size_t start, bool word, bool line, size_t *end) {
    prpl_rx_frontier states = {vm->list_a, vm->list_b, 0};
    prpl_rx_next_generation(vm);
    prpl_rx_add_state(p, vm, states.current, &states.count, p->start, buf, len, start);
    bool found = false;
    for (size_t pos = start; states.count; ++pos) {
        if (prpl_rx_end_allowed(buf, len, pos, word, line) && prpl_rx_accepting(p, &states)) {
            found = true;
            *end = pos;
        }
        if (pos == len)
            break;
        prpl_rx_advance(p, vm, &states, buf, len, pos);
    }
    return found;
}

static bool prpl_rx_find_span(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, const uint8_t *buf,
                              size_t len, size_t from, bool word, bool line, size_t *out_s,
                              size_t *out_e) {
    if (from > len)
        return false;
    if (p->is_pure_lit)
        return prpl_rx_literal_span(p, buf, len, from, word, line, out_s, out_e);
    size_t last = line ? 0 : len;
    for (size_t pos = from; pos <= last; ++pos) {
        if (prpl_rx_start_allowed(buf, pos, word, line) &&
            prpl_rx_longest_at(p, vm, buf, len, pos, word, line, out_e)) {
            *out_s = pos;
            return true;
        }
    }
    return false;
}
