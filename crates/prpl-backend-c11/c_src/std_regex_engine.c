/* Bounded Thompson compiler. Literal strings and offsets use UTF-8 bytes.
 * Each consuming instruction advances by exactly one scalar. */
typedef enum {
    RX_SCALAR = 0,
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

    uint32_t ch;
    bool negated, icase;
    uint8_t include, exclude;
    uint8_t bits[16];
    uint16_t first, ranges;
    int out1;
    int out2;
} prpl_rx_inst_t;

typedef struct {
    prpl_rx_inst_t insts[PRPL_RX_MAX_STATES];

    uint32_t ranges[PRPL_RX_MAX_STATES][2];
    unsigned range_count;
    bool scoped_flags;
    int count;
    int start;
    bool icase;
    bool dotall;
    bool is_pure_lit;
    bool lit_at_start;
    uint8_t lit[256];
    size_t lit_len;
    bool ok;
    bool bp_ok;
    uint64_t bp_start;
    uint64_t bp_match;
    uint64_t bp_mask[256];
    uint64_t bp_next[64];
    uint8_t extended_literal[];
} prpl_rx_prog_t;

typedef struct {
    int start;

    /* Stitch unfinished transitions through the out slots themselves.
     * Each fragment stays constant size even inside nested groups. */
    int head, tail;
} prpl_rx_frag_t;

static inline uint8_t prpl_ascii_low(uint8_t b) {
    return (b >= 'A' && b <= 'Z') ? (uint8_t)(b + 32u) : b;
}

static inline bool prpl_is_word_byte(uint8_t b) { return (prpl_rx_flags[b] & PRPL_RX_WORD) != 0; }

static inline void prpl_rx_bit_set(uint8_t bits[16], uint8_t b) {
    bits[b >> 3u] |= (uint8_t)(1u << (b & 7u));
}

static inline bool prpl_rx_bit_get(const uint8_t bits[16], uint8_t b) {
    return (bits[b >> 3u] & (uint8_t)(1u << (b & 7u))) != 0u;
}

static int prpl_rx_emit(prpl_rx_prog_t *p, prpl_rx_op_t op) {
    if (p->count >= (int)PRPL_RX_MAX_STATES) {
        p->ok = false;
        return -1;
    }
    int idx = p->count++;
    memset(&p->insts[idx], 0, sizeof(prpl_rx_inst_t));

    p->insts[idx].icase = p->icase;
    p->insts[idx].op = op;
    p->insts[idx].out1 = -1;
    p->insts[idx].out2 = -1;
    return idx;
}

static int *prpl_rx_slot_at(prpl_rx_prog_t *p, int edge) {
    prpl_rx_inst_t *in = &p->insts[(edge - 1) / 2];
    return edge & 1 ? &in->out1 : &in->out2;
}

static prpl_rx_frag_t prpl_rx_frag(prpl_rx_prog_t *p, int state, bool second) {
    if (state < 0)
        return (prpl_rx_frag_t){0};
    int edge = state * 2 + (second ? 2 : 1);
    *prpl_rx_slot_at(p, edge) = 0;
    return (prpl_rx_frag_t){state, edge, edge};
}

static void prpl_rx_patch(prpl_rx_prog_t *p, const prpl_rx_frag_t *f, int target) {
    int edge = f->head;
    while (edge) {
        int *slot = prpl_rx_slot_at(p, edge);
        edge = *slot;
        *slot = target;
    }
}

static void prpl_rx_frag_append(prpl_rx_prog_t *p, prpl_rx_frag_t *dst, const prpl_rx_frag_t *src) {
    if (!src->head)
        return;
    if (dst->tail)
        *prpl_rx_slot_at(p, dst->tail) = src->head;
    else
        dst->head = src->head;
    dst->tail = src->tail;
}

typedef struct {
    const uint8_t *pat;
    size_t len;
    size_t pos;
    int depth;
    prpl_rx_prog_t *prog;
} prpl_rx_parser_t;

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps);

