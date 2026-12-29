/* Thompson frontier shared by the boolean and leftmost-longest queries. */
typedef struct {
    int *pc;
    size_t *starts;
    int count;
} prpl_rx_frontier;
typedef struct {
    int list_a[PRPL_RX_MAX_STATES];
    int list_b[PRPL_RX_MAX_STATES];
    uint32_t seen[PRPL_RX_MAX_STATES];
    uint32_t gen;
} prpl_rx_vm_t;

/* Boolean queries do not need offsets. Keep these out of the per-lane cache. */
typedef struct {
    prpl_rx_vm_t active;
    size_t a[PRPL_RX_MAX_STATES], b[PRPL_RX_MAX_STATES];
} prpl_rx_span_vm_t;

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

static void prpl_rx_add_state(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, prpl_rx_frontier *list,
                              int pc, const uint8_t *buf, size_t len, size_t pos, size_t start) {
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

            if (list->starts)
                list->starts[list->count] = start;
            list->pc[list->count++] = s;
        }
    }
}

static uint32_t prpl_rx_case(uint32_t c, bool upper) {
    if (c < 128) {
        if (upper)
            return c >= 'a' && c <= 'z' ? c - 32u : c;
        return prpl_ascii_low((uint8_t)c);
    }
    const prpl_rx_map *table = upper ? prpl_rx_upper : prpl_rx_fold;
    size_t low = 0, high = (upper ? sizeof(prpl_rx_upper) : sizeof(prpl_rx_fold)) / sizeof(*table);
    while (low < high) {
        size_t mid = low + (high - low) / 2;
        const prpl_rx_map *r = &table[mid];
        if (c < r->first)
            high = mid;
        else if (c - r->first >= (uint32_t)r->count * r->step)
            low = mid + 1;
        else
            return (c - r->first) % r->step ? c : (uint32_t)((int32_t)c + r->delta);
    }
    return c;
}

static bool prpl_rx_class_has(const prpl_rx_prog_t *p, const prpl_rx_inst_t *in, uint32_t c) {
    if (c < 128)
        return prpl_rx_bit_get(in->bits, (uint8_t)c);
    for (unsigned i = 0; i < in->ranges; ++i) {
        const uint32_t *r = p->ranges[in->first + i];
        if (r[0] <= c && c <= r[1])
            return true;
    }
    return false;
}

static bool prpl_rx_class_folded(const prpl_rx_prog_t *p, const prpl_rx_inst_t *in, uint32_t c) {
    uint32_t key = prpl_rx_case(c, false);
    if (prpl_rx_class_has(p, in, key) || prpl_rx_class_has(p, in, prpl_rx_case(key, true)))
        return true;
    if (!in->ranges)
        return false;
    for (size_t i = 0; i < sizeof(prpl_rx_alternates) / sizeof(prpl_rx_alternates[0]); ++i) {
        if (prpl_rx_alternates[i][0] > key)
            break;
        if (prpl_rx_alternates[i][0] == key && prpl_rx_class_has(p, in, prpl_rx_alternates[i][1]))
            return true;
    }
    return false;
}

static bool prpl_rx_step_inst(const prpl_rx_prog_t *p, const prpl_rx_inst_t *in, uint32_t c) {
    if (in->op == RX_SCALAR)
        return c == in->ch || (in->icase && prpl_rx_case(c, false) == prpl_rx_case(in->ch, false));
    if (in->op == RX_ANY)
        return p->dotall || c != '\n';
    if (in->op != RX_CLASS)
        return false;
    uint8_t flags = c < 128 ? prpl_rx_flags[c] : 0;
    bool found = (flags & in->include) || (~flags & in->exclude) || prpl_rx_class_has(p, in, c) ||
                 (in->icase && prpl_rx_class_folded(p, in, c));
    return found != in->negated;
}

static void prpl_rx_next_generation(prpl_rx_vm_t *vm) {
    if (++vm->gen == 0) {
        memset(vm->seen, 0, sizeof(vm->seen));
        vm->gen = 1;
    }
}

