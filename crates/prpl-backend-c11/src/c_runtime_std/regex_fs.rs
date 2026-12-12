//! Pure-MIT ISO C11 `std/fs` (gitignore-aware directory walk + binary skip) and
//! `std/regex` (SIMD literal prefilter + guaranteed linear-time Thompson NFA).

/// C11 runtime implementation for `std/fs` and `std/regex` (part 4C).
pub const PRPL_VAL_RUNTIME_PART4C: &str = r#"
/* ===== std/fs & std/regex (SIMD Prefilter + Linear-Time Thompson NFA) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
#include <dirent.h>
#include <sys/stat.h>
#endif

static bool prpl_glob_match(const char *pat, const char *txt) {
    const char *p = pat;
    const char *t = txt;
    const char *star_p = NULL;
    const char *star_t = NULL;
    while (*t) {
        if (*p == '?' || *p == *t) {
            p++;
            t++;
        } else if (*p == '*') {
            star_p = p++;
            star_t = t;
        } else if (star_p) {
            p = star_p + 1;
            t = ++star_t;
        } else {
            return false;
        }
    }
    while (*p == '*') p++;
    return *p == '\0';
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
typedef struct {
    char **items;
    size_t len;
    size_t cap;
} prpl_strvec_t;

static void prpl_strvec_push(prpl_strvec_t *v, const char *s) {
    if (v->len == v->cap) {
        size_t ncap = v->cap ? v->cap * 2u : 32u;
        char **ni = (char **)realloc(v->items, ncap * sizeof(char *));
        if (!ni) return;
        v->items = ni;
        v->cap = ncap;
    }
    size_t sl = strlen(s);
    char *cp = (char *)malloc(sl + 1u);
    if (!cp) return;
    memcpy(cp, s, sl + 1u);
    v->items[v->len++] = cp;
}

static void prpl_strvec_free(prpl_strvec_t *v) {
    for (size_t i = 0; i < v->len; ++i) free(v->items[i]);
    free(v->items);
    v->items = NULL;
    v->len = v->cap = 0u;
}

static int prpl_cstr_cmp(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static bool prpl_fs_is_binary(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp) return false;
    unsigned char buf[8192];
    size_t n = fread(buf, 1u, sizeof(buf), fp);
    fclose(fp);
    return prpl_memchr_simd(buf, n, 0u) != NULL;
}

static void prpl_load_gitignore(const char *dir, prpl_strvec_t *ig) {
    size_t dl = strlen(dir);
    char *gp = (char *)malloc(dl + 16u);
    if (!gp) return;
    snprintf(gp, dl + 16u, "%s/.gitignore", dir);
    FILE *fp = fopen(gp, "rb");
    free(gp);
    if (!fp) return;
    char line[512];
    while (fgets(line, (int)sizeof(line), fp)) {
        size_t l = strlen(line);
        while (l > 0 && (line[l - 1] == '\n' || line[l - 1] == '\r' || line[l - 1] == ' ' || line[l - 1] == '\t')) {
            line[--l] = '\0';
        }
        char *s = line;
        while (*s == ' ' || *s == '\t') s++;
        if (!*s || *s == '#' || *s == '!') continue;
        l = strlen(s);
        while (l > 0 && s[l - 1] == '/') s[--l] = '\0';
        if (*s) prpl_strvec_push(ig, s);
    }
    fclose(fp);
}

static void prpl_walk_dir_rec(const char *cur, const char *glob, bool hidden,
                              const prpl_strvec_t *ig, prpl_strvec_t *out) {
    DIR *d = opendir(cur);
    if (!d) return;
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        const char *name = ent->d_name;
        if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0 || strcmp(name, ".git") == 0) continue;
        if (!hidden && name[0] == '.') continue;
        bool ignored = false;
        for (size_t i = 0; i < ig->len; ++i) {
            if (prpl_glob_match(ig->items[i], name)) {
                ignored = true;
                break;
            }
        }
        if (ignored) continue;
        size_t need = strlen(cur) + strlen(name) + 4u;
        char *child = (char *)malloc(need);
        if (!child) continue;
        if (strcmp(cur, ".") == 0) {
            snprintf(child, need, "%s", name);
        } else {
            size_t cl = strlen(cur);
            if (cl > 0 && cur[cl - 1] == '/') {
                snprintf(child, need, "%s%s", cur, name);
            } else {
                snprintf(child, need, "%s/%s", cur, name);
            }
        }
        struct stat st;
        if (lstat(child, &st) == 0) {
            if (S_ISLNK(st.st_mode)) {
                free(child);
                continue;
            }
            if (S_ISDIR(st.st_mode)) {
                prpl_walk_dir_rec(child, glob, hidden, ig, out);
            } else if (S_ISREG(st.st_mode)) {
                if ((!glob[0] || prpl_glob_match(glob, name)) && !prpl_fs_is_binary(child)) {
                    prpl_strvec_push(out, child);
                }
            }
        }
        free(child);
    }
    closedir(d);
}
#endif

static prpl_val_t pv_std_fs(const char *method, int argc, const prpl_val_t *argv) {
    const char *path = (argc >= 1) ? pv_to_str(argv[0]) : "";
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    struct stat st;
    if (strcmp(method, "exists") == 0) {
        return pv_bool(stat(path, &st) == 0);
    }
    if (strcmp(method, "is_dir") == 0) {
        return pv_bool(stat(path, &st) == 0 && S_ISDIR(st.st_mode));
    }
    if (strcmp(method, "is_file") == 0) {
        return pv_bool(stat(path, &st) == 0 && S_ISREG(st.st_mode));
    }
    if (strcmp(method, "file_size") == 0) {
        return pv_int((stat(path, &st) == 0) ? (int64_t)st.st_size : -1);
    }
    if (strcmp(method, "walk") == 0) {
        const char *glob = (argc >= 2) ? pv_to_str(argv[1]) : "";
        bool hidden = (argc >= 3) && pv_truthy(argv[2]);
        bool no_ignore = (argc >= 4) && pv_truthy(argv[3]);
        prpl_strvec_t files = { NULL, 0u, 0u };
        if (stat(path, &st) == 0) {
            if (S_ISREG(st.st_mode)) {
                prpl_strvec_push(&files, path);
            } else if (S_ISDIR(st.st_mode)) {
                prpl_strvec_t ig = { NULL, 0u, 0u };
                if (!no_ignore) prpl_load_gitignore(path, &ig);
                prpl_walk_dir_rec(path, glob, hidden, &ig, &files);
                prpl_strvec_free(&ig);
            }
        }
        if (files.len > 1u) {
            qsort(files.items, files.len, sizeof(char *), prpl_cstr_cmp);
        }
        prpl_val_t list = pv_list_new();
        for (size_t i = 0; i < files.len; ++i) {
            pv_list_push_mut(list.as.list, pv_text(prpl_rt_strdup(files.items[i])));
        }
        prpl_strvec_free(&files);
        return list;
    }
#else
    (void)path;
    (void)method;
    (void)argc;
    (void)argv;
#endif
    return pv_null();
}

/* ===== Guaranteed Linear-Time O(N * M) Thompson NFA + SIMD Literal Engine ===== */
#define PRPL_RX_MAX_STATES 1024u