static prpl_rx_frag_t prpl_rx_make_empty(prpl_rx_prog_t *prog);

static size_t prpl_rx_scalar(const uint8_t *buf, size_t len, size_t pos, uint32_t *unit) {
    size_t n = buf[pos] < 128 ? 1 : pv_utf8_step(buf, len, pos);
    if (n < 2) {
        *unit = n ? buf[pos] : 0xfffd;
        return 1;
    }
    uint32_t code = buf[pos] & (0x7fu >> n);
    for (size_t j = 1; j < n; ++j)
        code = (code << 6) | (buf[pos + j] & 63u);
    *unit = code;
    return n;
}

static size_t prpl_rx_next(const uint8_t *buf, size_t len, size_t pos) {
    uint32_t unused;
    return pos + (pos < len ? prpl_rx_scalar(buf, len, pos, &unused) : 1);
}

static bool prpl_rx_take(prpl_rx_parser_t *ps, uint8_t want) {
    if (ps->pos == ps->len || ps->pat[ps->pos] != want)
        return false;
    ++ps->pos;
    return true;
}

static uint32_t prpl_rx_read(prpl_rx_parser_t *ps, bool escaped) {
    if (ps->pos == ps->len) {
        ps->prog->ok = false;
        return 0;
    }
    uint32_t c;
    ps->pos += prpl_rx_scalar(ps->pat, ps->len, ps->pos, &c);
    return escaped && c < 128 ? prpl_rx_escaped[c] : c;
}

static void prpl_rx_fill_shorthand(prpl_rx_inst_t *in, uint8_t e) {
    if (e >= 'A' && e <= 'Z')
        in->exclude |= prpl_rx_shorthand[e];
    else
        in->include |= prpl_rx_shorthand[e];
}

static void prpl_rx_range(prpl_rx_prog_t *p, prpl_rx_inst_t *in, uint32_t lo, uint32_t hi) {
    if (lo > hi) {
        p->ok = false;
        return;
    }
    for (uint32_t c = lo; c < 128 && c <= hi; ++c)
        prpl_rx_bit_set(in->bits, (uint8_t)c);
    if (hi < 128)
        return;
    if (p->range_count == PRPL_RX_MAX_STATES) {
        p->ok = false;
        return;
    }
    uint32_t *range = p->ranges[p->range_count++];
    range[0] = lo;
    range[1] = hi;
    ++in->ranges;
}

static prpl_rx_frag_t prpl_rx_parse_class(prpl_rx_parser_t *ps) {
    prpl_rx_prog_t *p = ps->prog;
    int s = prpl_rx_emit(p, RX_CLASS);
    if (s < 0)
        return (prpl_rx_frag_t){0};
    prpl_rx_inst_t *in = &p->insts[s];
    in->first = (uint16_t)p->range_count;
    in->negated = prpl_rx_take(ps, '^');
    bool first = true;
    while (ps->pos < ps->len && p->ok) {
        if (!first && prpl_rx_take(ps, ']'))
            return prpl_rx_frag(p, s, false);
        first = false;
        bool escaped = prpl_rx_take(ps, '\\');
        if (escaped && ps->pos < ps->len && prpl_rx_shorthand[ps->pat[ps->pos]]) {
            prpl_rx_fill_shorthand(in, ps->pat[ps->pos++]);
            continue;
        }
        uint32_t lo = prpl_rx_read(ps, escaped);
        uint32_t hi = lo;
        if (ps->pos + 1u < ps->len && ps->pat[ps->pos + 1] != ']' && prpl_rx_take(ps, '-')) {
            hi = prpl_rx_read(ps, prpl_rx_take(ps, '\\'));
        }
        prpl_rx_range(p, in, lo, hi);
    }
    p->ok = false;
    return (prpl_rx_frag_t){0};
}