static const uint8_t *prpl_rx_literal_hit(const prpl_rx_prog_t *p, const uint8_t *buf, size_t len) {
    return p->icase ? prpl_memmem_icase_simd(buf, len, prpl_rx_needle(p), p->lit_len)
                    : prpl_memmem_simd(buf, len, prpl_rx_needle(p), p->lit_len);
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
        while (pos <= len) {
            if (prpl_rx_start_allowed(buf, pos, word, line) &&
                prpl_rx_end_allowed(buf, len, pos, word, line)) {
                *start = *end = pos;
                return true;
            }
            pos = prpl_rx_next(buf, len, pos);
        }
        return false;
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

static size_t prpl_rx_advance(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm,
                              const prpl_rx_frontier *cur, prpl_rx_frontier *next,
                              const uint8_t *buf, size_t len, size_t pos, size_t best) {
    uint32_t scalar;
    pos += prpl_rx_scalar(buf, len, pos, &scalar);
    prpl_rx_next_generation(vm);
    next->count = 0;
    for (int i = 0; i < cur->count; ++i) {
        size_t origin = cur->starts ? cur->starts[i] : 0;
        if (origin > best)
            break;
        const prpl_rx_inst_t *in = &p->insts[cur->pc[i]];
        if (prpl_rx_step_inst(p, in, scalar))
            prpl_rx_add_state(p, vm, next, in->out1, buf, len, pos, origin);
    }

    return pos;
}

static inline bool prpl_rx_jump_prefix(const prpl_rx_prog_t *p, const uint8_t *buf, size_t len,
                                       size_t *pos, bool line) {
    if (!p->lit_at_start || !p->lit_len || p->scoped_flags || line)
        return true;
    const uint8_t *hit = prpl_rx_literal_hit(p, buf + *pos, len - *pos);
    if (!hit)
        return false;
    *pos = (size_t)(hit - buf);
    return true;
}

static bool prpl_rx_check_accept(const prpl_rx_prog_t *p, const prpl_rx_frontier *cur, size_t pos,
                                 size_t *best, size_t *start, size_t *end) {
    for (int i = 0; i < cur->count; ++i) {
        if (p->insts[cur->pc[i]].op != RX_MATCH)
            continue;
        if (!start)
            return true;
        *best = cur->starts[i];
        *start = *best;
        *end = pos;
        break;
    }
    return false;
}

/* Earlier starts dominate later visits to the same instruction. Once we
 * accept, keep only those threads that can extend or beat that match. */
static bool prpl_rx_scan(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, const uint8_t *buf, size_t len,
                         size_t pos, bool word, bool line, size_t *start, size_t *end,
                         prpl_rx_span_vm_t *spans) {
    prpl_rx_frontier a = {vm->list_a, spans ? spans->a : NULL, 0};
    prpl_rx_frontier b = {vm->list_b, spans ? spans->b : NULL, 0};
    prpl_rx_frontier *cur = &a, *next = &b;
    cur->count = 0;
    prpl_rx_next_generation(vm);
    size_t best = SIZE_MAX;
    for (;;) {
        if (cur->count == 0 && best == SIZE_MAX && !prpl_rx_jump_prefix(p, buf, len, &pos, line))
            break;
        if (best == SIZE_MAX && prpl_rx_start_allowed(buf, pos, word, line))
            prpl_rx_add_state(p, vm, cur, p->start, buf, len, pos, pos);
        if (prpl_rx_end_allowed(buf, len, pos, word, line) &&
            prpl_rx_check_accept(p, cur, pos, &best, start, end))
            return true;
        if (pos == len)
            break;
        pos = prpl_rx_advance(p, vm, cur, next, buf, len, pos, best);
        if (!next->count && (line || best != SIZE_MAX))
            break;
        prpl_rx_frontier *swap = cur;
        cur = next;
        next = swap;
    }
    return best != SIZE_MAX;
}

static bool prpl_rx_bp_match(const prpl_rx_prog_t *p, const uint8_t *buf, size_t len) {
    uint64_t start = p->bp_start;
    uint64_t match = p->bp_match;
    if (start & match)
        return true;
    const uint64_t *mask = p->bp_mask;
    const uint64_t *next_tab = p->bp_next;
    uint64_t state = start;
    size_t i = 0u;
    while (i < len) {
        if (state == start) {
            while (i + 4u <= len &&
                   ((mask[buf[i]] | mask[buf[i + 1u]] | mask[buf[i + 2u]] | mask[buf[i + 3u]]) &
                    start) == 0u) {
                i += 4u;
            }
            if (i >= len)
                break;
        }
        uint64_t matched = state & mask[buf[i++]];
        if (!matched) {
            state = start;
            continue;
        }
        uint64_t nxt = start;
        do {
            unsigned bit = (unsigned)__builtin_ctzll(matched);
            nxt |= next_tab[bit];
            matched &= matched - 1u;
        } while (matched);
        if (nxt & match)
            return true;
        state = nxt;
    }
    return false;
}

static bool prpl_rx_match_line(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm, const uint8_t *buf,
                               size_t len) {
    if (p->is_pure_lit)
        return !p->lit_len || prpl_rx_literal_hit(p, buf, len) != NULL;
    if (p->lit_len && !p->scoped_flags && !prpl_rx_literal_hit(p, buf, len))
        return false;
    if (p->bp_ok)
        return prpl_rx_bp_match(p, buf, len);

    return prpl_rx_scan(p, vm, buf, len, 0, false, false, NULL, NULL, NULL);
}

static bool prpl_rx_find_span(const prpl_rx_prog_t *p, prpl_rx_span_vm_t *vm, const uint8_t *buf,
                              size_t len, size_t from, bool word, bool line, size_t *out_s,
                              size_t *out_e) {
    if (from > len)
        return false;
    if (p->is_pure_lit)
        return prpl_rx_literal_span(p, buf, len, from, word, line, out_s, out_e);
    if (p->lit_len && !p->scoped_flags && !prpl_rx_literal_hit(p, buf + from, len - from))
        return false;
    if (p->bp_ok && !word && !line && !prpl_rx_bp_match(p, buf + from, len - from))
        return false;

    return prpl_rx_scan(p, &vm->active, buf, len, from, word, line, out_s, out_e, vm);
}