typedef enum {
    RX_BYTE = 0,
    RX_ANY = 1,
    RX_CLASS = 2,
    RX_BOL = 3,
    RX_EOL = 4,
    RX_SPLIT = 5,
    RX_MATCH = 6
} prpl_rx_op_t;

typedef struct {
    prpl_rx_op_t op;
    uint8_t ch;
    bool negated;
    uint64_t bits[4];
    int out1;
    int out2;
} prpl_rx_inst_t;

typedef struct {
    prpl_rx_inst_t insts[PRPL_RX_MAX_STATES];
    int count;
    int start;
    bool icase;
    bool is_pure_lit;
    uint8_t lit[256];
    size_t lit_len;
    bool ok;
} prpl_rx_prog_t;

typedef struct {
    const uint8_t *pat;
    size_t len;
    size_t pos;
    prpl_rx_prog_t *prog;
} prpl_rx_parser_t;

typedef struct {
    int start;
    int outs[PRPL_RX_MAX_STATES];
    int out_is2[PRPL_RX_MAX_STATES];
    int out_len;
} prpl_rx_frag_t;

static inline uint8_t prpl_ascii_low(uint8_t c) {
    return (c >= 'A' && c <= 'Z') ? (uint8_t)(c + 32u) : c;
}

static inline void prpl_rx_bit_set(uint64_t bits[4], uint8_t c) {
    bits[c >> 6u] |= (UINT64_C(1) << (c & 63u));
}

static inline bool prpl_rx_bit_get(const uint64_t bits[4], uint8_t c) {
    return (bits[c >> 6u] & (UINT64_C(1) << (c & 63u))) != 0u;
}

static int prpl_rx_emit(prpl_rx_prog_t *p, prpl_rx_op_t op) {
    if (p->count >= (int)PRPL_RX_MAX_STATES) {
        p->ok = false;
        return 0;
    }
    int id = p->count++;
    memset(&p->insts[id], 0, sizeof(prpl_rx_inst_t));
    p->insts[id].op = op;
    p->insts[id].out1 = -1;
    p->insts[id].out2 = -1;
    return id;
}

static void prpl_rx_patch(prpl_rx_prog_t *p, const prpl_rx_frag_t *f, int target) {
    for (int i = 0; i < f->out_len; ++i) {
        int id = f->outs[i];
        if (f->out_is2[i]) p->insts[id].out2 = target;
        else p->insts[id].out1 = target;
    }
}

static void prpl_rx_frag_append(prpl_rx_frag_t *dst, const prpl_rx_frag_t *src) {
    for (int i = 0; i < src->out_len && dst->out_len < (int)PRPL_RX_MAX_STATES; ++i) {
        dst->outs[dst->out_len] = src->outs[i];
        dst->out_is2[dst->out_len] = src->out_is2[i];
        dst->out_len++;
    }
}