static prpl_rx_frag_t prpl_rx_parse_group(prpl_rx_parser_t *ps) {
    prpl_rx_prog_t *p = ps->prog;
    bool outer = p->icase;
    if (prpl_rx_take(ps, '?') && !prpl_rx_take(ps, ':')) {
        p->scoped_flags = true;
        p->icase = !prpl_rx_take(ps, '-');
        if (!prpl_rx_take(ps, 'i'))
            p->ok = false;
        if (prpl_rx_take(ps, ')'))
            return prpl_rx_make_empty(p);
        if (!prpl_rx_take(ps, ':'))
            p->ok = false;
    }
    if (!p->ok || ps->depth >= PRPL_RX_MAX_DEPTH) {
        p->ok = false;
        return (prpl_rx_frag_t){0};
    }
    ps->depth++;
    prpl_rx_frag_t f = prpl_rx_parse_alt(ps);
    ps->depth--;
    p->icase = outer;
    if (!prpl_rx_take(ps, ')'))
        p->ok = false;
    return f;
}

static prpl_rx_op_t prpl_rx_escape_op(uint32_t unit) {
    if (unit == 'b')
        return RX_WORD_BOUND;
    if (unit == 'B')
        return RX_NOT_WORD_BOUND;
    if (unit < 128 && prpl_rx_shorthand[unit])
        return RX_CLASS;
    return RX_SCALAR;
}

static bool prpl_rx_bare_suffix(const prpl_rx_parser_t *ps, uint32_t unit) {
    if (unit < 128 && (prpl_rx_flags[unit] & PRPL_RX_REPEAT))
        return true;
    return unit == '{' && ps->pos < ps->len && ps->pat[ps->pos] >= '0' && ps->pat[ps->pos] <= '9';
}

static prpl_rx_frag_t prpl_rx_parse_atom(prpl_rx_parser_t *ps) {
    prpl_rx_prog_t *p = ps->prog;
    if (prpl_rx_take(ps, '('))
        return prpl_rx_parse_group(ps);
    if (prpl_rx_take(ps, '['))
        return prpl_rx_parse_class(ps);
    prpl_rx_op_t op = RX_SCALAR;
    bool escaped = prpl_rx_take(ps, '\\');
    uint32_t unit = prpl_rx_read(ps, escaped);
    if (escaped)
        op = prpl_rx_escape_op(unit);
    else if (unit == '.')
        op = RX_ANY;
    else if (unit == '^')
        op = RX_BOL;
    else if (unit == '$')
        op = RX_EOL;
    else if (prpl_rx_bare_suffix(ps, unit))
        p->ok = false;
    if (!p->ok)
        return (prpl_rx_frag_t){0};
    int s = prpl_rx_emit(p, op);
    if (s >= 0) {
        if (op == RX_CLASS)
            prpl_rx_fill_shorthand(&p->insts[s], (uint8_t)unit);
        else
            p->insts[s].ch = unit;
    }
    return prpl_rx_frag(p, s, false);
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

static prpl_rx_frag_t prpl_rx_make_empty(prpl_rx_prog_t *p) {
    int s = prpl_rx_emit(p, RX_SPLIT);
    prpl_rx_frag_t f = prpl_rx_frag(p, s, false);
    prpl_rx_frag_t b = prpl_rx_frag(p, s, true);
    prpl_rx_frag_append(p, &f, &b);
    return f;
}
static void prpl_rx_join(prpl_rx_prog_t *prog, prpl_rx_frag_t *left, const prpl_rx_frag_t *right) {
    prpl_rx_patch(prog, left, right->start);
    left->head = left->tail = 0;
    prpl_rx_frag_append(prog, left, right);
}

static void prpl_rx_repeat(prpl_rx_prog_t *prog, prpl_rx_frag_t *atom, uint8_t quantifier) {
    int split = prpl_rx_emit(prog, RX_SPLIT);
    if (split < 0)
        return;
    prog->insts[split].out1 = atom->start;
    if (quantifier != '?') {
        prpl_rx_patch(prog, atom, split);
        atom->head = atom->tail = 0;
    }
    prpl_rx_frag_t out = prpl_rx_frag(prog, split, true);
    prpl_rx_frag_append(prog, atom, &out);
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

    if (ps->pos < ps->len && ps->prog->ok) {
        uint8_t q = ps->pat[ps->pos];
        if (q == '{' && ps->pos + 1u < ps->len && ps->pat[ps->pos + 1] >= '0' &&
            ps->pat[ps->pos + 1] <= '9') {
            int lo, hi;
            bool unbounded;
            if (!prpl_rx_try_parse_brace(ps, &lo, &hi, &unbounded))
                ps->prog->ok = false;
            else
                prpl_rx_braced(ps, atom_start, &f, lo, hi, unbounded);
        } else if (prpl_rx_flags[q] & PRPL_RX_REPEAT) {
            ps->pos++;
            prpl_rx_repeat(ps->prog, &f, q);
        }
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

static void prpl_rx_end_run(prpl_rx_prog_t *prog, prpl_rx_literal_run *run, bool at_start) {
    if (run->len > prog->lit_len) {
        memcpy(prog->lit, run->bytes, run->len);
        prog->lit_len = run->len;
        prog->lit_at_start = at_start;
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
    bool at_start = true;
    for (size_t pos = 0; pos < len;) {
        uint8_t c = (uint8_t)pat[pos++];
        switch (c) {
        case '|': /* No literal from one alternative is mandatory in the other. */
            prog->lit_len = 0;
            prog->lit_at_start = false;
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
            c = prpl_rx_escaped[c];
            prpl_rx_push_literal(&run, c, icase);
            continue;
        default:
            if (strchr(".^$+\n", c))
                break;
            prpl_rx_push_literal(&run, c, icase);
            continue;
        }
        prpl_rx_end_run(prog, &run, at_start);
        at_start = false;
    }
    prpl_rx_end_run(prog, &run, at_start);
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

static bool prpl_rx_ascii_complete(const char *pat, size_t len) {
    for (size_t i = 0; i < len; ++i) {
        uint8_t c = (uint8_t)pat[i];
        if (c >= 128 || (prpl_rx_flags[c] & PRPL_RX_WIDE_ALIAS))
            return false;
    }
    return true;
}

static bool prpl_rx_has_meta(const char *pat, size_t len) {
    for (size_t i = 0; i < len; ++i)
        if (prpl_rx_flags[(uint8_t)pat[i]] & PRPL_RX_META)
            return true;
    return false;
}

static size_t prpl_rx_size(size_t len) {
    size_t extra = len > sizeof(((prpl_rx_prog_t *)0)->lit) ? len : 0;
    if (extra > SIZE_MAX - sizeof(prpl_rx_prog_t))
        return 0;
    return sizeof(prpl_rx_prog_t) + extra;
}

static prpl_rx_prog_t *prpl_rx_new(const char *pattern) {
    size_t bytes = prpl_rx_size(strlen(pattern));
    return bytes ? malloc(bytes) : NULL;
}

static const uint8_t *prpl_rx_needle(const prpl_rx_prog_t *prog) {
    return prog->lit_len > sizeof(prog->lit) ? prog->extended_literal : prog->lit;
}

static bool prpl_rx_prefilter_safe(const char *pat, size_t plen) {
    for (size_t i = 0; i < plen; ++i)
        if ((uint8_t)pat[i] >= 128 || !pat[i])
            return false;
    return true;
}

static uint64_t prpl_rx_bp_eps(const prpl_rx_prog_t *p, int start) {
    uint64_t visited = 0u, result = 0u;
    int stack[64];
    int sp = 0;
    if (start >= 0 && start < p->count)
        stack[sp++] = start;
    while (sp > 0) {
        int s = stack[--sp];
        uint64_t bit = UINT64_C(1) << (unsigned)s;
        if (visited & bit)
            continue;
        visited |= bit;
        const prpl_rx_inst_t *in = &p->insts[s];
        if (in->op == RX_SPLIT) {
            if (in->out2 >= 0 && in->out2 < p->count)
                stack[sp++] = in->out2;
            if (in->out1 >= 0 && in->out1 < p->count)
                stack[sp++] = in->out1;
        } else {
            result |= bit;
        }
    }
    return result;
}

static bool prpl_rx_bp_fill_class(prpl_rx_prog_t *p, int i, uint64_t bit) {
    const prpl_rx_inst_t *in = &p->insts[i];
    if (in->negated || in->ranges != 0u || in->exclude != 0u)
        return false;
    for (uint8_t c = 0u; c < 128u; ++c) {
        bool hit = (prpl_rx_flags[c] & in->include) || prpl_rx_bit_get(in->bits, c);
        if (!hit && in->icase) {
            uint8_t low = prpl_ascii_low(c);
            uint8_t up = (low >= 'a' && low <= 'z') ? (uint8_t)(low - 32u) : low;
            hit = prpl_rx_bit_get(in->bits, low) || prpl_rx_bit_get(in->bits, up);
        }
        if (hit && in->icase && (prpl_rx_flags[c] & PRPL_RX_WIDE_ALIAS))
            return false;
        if (hit)
            p->bp_mask[c] |= bit;
    }
    return true;
}

static bool prpl_rx_bp_fill_inst(prpl_rx_prog_t *p, int i) {
    const prpl_rx_inst_t *in = &p->insts[i];
    uint64_t bit = UINT64_C(1) << (unsigned)i;
    if (in->op == RX_SPLIT || in->op == RX_MATCH)
        return true;
    if (in->op == RX_CLASS)
        return prpl_rx_bp_fill_class(p, i, bit);
    if (in->op != RX_SCALAR || in->ch >= 128u)
        return false;
    uint8_t c = (uint8_t)in->ch;
    if (in->icase && (prpl_rx_flags[c] & PRPL_RX_WIDE_ALIAS))
        return false;
    p->bp_mask[c] |= bit;
    if (in->icase && c >= 'a' && c <= 'z')
        p->bp_mask[c - 32u] |= bit;
    else if (in->icase && c >= 'A' && c <= 'Z')
        p->bp_mask[c + 32u] |= bit;
    return true;
}

static void prpl_rx_bp_compile(prpl_rx_prog_t *p) {
    if (!p->ok || p->is_pure_lit || p->count <= 0 || p->count > 64)
        return;
    int match_id = -1;
    for (int i = 0; i < p->count; ++i) {
        if (p->insts[i].op == RX_MATCH)
            match_id = i;
        if (!prpl_rx_bp_fill_inst(p, i)) {
            memset(p->bp_mask, 0, sizeof(p->bp_mask));
            return;
        }
    }
    if (match_id < 0)
        return;
    p->bp_start = prpl_rx_bp_eps(p, p->start);
    p->bp_match = UINT64_C(1) << (unsigned)match_id;
    for (int i = 0; i < p->count; ++i) {
        if (p->insts[i].op == RX_SCALAR || p->insts[i].op == RX_CLASS)
            p->bp_next[i] = prpl_rx_bp_eps(p, p->insts[i].out1);
    }
    p->bp_ok = true;
}

static bool prpl_rx_compile_n(prpl_rx_prog_t *prog, const char *pat, size_t plen, bool icase,
                              bool fixed) {
    memset(prog, 0, sizeof(*prog));
    prog->icase = icase;
    prog->ok = true;

    bool complete = !icase || prpl_rx_ascii_complete(pat, plen);
    if (fixed || (complete && !prpl_rx_has_meta(pat, plen))) {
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

    prog->icase = icase;
    /* Byte prefilters cannot discard candidates with folded scalars or
     * variable-width quantified atoms. */
    if (prog->ok && complete && !prog->scoped_flags && prpl_rx_prefilter_safe(pat, plen)) {
        prpl_rx_extract_prefilter(prog, pat, plen, icase);
    }
    if (prog->ok)
        prpl_rx_bp_compile(prog);
    return prog->ok;
}

static bool prpl_rx_compile(prpl_rx_prog_t *prog, const char *pat, bool icase, bool fixed) {
    return prpl_rx_compile_n(prog, pat, strlen(pat), icase, fixed);
}