static bool prpl_rx_fill_builtin_class(uint8_t esc, uint64_t bits[4], bool *neg) {
    memset(bits, 0, sizeof(uint64_t) * 4u);
    int kind = -1;
    *neg = false;
    if (esc == 'd') kind = 0;
    else if (esc == 'D') { kind = 0; *neg = true; }
    else if (esc == 'w') kind = 1;
    else if (esc == 'W') { kind = 1; *neg = true; }
    else if (esc == 's') kind = 2;
    else if (esc == 'S') { kind = 2; *neg = true; }
    else return false;
    for (int c = 0; c < 128; ++c) {
        bool hit = false;
        if (kind == 0) hit = (c >= '0' && c <= '9');
        else if (kind == 1) hit = ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_');
        else hit = (c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == 0x0B || c == 0x0C);
        if (hit) prpl_rx_bit_set(bits, (uint8_t)c);
    }
    return true;
}

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps);

static prpl_rx_frag_t prpl_rx_parse_class(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    int id = prpl_rx_emit(ps->prog, RX_CLASS);
    bool neg = false;
    if (ps->pos < ps->len && ps->pat[ps->pos] == '^') {
        neg = true;
        ps->pos++;
    }
    ps->prog->insts[id].negated = neg;
    bool first = true;
    while (ps->pos < ps->len) {
        uint8_t b = ps->pat[ps->pos++];
        if (b == ']' && !first) {
            f.start = id;
            f.outs[0] = id;
            f.out_is2[0] = 0;
            f.out_len = 1;
            return f;
        }
        first = false;
        uint8_t ch = b;
        if (b == '\\' && ps->pos < ps->len) {
            uint8_t esc = ps->pat[ps->pos++];
            uint64_t tmp[4];
            bool tneg = false;
            if (prpl_rx_fill_builtin_class(esc, tmp, &tneg) && !tneg) {
                for (int k = 0; k < 4; ++k) ps->prog->insts[id].bits[k] |= tmp[k];
                continue;
            }
            ch = esc;
        }
        if (ps->pos + 1u < ps->len && ps->pat[ps->pos] == '-' && ps->pat[ps->pos + 1u] != ']') {
            uint8_t hi = ps->pat[ps->pos + 1u];
            ps->pos += 2u;
            for (unsigned c = ch; c <= (unsigned)hi; ++c) {
                prpl_rx_bit_set(ps->prog->insts[id].bits, (uint8_t)c);
            }
        } else {
            prpl_rx_bit_set(ps->prog->insts[id].bits, ch);
        }
    }
    ps->prog->ok = false;
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_atom(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    if (ps->pos >= ps->len) {
        ps->prog->ok = false;
        return f;
    }
    uint8_t b = ps->pat[ps->pos++];
    if (b == '(') {
        f = prpl_rx_parse_alt(ps);
        if (ps->pos >= ps->len || ps->pat[ps->pos] != ')') {
            ps->prog->ok = false;
        } else {
            ps->pos++;
        }
        return f;
    }
    if (b == '[') return prpl_rx_parse_class(ps);
    if (b == '.') {
        int id = prpl_rx_emit(ps->prog, RX_ANY);
        f.start = id; f.outs[0] = id; f.out_len = 1;
        return f;
    }
    if (b == '^') {
        int id = prpl_rx_emit(ps->prog, RX_BOL);
        f.start = id; f.outs[0] = id; f.out_len = 1;
        return f;
    }
    if (b == '$') {
        int id = prpl_rx_emit(ps->prog, RX_EOL);
        f.start = id; f.outs[0] = id; f.out_len = 1;
        return f;
    }
    if (b == '\\' && ps->pos < ps->len) {
        uint8_t esc = ps->pat[ps->pos++];
        uint64_t bits[4];
        bool neg = false;
        if (prpl_rx_fill_builtin_class(esc, bits, &neg)) {
            int id = prpl_rx_emit(ps->prog, RX_CLASS);
            ps->prog->insts[id].negated = neg;
            memcpy(ps->prog->insts[id].bits, bits, sizeof(bits));
            f.start = id; f.outs[0] = id; f.out_len = 1;
            return f;
        }
        uint8_t lit = (esc == 'n') ? '\n' : (esc == 'r') ? '\r' : (esc == 't') ? '\t' : esc;
        int id = prpl_rx_emit(ps->prog, RX_BYTE);
        ps->prog->insts[id].ch = lit;
        f.start = id; f.outs[0] = id; f.out_len = 1;
        return f;
    }
    int id = prpl_rx_emit(ps->prog, RX_BYTE);
    ps->prog->insts[id].ch = b;
    f.start = id; f.outs[0] = id; f.out_len = 1;
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_quant(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f = prpl_rx_parse_atom(ps);
    while (ps->pos < ps->len && ps->prog->ok) {
        uint8_t q = ps->pat[ps->pos];
        if (q == '*') {
            ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            ps->prog->insts[sp].out1 = f.start;
            prpl_rx_patch(ps->prog, &f, sp);
            f.start = sp; f.outs[0] = sp; f.out_is2[0] = 1; f.out_len = 1;
        } else if (q == '+') {
            ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            ps->prog->insts[sp].out1 = f.start;
            prpl_rx_patch(ps->prog, &f, sp);
            f.outs[0] = sp; f.out_is2[0] = 1; f.out_len = 1;
        } else if (q == '?') {
            ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            ps->prog->insts[sp].out1 = f.start;
            f.start = sp;
            if (f.out_len < (int)PRPL_RX_MAX_STATES) {
                f.outs[f.out_len] = sp;
                f.out_is2[f.out_len] = 1;
                f.out_len++;
            }
        } else {
            break;
        }
    }
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_concat(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t cur;
    memset(&cur, 0, sizeof(cur));
    bool has_cur = false;
    while (ps->pos < ps->len && ps->prog->ok) {
        uint8_t b = ps->pat[ps->pos];
        if (b == ')' || b == '|') break;
        prpl_rx_frag_t nxt = prpl_rx_parse_quant(ps);
        if (!has_cur) {
            cur = nxt;
            has_cur = true;
        } else {
            prpl_rx_patch(ps->prog, &cur, nxt.start);
            cur.out_len = nxt.out_len;
            memcpy(cur.outs, nxt.outs, (size_t)nxt.out_len * sizeof(int));
            memcpy(cur.out_is2, nxt.out_is2, (size_t)nxt.out_len * sizeof(int));
        }
    }
    if (!has_cur) {
        int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
        cur.start = sp; cur.outs[0] = sp; cur.out_len = 1;
    }
    return cur;
}

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t left = prpl_rx_parse_concat(ps);
    while (ps->pos < ps->len && ps->pat[ps->pos] == '|' && ps->prog->ok) {
        ps->pos++;
        prpl_rx_frag_t right = prpl_rx_parse_concat(ps);
        int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
        ps->prog->insts[sp].out1 = left.start;
        ps->prog->insts[sp].out2 = right.start;
        left.start = sp;
        prpl_rx_frag_append(&left, &right);
    }
    return left;
}

static void prpl_rx_extract_prefilter(prpl_rx_prog_t *prog, const char *pat, size_t plen, bool icase) {
    int paren = 0;
    bool in_cls = false;
    bool cls_first = false;
    for (size_t i = 0; i < plen; ++i) {
        char c = pat[i];
        if (c == '\\' && i + 1u < plen) { i++; continue; }
        if (in_cls) {
            if (cls_first && c == '^') { continue; }
            if (!cls_first && c == ']') { in_cls = false; }
            cls_first = false;
            continue;
        }
        if (c == '[') { in_cls = true; cls_first = true; continue; }
        if (c == '(') { paren++; continue; }
        if (c == ')' && paren > 0) { paren--; continue; }
        if (c == '|' && paren == 0) return; /* top-level alternation: no single mandatory literal */
    }
    uint8_t cur[256];
    size_t clen = 0u;
    uint8_t best[256];
    size_t blen = 0u;
    paren = 0;
    in_cls = false;
    cls_first = false;
    for (size_t i = 0; i < plen; ++i) {
        char c = pat[i];
        if (in_cls) {
            if (c == '\\' && i + 1u < plen) { i++; cls_first = false; }
            else if (cls_first && c == '^') { /* keep cls_first true for leading ']' after '^' */ }
            else if (!cls_first && c == ']') { in_cls = false; }
            else { cls_first = false; }
            clen = 0u;
            continue;
        }
        if (c == '[') {
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            in_cls = true; cls_first = true; clen = 0u; continue;
        }
        if (c == '(') {
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            paren++; clen = 0u; continue;
        }
        if (c == ')') {
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            if (paren > 0) paren--;
            clen = 0u; continue;
        }
        if (paren > 0) { if (c == '\\' && i + 1u < plen) i++; continue; }
        if (c == '*' || c == '?') {
            if (clen > 0u) clen--;
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            clen = 0u;
            continue;
        }
        if (c == '{') {
            if (i + 1u < plen && pat[i + 1u] == '0' && clen > 0u) clen--;
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            clen = 0u;
            while (i < plen && pat[i] != '}') i++;
            continue;
        }
        if (c == '.' || c == '^' || c == '$' || c == '+' || c == '|') {
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            clen = 0u;
            continue;
        }
        uint8_t lit_b = (uint8_t)c;
        if (c == '\\') {
            if (i + 1u >= plen) {
                if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
                clen = 0u; break;
            }
            char nx = pat[++i];
            if (nx == 'd' || nx == 'D' || nx == 'w' || nx == 'W' || nx == 's' || nx == 'S' || nx == 'b' || nx == 'B' || nx == 'n') {
                if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
                clen = 0u;
                continue;
            }
            lit_b = (nx == 't') ? (uint8_t)'\t' : (nx == 'r') ? (uint8_t)'\r' : (uint8_t)nx;
        }
        if (lit_b == '\n') {
            if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
            clen = 0u;
            continue;
        }
        if (clen < sizeof(cur)) {
            cur[clen++] = icase ? prpl_ascii_low(lit_b) : lit_b;
        }
    }
    if (clen > blen) { memcpy(best, cur, clen); blen = clen; }
    if (blen > 0u && blen <= sizeof(prog->lit)) {
        memcpy(prog->lit, best, blen);
        prog->lit_len = blen;
    }
}

static const uint8_t *prpl_memmem_icase_simd(const uint8_t *hay, size_t hlen,
                                             const uint8_t *needle_low, size_t nlen) {
    if (nlen == 0u) return hay;
    if (nlen > hlen) return NULL;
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
        __m256i cl = _mm256_or_si256(_mm256_loadu_si256((const __m256i *)(hay + i + nlen - 1u)), vmask);
        uint32_t m = (uint32_t)_mm256_movemask_epi8(
            _mm256_and_si256(_mm256_cmpeq_epi8(cf, vf), _mm256_cmpeq_epi8(cl, vl)));
        while (m != 0u) {
            unsigned bit = (unsigned)__builtin_ctz(m);
            size_t off = i + (size_t)bit;
            bool ok = true;
            for (size_t j = 0u; j < nlen; ++j) {
                if (prpl_ascii_low(hay[off + j]) != needle_low[j]) { ok = false; break; }
            }
            if (ok) return hay + off;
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
            bool ok = true;
            for (size_t j = 0u; j < nlen; ++j) {
                if (prpl_ascii_low(hay[off + j]) != needle_low[j]) { ok = false; break; }
            }
            if (ok) return hay + off;
            m &= (m - 1u);
        }
    }
#endif
    for (; i < lim; ++i) {
        if ((uint8_t)(hay[i] | 0x20u) == f0_fold && (uint8_t)(hay[i + nlen - 1u] | 0x20u) == fl_fold) {
            bool ok = true;
            for (size_t j = 0u; j < nlen; ++j) {
                if (prpl_ascii_low(hay[i + j]) != needle_low[j]) { ok = false; break; }
            }
            if (ok) return hay + i;
        }
    }
    return NULL;
}

static bool prpl_rx_compile(prpl_rx_prog_t *prog, const char *pat, bool icase, bool fixed) {
    memset(prog, 0, sizeof(*prog));
    prog->icase = icase;
    prog->ok = true;
    size_t plen = strlen(pat);
    bool meta = false;
    if (!fixed) {
        for (size_t i = 0; i < plen; ++i) {
            char c = pat[i];
            if (c == '.' || c == '^' || c == '$' || c == '*' || c == '+' || c == '?' ||
                c == '(' || c == ')' || c == '[' || c == ']' || c == '{' || c == '}' ||
                c == '|' || c == '\\') {
                meta = true;
                break;
            }
        }
    }
    if ((fixed || !meta) && plen <= sizeof(prog->lit)) {
        prog->is_pure_lit = true;
        prog->lit_len = plen;
        for (size_t i = 0; i < plen; ++i) {
            prog->lit[i] = icase ? prpl_ascii_low((uint8_t)pat[i]) : (uint8_t)pat[i];
        }
        return true;
    }
    prpl_rx_parser_t ps = { (const uint8_t *)pat, plen, 0u, prog };
    prpl_rx_frag_t f = prpl_rx_parse_alt(&ps);
    if (ps.pos != plen || !prog->ok) {
        prog->ok = false;
        return false;
    }
    int m = prpl_rx_emit(prog, RX_MATCH);
    prpl_rx_patch(prog, &f, m);
    prog->start = f.start;
    if (prog->ok) {
        prpl_rx_extract_prefilter(prog, pat, plen, icase);
    }
    return prog->ok;
}

static bool prpl_rx_lit_in_slice(const uint8_t *buf, size_t len,
                                 const uint8_t *lit, size_t llen, bool icase) {
    if (llen == 0u) return true;
    if (llen > len) return false;
    if (!icase) {
        return prpl_memmem_simd(buf, len, lit, llen) != NULL;
    }
    return prpl_memmem_icase_simd(buf, len, lit, llen) != NULL;
}

typedef struct {
    int list_a[PRPL_RX_MAX_STATES];
    int list_b[PRPL_RX_MAX_STATES];
    uint32_t seen[PRPL_RX_MAX_STATES];
    uint32_t gen;
} prpl_rx_vm_t;

static void prpl_rx_add_state(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm,
                              int *list, int *llen, int pc,
                              const uint8_t *buf, size_t len, size_t pos) {
    int stack[PRPL_RX_MAX_STATES];
    int sp = 0;
    if (pc < 0 || pc >= p->count || vm->seen[pc] == vm->gen) return;
    vm->seen[pc] = vm->gen;
    stack[sp++] = pc;
    while (sp > 0) {
        int s = stack[--sp];
        const prpl_rx_inst_t *in = &p->insts[s];
        if (in->op == RX_SPLIT) {
            if (in->out2 >= 0 && in->out2 < p->count && vm->seen[in->out2] != vm->gen && sp < (int)PRPL_RX_MAX_STATES) {
                vm->seen[in->out2] = vm->gen;
                stack[sp++] = in->out2;
            }
            if (in->out1 >= 0 && in->out1 < p->count && vm->seen[in->out1] != vm->gen && sp < (int)PRPL_RX_MAX_STATES) {
                vm->seen[in->out1] = vm->gen;
                stack[sp++] = in->out1;
            }
        } else if (in->op == RX_BOL) {
            if ((pos == 0u || buf[pos - 1u] == '\n') && in->out1 >= 0 && in->out1 < p->count &&
                vm->seen[in->out1] != vm->gen && sp < (int)PRPL_RX_MAX_STATES) {
                vm->seen[in->out1] = vm->gen;
                stack[sp++] = in->out1;
            }
        } else if (in->op == RX_EOL) {
            if ((pos == len || buf[pos] == '\n') && in->out1 >= 0 && in->out1 < p->count &&
                vm->seen[in->out1] != vm->gen && sp < (int)PRPL_RX_MAX_STATES) {
                vm->seen[in->out1] = vm->gen;
                stack[sp++] = in->out1;
            }
        } else {
            list[(*llen)++] = s;
        }
    }
}

static bool prpl_rx_match_line(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm,
                               const uint8_t *buf, size_t len) {
    if (p->is_pure_lit) {
        return prpl_rx_lit_in_slice(buf, len, p->lit, p->lit_len, p->icase);
    }
    int *cur = vm->list_a;
    int *nxt = vm->list_b;
    int clen = 0;
    vm->gen++;
    if (vm->gen == 0u) {
        memset(vm->seen, 0, sizeof(vm->seen));
        vm->gen = 1u;
    }
    for (size_t pos = 0; pos <= len; ++pos) {
        prpl_rx_add_state(p, vm, cur, &clen, p->start, buf, len, pos);
        for (int i = 0; i < clen; ++i) {
            if (p->insts[cur[i]].op == RX_MATCH) return true;
        }
        if (pos == len) break;
        uint8_t b = buf[pos];
        int nlen = 0;
        vm->gen++;
        if (vm->gen == 0u) {
            memset(vm->seen, 0, sizeof(vm->seen));
            vm->gen = 1u;
        }
        for (int i = 0; i < clen; ++i) {
            const prpl_rx_inst_t *in = &p->insts[cur[i]];
            bool step = false;
            if (in->op == RX_BYTE) {
                step = p->icase ? (prpl_ascii_low(b) == prpl_ascii_low(in->ch)) : (b == in->ch);
            } else if (in->op == RX_ANY) {
                step = (b != '\n');
            } else if (in->op == RX_CLASS) {
                bool h = prpl_rx_bit_get(in->bits, b);
                if (!h && p->icase) {
                    h = prpl_rx_bit_get(in->bits, prpl_ascii_low(b)) ||
                        prpl_rx_bit_get(in->bits, (b >= 'a' && b <= 'z') ? (uint8_t)(b - 32u) : b);
                }
                step = in->negated ? !h : h;
            }
            if (step && in->out1 >= 0) {
                prpl_rx_add_state(p, vm, nxt, &nlen, in->out1, buf, len, pos + 1u);
            }
        }
        int *tmp = cur; cur = nxt; nxt = tmp;
        clen = nlen;
    }
    return false;
}

static void prpl_rx_emit_match_line(bool print_direct, prpl_val_t *lines_out,
                                    const char *prefix, bool show_lno, uint64_t lno,
                                    const uint8_t *line, size_t llen) {
    if (llen > 0u && line[llen - 1u] == '\r') llen--;
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    if (print_direct) {
        if (prefix[0] && show_lno) {
            fprintf(stdout, "%s:%" PRIu64 ":", prefix, lno);
        } else if (prefix[0]) {
            fprintf(stdout, "%s:", prefix);
        } else if (show_lno) {
            fprintf(stdout, "%" PRIu64 ":", lno);
        }
        fwrite(line, 1u, llen, stdout);
        fputc('\n', stdout);
        return;
    }
#else
    (void)print_direct;
#endif
    char hdr[512];
    int hlen = 0;
    if (prefix[0] && show_lno) hlen = snprintf(hdr, sizeof(hdr), "%s:%" PRIu64 ":", prefix, lno);
    else if (prefix[0]) hlen = snprintf(hdr, sizeof(hdr), "%s:", prefix);
    else if (show_lno) hlen = snprintf(hdr, sizeof(hdr), "%" PRIu64 ":", lno);
    if (hlen < 0) hlen = 0;
    if (hlen >= (int)sizeof(hdr)) hlen = (int)sizeof(hdr) - 1;
    char *s = (char *)prpl_rt_alloc((size_t)hlen + llen + 1u);
    if (hlen > 0) memcpy(s, hdr, (size_t)hlen);
    if (llen > 0u) memcpy(s + hlen, line, llen);
    s[(size_t)hlen + llen] = '\0';
    pv_list_push_mut(lines_out->as.list, pv_text(s));
}

static prpl_val_t pv_std_regex_search_file(const char *pat, const char *path, prpl_val_t opts) {
    bool fixed = pv_truthy(pv_rec_get_field(opts, "fixed"));
    bool icase = pv_truthy(pv_rec_get_field(opts, "ignore_case"));
    bool invert = pv_truthy(pv_rec_get_field(opts, "invert"));
    bool show_lno = pv_truthy(pv_rec_get_field(opts, "line_numbers"));
    bool count_only = pv_truthy(pv_rec_get_field(opts, "count_only"));
    bool files_only = pv_truthy(pv_rec_get_field(opts, "files_only"));
    bool print_direct = pv_truthy(pv_rec_get_field(opts, "print_direct"));
    prpl_val_t mc_v = pv_rec_get_field(opts, "max_count");
    int64_t max_count = (mc_v.tag == PV_INT) ? mc_v.as.i : 0;
    prpl_val_t pfx_v = pv_rec_get_field(opts, "prefix");
    const char *prefix = (pfx_v.tag == PV_TEXT && pfx_v.as.s) ? pfx_v.as.s : "";

    prpl_val_t res = pv_rec_new();
    prpl_val_t lines = pv_list_new();
    int64_t matches = 0;
    int64_t total_bytes = 0;

    prpl_rx_prog_t *prog = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
    prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
    if (!prog || !vm || !prpl_rx_compile(prog, pat, icase, fixed)) {
        free(prog); free(vm);
        pv_rec_set_mut(res.as.rec, "matches", pv_int(0));
        pv_rec_set_mut(res.as.rec, "bytes", pv_int(0));
        pv_rec_set_mut(res.as.rec, "lines", lines);
        return res;
    }

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    FILE *fp = fopen(path, "rb");
    if (fp) {
        const size_t CHUNK = 262144u;
        size_t cap = CHUNK + 65536u;
        uint8_t *buf = (uint8_t *)malloc(cap);
        size_t carry = 0u;
        uint64_t lno = 0u;
        bool done = false;
        /* SIMD bulk fast path for literals (case-sensitive & -i) AND regexes with mandatory prefilter */
        bool simd_fast = !invert && prog->lit_len > 0u;

        while (buf && !done) {
            if (carry + CHUNK > cap) {
                size_t ncap = (carry + CHUNK) * 2u;
                uint8_t *nb = (uint8_t *)realloc(buf, ncap);
                if (!nb) break;
                buf = nb;
                cap = ncap;
            }
            size_t got = fread(buf + carry, 1u, CHUNK, fp);
            total_bytes += (int64_t)got;
            size_t avail = carry + got;
            if (avail == 0u) break;
            bool eof = (got < CHUNK);

            size_t scan_end = avail;
            if (!eof) {
                /* Process only complete lines up to the last '\n'. */
                size_t last_nl = avail;
                while (last_nl > 0u && buf[last_nl - 1u] != '\n') last_nl--;
                if (last_nl > 0u) scan_end = last_nl;
                else { carry = avail; continue; }
            }

            if (simd_fast) {
                size_t pos = 0u;
                size_t lno_pos = 0u;
                while (pos < scan_end) {
                    const uint8_t *hit = icase
                        ? prpl_memmem_icase_simd(buf + pos, scan_end - pos, prog->lit, prog->lit_len)
                        : prpl_memmem_simd(buf + pos, scan_end - pos, prog->lit, prog->lit_len);
                    if (!hit) {
                        if (show_lno) {
                            const uint8_t *p = buf + lno_pos;
                            const uint8_t *endp = buf + scan_end;
                            while (p < endp) {
                                const uint8_t *nl = prpl_memchr_simd(p, (size_t)(endp - p), '\n');
                                if (!nl) break;
                                lno++;
                                p = nl + 1;
                            }
                        }
                        break;
                    }
                    size_t hidx = (size_t)(hit - buf);
                    size_t ls = hidx;
                    while (ls > pos && buf[ls - 1u] != '\n') ls--;
                    const uint8_t *nl = prpl_memchr_simd(buf + hidx, scan_end - hidx, '\n');
                    size_t le = nl ? (size_t)(nl - buf) : scan_end;
                    if (show_lno) {
                        const uint8_t *p = buf + lno_pos;
                        const uint8_t *stopp = buf + ls;
                        while (p < stopp) {
                            const uint8_t *n2 = prpl_memchr_simd(p, (size_t)(stopp - p), '\n');
                            if (!n2) break;
                            lno++;
                            p = n2 + 1;
                        }
                        lno_pos = le < scan_end ? le + 1u : scan_end;
                        lno++;
                    }
                    bool ok = prog->is_pure_lit || prpl_rx_match_line(prog, vm, buf + ls, le - ls);
                    if (ok) {
                        matches++;
                        if (!count_only && !files_only) {
                            prpl_rx_emit_match_line(print_direct, &lines, prefix, show_lno, lno, buf + ls, le - ls);
                        }
                        if ((files_only && matches >= 1) || (max_count > 0 && matches >= max_count)) {
                            done = true;
                            break;
                        }
                    }
                    pos = (le < scan_end) ? le + 1u : scan_end;
                }
            } else {
                size_t pos = 0u;
                while (pos < scan_end) {
                    const uint8_t *nl = prpl_memchr_simd(buf + pos, scan_end - pos, '\n');
                    size_t le = nl ? (size_t)(nl - buf) : scan_end;
                    lno++;
                    bool raw = prpl_rx_match_line(prog, vm, buf + pos, le - pos);
                    if (invert ? !raw : raw) {
                        matches++;
                        if (!count_only && !files_only) {
                            prpl_rx_emit_match_line(print_direct, &lines, prefix, show_lno, lno, buf + pos, le - pos);
                        }
                        if ((files_only && matches >= 1) || (max_count > 0 && matches >= max_count)) {
                            done = true;
                            break;
                        }
                    }
                    pos = (le < scan_end) ? le + 1u : scan_end;
                }
            }

            carry = avail - scan_end;
            if (carry > 0u) memmove(buf, buf + scan_end, carry);
            if (eof) break;
        }
        free(buf);
        fclose(fp);
    }
#else
    (void)path;
    (void)invert;
    (void)show_lno;
    (void)count_only;
    (void)files_only;
    (void)print_direct;
    (void)max_count;
    (void)prefix;
#endif

    free(prog);
    free(vm);
    pv_rec_set_mut(res.as.rec, "matches", pv_int(matches));
    pv_rec_set_mut(res.as.rec, "bytes", pv_int(total_bytes));
    pv_rec_set_mut(res.as.rec, "lines", lines);
    return res;
}

static prpl_val_t pv_std_regex(const char *method, int argc, const prpl_val_t *argv) {
    const char *pat = (argc >= 1) ? pv_to_str(argv[0]) : "";
    if (strcmp(method, "is_match") == 0 || strcmp(method, "is_match_i") == 0) {
        const char *hay = (argc >= 2) ? pv_to_str(argv[1]) : "";
        bool icase = (strcmp(method, "is_match_i") == 0);
        prpl_rx_prog_t *prog = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
        prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
        bool hit = false;
        if (prog && vm && prpl_rx_compile(prog, pat, icase, false)) {
            hit = prpl_rx_match_line(prog, vm, (const uint8_t *)hay, strlen(hay));
        }
        free(prog);
        free(vm);
        return pv_bool(hit);
    }
    if (strcmp(method, "search_file") == 0) {
        const char *path = (argc >= 2) ? pv_to_str(argv[1]) : "";
        prpl_val_t opts = (argc >= 3) ? argv[2] : pv_rec_new();
        return pv_std_regex_search_file(pat, path, opts);
    }
    if (strcmp(method, "find_all") == 0) {
        prpl_val_t out = pv_list_new();
        const char *hay = (argc >= 2) ? pv_to_str(argv[1]) : "";
        prpl_rx_prog_t *prog = (prpl_rx_prog_t *)malloc(sizeof(prpl_rx_prog_t));
        prpl_rx_vm_t *vm = (prpl_rx_vm_t *)calloc(1u, sizeof(prpl_rx_vm_t));
        if (prog && vm && prpl_rx_compile(prog, pat, false, false)) {
            if (prog->is_pure_lit && prog->lit_len > 0u) {
                const uint8_t *hb = (const uint8_t *)hay;
                size_t hl = strlen(hay);
                size_t pos = 0u;
                while (pos < hl) {
                    const uint8_t *hit = prpl_memmem_simd(hb + pos, hl - pos, prog->lit, prog->lit_len);
                    if (!hit) break;
                    char *s = (char *)prpl_rt_alloc(prog->lit_len + 1u);
                    memcpy(s, hit, prog->lit_len);
                    s[prog->lit_len] = '\0';
                    pv_list_push_mut(out.as.list, pv_text(s));
                    pos = (size_t)(hit - hb) + prog->lit_len;
                }
            } else {
                const uint8_t *hb = (const uint8_t *)hay;
                size_t hl = strlen(hay);
                size_t pos = 0u;
                while (pos <= hl) {
                    bool found = false;
                    size_t best_end = pos;
                    int *cur = vm->list_a;
                    int *nxt = vm->list_b;
                    int clen = 0;
                    vm->gen++;
                    if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
                    prpl_rx_add_state(prog, vm, cur, &clen, prog->start, hb, hl, pos);
                    for (size_t cur_pos = pos; cur_pos <= hl; ++cur_pos) {
                        for (int i = 0; i < clen; ++i) {
                            if (prog->insts[cur[i]].op == RX_MATCH) { found = true; best_end = cur_pos; }
                        }
                        if (cur_pos == hl || clen == 0) break;
                        uint8_t b = hb[cur_pos];
                        int nlen = 0;
                        vm->gen++;
                        if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
                        for (int i = 0; i < clen; ++i) {
                            const prpl_rx_inst_t *in = &prog->insts[cur[i]];
                            bool step = false;
                            if (in->op == RX_BYTE) step = (b == in->ch);
                            else if (in->op == RX_ANY) step = (b != '\n');
                            else if (in->op == RX_CLASS) {
                                bool h = prpl_rx_bit_get(in->bits, b);
                                step = in->negated ? !h : h;
                            }
                            if (step && in->out1 >= 0) {
                                prpl_rx_add_state(prog, vm, nxt, &nlen, in->out1, hb, hl, cur_pos + 1u);
                            }
                        }
                        int *tmp = cur; cur = nxt; nxt = tmp;
                        clen = nlen;
                    }
                    if (found) {
                        size_t mlen = best_end - pos;
                        char *s = (char *)prpl_rt_alloc(mlen + 1u);
                        if (mlen > 0u) memcpy(s, hb + pos, mlen);
                        s[mlen] = '\0';
                        pv_list_push_mut(out.as.list, pv_text(s));
                        pos = (best_end > pos) ? best_end : (pos + 1u);
                    } else {
                        pos++;
                    }
                }
            }
        }
        free(prog);
        free(vm);
        return out;
    }
    return pv_null();
}
"#;
