//! Pure-MIT ISO C11 `std/fs` (nested `.gitignore`/`.ignore`/`.rgignore` with `!` negation,
//! multi-glob, file-type filters, cycle-safe `-L` symlinks, `--max-depth`, binary skip, TTY/pipe)
//! and `std/regex` (SIMD literal/case-fold prefilter + linear-time Thompson NFA with `{m,n}`,
//! `\b`/`\B`, word/line modes, and exact leftmost-longest span extraction).

/// C11 runtime implementation for `std/fs` and `std/regex` compiler/matcher (part 4C).
pub const PRPL_VAL_RUNTIME_PART4C: &str = r#"
/* ===== std/fs & std/regex Core (Part 4C) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>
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

static bool prpl_type_matches_name(const char *tname, const char *fname) {
    static const struct { const char *t; const char *ext; } tbl[] = {
        {"rust", "*.rs"}, {"prpl", "*.prpl"}, {"c", "*.c"}, {"c", "*.h"},
        {"cpp", "*.cpp"}, {"cpp", "*.cc"}, {"cpp", "*.cxx"}, {"cpp", "*.hpp"}, {"cpp", "*.hh"}, {"cpp", "*.h"},
        {"py", "*.py"}, {"py", "*.pyi"}, {"js", "*.js"}, {"js", "*.mjs"}, {"js", "*.cjs"}, {"js", "*.jsx"},
        {"ts", "*.ts"}, {"ts", "*.mts"}, {"ts", "*.tsx"}, {"md", "*.md"}, {"md", "*.markdown"},
        {"json", "*.json"}, {"json", "*.jsonl"}, {"json", "*.ndjson"},
        {"toml", "*.toml"}, {"sh", "*.sh"}, {"sh", "*.bash"}, {"sh", "*.zsh"},
        {"go", "*.go"}, {"html", "*.html"}, {"html", "*.htm"}, {"css", "*.css"},
        {"yaml", "*.yaml"}, {"yaml", "*.yml"}, {"xml", "*.xml"}, {"sql", "*.sql"},
        {"txt", "*.txt"}, {"java", "*.java"}, {"make", "Makefile"}, {"make", "*.mk"},
    };
    size_t n = sizeof(tbl) / sizeof(tbl[0]);
    for (size_t i = 0; i < n; ++i) {
        if (strcmp(tbl[i].t, tname) == 0 && prpl_glob_match(tbl[i].ext, fname)) {
            return true;
        }
    }
    return false;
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
    v->len = 0u;
    v->cap = 0u;
}

static void prpl_strvec_pop_to(prpl_strvec_t *v, size_t mark) {
    while (v->len > mark) {
        free(v->items[--v->len]);
    }
}

static int prpl_str_cmp(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static bool prpl_fs_is_binary(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp) return false;
    uint8_t buf[8192];
    size_t n = fread(buf, 1u, sizeof(buf), fp);
    fclose(fp);
    return prpl_memchr_simd(buf, n, 0u) != NULL;
}

static void prpl_load_ignore_file(const char *path, prpl_strvec_t *ig) {
    FILE *fp = fopen(path, "rb");
    if (!fp) return;
    char line[512];
    while (fgets(line, sizeof(line), fp)) {
        size_t len = strlen(line);
        while (len > 0 && (line[len - 1] == '\n' || line[len - 1] == '\r' || line[len - 1] == ' ')) {
            line[--len] = '\0';
        }
        char *p = line;
        while (*p == ' ' || *p == '\t') p++;
        if (!*p || *p == '#') continue;
        size_t pl = strlen(p);
        while (pl > 0 && p[pl - 1] == '/') p[--pl] = '\0';
        if (pl > 0) prpl_strvec_push(ig, p);
    }
    fclose(fp);
}

static void prpl_load_dir_ignores(const char *dir, prpl_strvec_t *ig) {
    static const char *names[3] = { ".gitignore", ".ignore", ".rgignore" };
    for (int i = 0; i < 3; ++i) {
        char path[4096];
        snprintf(path, sizeof(path), "%s/%s", dir, names[i]);
        prpl_load_ignore_file(path, ig);
    }
}

static bool prpl_is_ignored(const prpl_strvec_t *ig, const char *name, const char *rel) {
    bool ignored = false;
    for (size_t i = 0; i < ig->len; ++i) {
        const char *rule = ig->items[i];
        bool neg = (rule[0] == '!');
        const char *pat = neg ? (rule + 1) : rule;
        if (!pat[0]) continue;
        bool hit = prpl_glob_match(pat, name) || prpl_glob_match(pat, rel);
        if (hit) ignored = !neg;
    }
    return ignored;
}

typedef struct {
    prpl_strvec_t globs;
    prpl_strvec_t types;
    prpl_strvec_t types_not;
    bool hidden;
    bool no_ignore;
    bool follow;
    bool text_binary;
    int max_depth;
    dev_t anc_dev[128];
    ino_t anc_ino[128];
    int anc_len;
} prpl_walk_cfg_t;

static bool prpl_walk_matches_filters(const prpl_walk_cfg_t *cfg, const char *name, const char *rel) {
    if (cfg->globs.len > 0u) {
        bool has_pos = false;
        bool pos_hit = false;
        for (size_t i = 0; i < cfg->globs.len; ++i) {
            const char *g = cfg->globs.items[i];
            if (g[0] == '!') {
                const char *ng = g + 1;
                if (prpl_glob_match(ng, name) || prpl_glob_match(ng, rel)) return false;
            } else {
                has_pos = true;
                if (prpl_glob_match(g, name) || prpl_glob_match(g, rel)) pos_hit = true;
            }
        }
        if (has_pos && !pos_hit) return false;
    }
    if (cfg->types.len > 0u) {
        bool hit = false;
        for (size_t i = 0; i < cfg->types.len; ++i) {
            if (prpl_type_matches_name(cfg->types.items[i], name)) { hit = true; break; }
        }
        if (!hit) return false;
    }
    for (size_t i = 0; i < cfg->types_not.len; ++i) {
        if (prpl_type_matches_name(cfg->types_not.items[i], name)) return false;
    }
    return true;
}

static bool prpl_anc_contains(const prpl_walk_cfg_t *cfg, dev_t d, ino_t ino) {
    for (int i = 0; i < cfg->anc_len; ++i) {
        if (cfg->anc_dev[i] == d && cfg->anc_ino[i] == ino) return true;
    }
    return false;
}

static void prpl_walk_dir_rec(const char *cur, int depth, prpl_walk_cfg_t *cfg,
                              prpl_strvec_t *ig, prpl_strvec_t *out) {
    if (cfg->max_depth > 0 && depth > cfg->max_depth) return;
    DIR *d = opendir(cur);
    if (!d) return;
    size_t ig_mark = ig->len;
    if (!cfg->no_ignore) {
        prpl_load_dir_ignores(cur, ig);
    }
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        const char *name = ent->d_name;
        if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
        if (strcmp(name, ".git") == 0) continue;
        if (!cfg->hidden && name[0] == '.') continue;
        size_t need = strlen(cur) + strlen(name) + 4u;
        char *child = (char *)malloc(need);
        if (!child) continue;
        if (strcmp(cur, ".") == 0) {
            snprintf(child, need, "%s", name);
        } else {
            size_t cl = strlen(cur);
            if (cl > 0 && cur[cl - 1] == '/') snprintf(child, need, "%s%s", cur, name);
            else snprintf(child, need, "%s/%s", cur, name);
        }
        if (!cfg->no_ignore && prpl_is_ignored(ig, name, child)) {
            free(child);
            continue;
        }
        struct stat st;
        int rc = cfg->follow ? stat(child, &st) : lstat(child, &st);
        if (rc == 0) {
            if (!cfg->follow && S_ISLNK(st.st_mode)) {
                free(child);
                continue;
            }
            if (S_ISDIR(st.st_mode)) {
                if (cfg->max_depth == 0 || depth < cfg->max_depth) {
                    if (!prpl_anc_contains(cfg, st.st_dev, st.st_ino) && cfg->anc_len < 128) {
                        cfg->anc_dev[cfg->anc_len] = st.st_dev;
                        cfg->anc_ino[cfg->anc_len] = st.st_ino;
                        cfg->anc_len++;
                        prpl_walk_dir_rec(child, depth + 1, cfg, ig, out);
                        cfg->anc_len--;
                    }
                }
            } else if (S_ISREG(st.st_mode)) {
                if (prpl_walk_matches_filters(cfg, name, child) &&
                    (cfg->text_binary || !prpl_fs_is_binary(child))) {
                    prpl_strvec_push(out, child);
                }
            }
        }
        free(child);
    }
    closedir(d);
    prpl_strvec_pop_to(ig, ig_mark);
}

static void prpl_copy_vlist_to_strvec(prpl_val_t v, prpl_strvec_t *dst) {
    if (v.tag == PV_LIST && v.as.list) {
        for (int64_t i = 0; i < v.as.list->len; ++i) {
            const char *s = pv_to_str(v.as.list->items[i]);
            if (s && s[0]) prpl_strvec_push(dst, s);
        }
    } else if (v.tag == PV_TEXT && v.as.s && v.as.s[0]) {
        prpl_strvec_push(dst, v.as.s);
    }
}
#endif

static prpl_val_t pv_std_fs(const char *method, int argc, const prpl_val_t *argv) {
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(_WIN32)
    if (strcmp(method, "is_stdin_pipe") == 0) {
        return pv_bool(isatty(STDIN_FILENO) == 0);
    }
    if (strcmp(method, "is_stdout_tty") == 0) {
        return pv_bool(isatty(STDOUT_FILENO) != 0);
    }
    const char *path = (argc >= 1) ? pv_to_str(argv[0]) : "";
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
        if (stat(path, &st) == 0) return pv_int((int64_t)st.st_size);
        return pv_int(-1);
    }
    if (strcmp(method, "walk") == 0 || strcmp(method, "walk_opts") == 0) {
        prpl_walk_cfg_t cfg;
        memset(&cfg, 0, sizeof(cfg));
        if (strcmp(method, "walk_opts") == 0 && argc >= 2) {
            prpl_val_t o = argv[1];
            prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "globs"), &cfg.globs);
            prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "types"), &cfg.types);
            prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "types_not"), &cfg.types_not);
            cfg.hidden = pv_truthy(pv_rec_get_field(o, "hidden"));
            cfg.no_ignore = pv_truthy(pv_rec_get_field(o, "no_ignore"));
            cfg.follow = pv_truthy(pv_rec_get_field(o, "follow"));
            cfg.text_binary = pv_truthy(pv_rec_get_field(o, "text_binary"));
            prpl_val_t md = pv_rec_get_field(o, "max_depth");
            cfg.max_depth = (md.tag == PV_INT && md.as.i > 0) ? (int)md.as.i : 0;
        } else {
            const char *glob = (argc >= 2) ? pv_to_str(argv[1]) : "";
            if (glob && glob[0]) prpl_strvec_push(&cfg.globs, glob);
            cfg.hidden = (argc >= 3) && pv_truthy(argv[2]);
            cfg.no_ignore = (argc >= 4) && pv_truthy(argv[3]);
        }
        prpl_strvec_t files = {NULL, 0u, 0u};
        prpl_strvec_t ig = {NULL, 0u, 0u};
        if (strcmp(path, "-") == 0) {
            prpl_strvec_push(&files, "-");
        } else if (stat(path, &st) == 0) {
            if (S_ISREG(st.st_mode)) {
                prpl_strvec_push(&files, path);
            } else if (S_ISDIR(st.st_mode)) {
                cfg.anc_dev[0] = st.st_dev;
                cfg.anc_ino[0] = st.st_ino;
                cfg.anc_len = 1;
                prpl_walk_dir_rec(path, 1, &cfg, &ig, &files);
            }
        }
        if (files.len > 1u) {
            qsort(files.items, files.len, sizeof(char *), prpl_str_cmp);
        }
        prpl_val_t out = pv_list_new();
        for (size_t i = 0; i < files.len; ++i) {
            pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(files.items[i])));
        }
        prpl_strvec_free(&files);
        prpl_strvec_free(&ig);
        prpl_strvec_free(&cfg.globs);
        prpl_strvec_free(&cfg.types);
        prpl_strvec_free(&cfg.types_not);
        return out;
    }
#else
    (void)method; (void)argc; (void)argv;
    if (strcmp(method, "is_stdin_pipe") == 0 || strcmp(method, "is_stdout_tty") == 0) return pv_bool(false);
    if (strcmp(method, "walk") == 0 || strcmp(method, "walk_opts") == 0) return pv_list_new();
#endif
    return pv_null();
}

/* ---- Linear-Time Thompson NFA Regex Engine (O(N * M), zero ReDoS) ---- */
#define PRPL_RX_MAX_STATES 2048u
#define PRPL_RX_MAX_DEPTH 64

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
    return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') ||
           (b >= '0' && b <= '9') || b == '_';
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
        if (s < 0 || s >= p->count) continue;
        if (f->out_slot[i] == 0u) p->insts[s].out1 = target;
        else p->insts[s].out2 = target;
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

static void prpl_rx_fill_shorthand(uint8_t bits[32], uint8_t esc) {
    if (esc == 'd' || esc == 'D') {
        for (int c = 0; c < 256; ++c) {
            bool is_d = (c >= '0' && c <= '9');
            if ((esc == 'd') ? is_d : !is_d) prpl_rx_bit_set(bits, (uint8_t)c);
        }
    } else if (esc == 'w' || esc == 'W') {
        for (int c = 0; c < 256; ++c) {
            bool is_w = prpl_is_word_byte((uint8_t)c);
            if ((esc == 'w') ? is_w : !is_w) prpl_rx_bit_set(bits, (uint8_t)c);
        }
    } else if (esc == 's' || esc == 'S') {
        for (int c = 0; c < 256; ++c) {
            bool is_s = (c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v');
            if ((esc == 's') ? is_s : !is_s) prpl_rx_bit_set(bits, (uint8_t)c);
        }
    }
}

static uint8_t prpl_rx_decode_esc_byte(uint8_t e) {
    if (e == 'n') return '\n';
    if (e == 'r') return '\r';
    if (e == 't') return '\t';
    return e;
}

static prpl_rx_frag_t prpl_rx_parse_class(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    int s = prpl_rx_emit(ps->prog, RX_CLASS);
    if (s < 0) return f;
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
            if (e == 'd' || e == 'D' || e == 'w' || e == 'W' || e == 's' || e == 'S') {
                prpl_rx_fill_shorthand(ps->prog->insts[s].bits, e);
                continue;
            }
            c = prpl_rx_decode_esc_byte(e);
        }
        if (ps->pos + 1u < ps->len && ps->pat[ps->pos] == '-' && ps->pat[ps->pos + 1u] != ']') {
            ps->pos++;
            uint8_t hi = ps->pat[ps->pos++];
            if (hi == '\\' && ps->pos < ps->len) hi = prpl_rx_decode_esc_byte(ps->pat[ps->pos++]);
            for (int v = (int)c; v <= (int)hi; ++v) prpl_rx_bit_set(ps->prog->insts[s].bits, (uint8_t)v);
        } else {
            prpl_rx_bit_set(ps->prog->insts[s].bits, c);
        }
    }
    ps->prog->ok = false;
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_atom(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    if (ps->pos >= ps->len || !ps->prog->ok) { ps->prog->ok = false; return f; }
    if (ps->depth >= PRPL_RX_MAX_DEPTH) { ps->prog->ok = false; return f; }
    uint8_t b = ps->pat[ps->pos++];
    if (b == '(') {
        if (ps->pos + 1u < ps->len && ps->pat[ps->pos] == '?' && ps->pat[ps->pos + 1u] == ':') {
            ps->pos += 2u; /* non-capturing group (?:...) */
        }
        ps->depth++;
        f = prpl_rx_parse_alt(ps);
        ps->depth--;
        if (ps->pos >= ps->len || ps->pat[ps->pos] != ')') { ps->prog->ok = false; return f; }
        ps->pos++;
        return f;
    }
    if (b == '[') return prpl_rx_parse_class(ps);
    int s = -1;
    if (b == '.') {
        s = prpl_rx_emit(ps->prog, RX_ANY);
    } else if (b == '^') {
        s = prpl_rx_emit(ps->prog, RX_BOL);
    } else if (b == '$') {
        s = prpl_rx_emit(ps->prog, RX_EOL);
    } else if (b == '\\') {
        if (ps->pos >= ps->len) { ps->prog->ok = false; return f; }
        uint8_t e = ps->pat[ps->pos++];
        if (e == 'b') {
            s = prpl_rx_emit(ps->prog, RX_WORD_BOUND);
        } else if (e == 'B') {
            s = prpl_rx_emit(ps->prog, RX_NOT_WORD_BOUND);
        } else if (e == 'd' || e == 'D' || e == 'w' || e == 'W' || e == 's' || e == 'S') {
            s = prpl_rx_emit(ps->prog, RX_CLASS);
            if (s >= 0) prpl_rx_fill_shorthand(ps->prog->insts[s].bits, e);
        } else {
            s = prpl_rx_emit(ps->prog, RX_BYTE);
            if (s >= 0) ps->prog->insts[s].ch = prpl_rx_decode_esc_byte(e);
        }
    } else {
        s = prpl_rx_emit(ps->prog, RX_BYTE);
        if (s >= 0) ps->prog->insts[s].ch = b;
    }
    if (s >= 0) {
        f.start = s;
        f.outs[0] = s;
        f.out_slot[0] = 0u;
        f.out_len = 1;
    }
    return f;
}

static bool prpl_rx_try_parse_brace(prpl_rx_parser_t *ps, int *min_out, int *max_out, bool *unbounded) {
    size_t save = ps->pos;
    if (save >= ps->len || ps->pat[save] != '{') return false;
    size_t p = save + 1u;
    int lo = 0;
    bool has_lo = false;
    while (p < ps->len && ps->pat[p] >= '0' && ps->pat[p] <= '9') {
        has_lo = true;
        lo = lo * 10 + (int)(ps->pat[p++] - '0');
        if (lo > 64) { ps->prog->ok = false; return false; }
    }
    if (!has_lo) return false;
    if (p < ps->len && ps->pat[p] == '}') {
        ps->pos = p + 1u;
        *min_out = lo; *max_out = lo; *unbounded = false;
        return true;
    }
    if (p < ps->len && ps->pat[p] == ',') {
        p++;
        if (p < ps->len && ps->pat[p] == '}') {
            ps->pos = p + 1u;
            *min_out = lo; *max_out = lo; *unbounded = true;
            return true;
        }
        int hi = 0;
        bool has_hi = false;
        while (p < ps->len && ps->pat[p] >= '0' && ps->pat[p] <= '9') {
            has_hi = true;
            hi = hi * 10 + (int)(ps->pat[p++] - '0');
            if (hi > 64) { ps->prog->ok = false; return false; }
        }
        if (has_hi && hi >= lo && p < ps->len && ps->pat[p] == '}') {
            ps->pos = p + 1u;
            *min_out = lo; *max_out = hi; *unbounded = false;
            return true;
        }
    }
    return false;
}

static prpl_rx_frag_t prpl_rx_make_empty(prpl_rx_prog_t *prog) {
    prpl_rx_frag_t f;
    memset(&f, 0, sizeof(f));
    int sp = prpl_rx_emit(prog, RX_SPLIT);
    if (sp >= 0) {
        f.start = sp;
        f.outs[0] = sp; f.out_slot[0] = 0u;
        f.outs[1] = sp; f.out_slot[1] = 1u;
        f.out_len = 2;
    }
    return f;
}

static prpl_rx_frag_t prpl_rx_parse_quant(prpl_rx_parser_t *ps) {
    size_t atom_start = ps->pos;
    prpl_rx_frag_t f = prpl_rx_parse_atom(ps);
    while (ps->pos < ps->len && ps->prog->ok) {
        uint8_t q = ps->pat[ps->pos];
        if (q == '*') {
            ps->pos++;
            if (ps->pos < ps->len && ps->pat[ps->pos] == '?') ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            if (sp < 0) break;
            ps->prog->insts[sp].out1 = f.start;
            prpl_rx_patch(ps->prog, &f, sp);
            memset(&f, 0, sizeof(f));
            f.start = sp; f.outs[0] = sp; f.out_slot[0] = 1u; f.out_len = 1;
        } else if (q == '+') {
            ps->pos++;
            if (ps->pos < ps->len && ps->pat[ps->pos] == '?') ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            if (sp < 0) break;
            ps->prog->insts[sp].out1 = f.start;
            prpl_rx_patch(ps->prog, &f, sp);
            int st = f.start;
            memset(&f, 0, sizeof(f));
            f.start = st; f.outs[0] = sp; f.out_slot[0] = 1u; f.out_len = 1;
        } else if (q == '?') {
            ps->pos++;
            if (ps->pos < ps->len && ps->pat[ps->pos] == '?') ps->pos++;
            int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
            if (sp < 0) break;
            ps->prog->insts[sp].out1 = f.start;
            if (f.out_len < (int)PRPL_RX_MAX_STATES) {
                f.outs[f.out_len] = sp;
                f.out_slot[f.out_len] = 1u;
                f.out_len++;
            } else {
                ps->prog->ok = false;
            }
            f.start = sp;
        } else if (q == '{') {
            int lo = 0, hi = 0;
            bool unb = false;
            if (!prpl_rx_try_parse_brace(ps, &lo, &hi, &unb)) break;
            if (ps->pos < ps->len && ps->pat[ps->pos] == '?') ps->pos++;
            size_t after_pos = ps->pos;
            bool has_acc = false;
            prpl_rx_frag_t acc;
            memset(&acc, 0, sizeof(acc));
            if (lo >= 1) {
                acc = f;
                has_acc = true;
            }
            for (int k = 1; k < lo; ++k) {
                ps->pos = atom_start;
                prpl_rx_frag_t cp = prpl_rx_parse_atom(ps);
                prpl_rx_patch(ps->prog, &acc, cp.start);
                acc.out_len = 0;
                prpl_rx_frag_append(ps->prog, &acc, &cp);
            }
            if (unb) {
                prpl_rx_frag_t rep;
                if (lo == 0) rep = f;
                else { ps->pos = atom_start; rep = prpl_rx_parse_atom(ps); }
                int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
                if (sp >= 0) {
                    ps->prog->insts[sp].out1 = rep.start;
                    prpl_rx_patch(ps->prog, &rep, sp);
                    prpl_rx_frag_t stf;
                    memset(&stf, 0, sizeof(stf));
                    stf.start = sp; stf.outs[0] = sp; stf.out_slot[0] = 1u; stf.out_len = 1;
                    if (!has_acc) { acc = stf; has_acc = true; }
                    else { prpl_rx_patch(ps->prog, &acc, stf.start); acc.out_len = 0; prpl_rx_frag_append(ps->prog, &acc, &stf); }
                }
            } else {
                for (int k = lo; k < hi; ++k) {
                    prpl_rx_frag_t opt;
                    if (k == 0) opt = f;
                    else { ps->pos = atom_start; opt = prpl_rx_parse_atom(ps); }
                    int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
                    if (sp >= 0) {
                        ps->prog->insts[sp].out1 = opt.start;
                        if (opt.out_len < (int)PRPL_RX_MAX_STATES) {
                            opt.outs[opt.out_len] = sp; opt.out_slot[opt.out_len] = 1u; opt.out_len++;
                        } else ps->prog->ok = false;
                        opt.start = sp;
                        if (!has_acc) { acc = opt; has_acc = true; }
                        else { prpl_rx_patch(ps->prog, &acc, opt.start); acc.out_len = 0; prpl_rx_frag_append(ps->prog, &acc, &opt); }
                    }
                }
            }
            ps->pos = after_pos;
            f = has_acc ? acc : prpl_rx_make_empty(ps->prog);
        } else {
            break;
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
        if (b == '|' || b == ')') break;
        prpl_rx_frag_t nxt = prpl_rx_parse_quant(ps);
        if (!has) {
            cur = nxt;
            has = true;
        } else {
            prpl_rx_patch(ps->prog, &cur, nxt.start);
            cur.out_len = 0;
            prpl_rx_frag_append(ps->prog, &cur, &nxt);
        }
    }
    if (!has) return prpl_rx_make_empty(ps->prog);
    return cur;
}

static prpl_rx_frag_t prpl_rx_parse_alt(prpl_rx_parser_t *ps) {
    prpl_rx_frag_t left = prpl_rx_parse_concat(ps);
    while (ps->pos < ps->len && ps->pat[ps->pos] == '|' && ps->prog->ok) {
        ps->pos++;
        prpl_rx_frag_t right = prpl_rx_parse_concat(ps);
        int sp = prpl_rx_emit(ps->prog, RX_SPLIT);
        if (sp < 0) break;
        ps->prog->insts[sp].out1 = left.start;
        ps->prog->insts[sp].out2 = right.start;
        prpl_rx_frag_append(ps->prog, &left, &right);
        left.start = sp;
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
            if (cls_first && c == '^') continue;
            if (!cls_first && c == ']') in_cls = false;
            cls_first = false;
            continue;
        }
        if (c == '[') { in_cls = true; cls_first = true; continue; }
        if (c == '(') { paren++; continue; }
        if (c == ')' && paren > 0) { paren--; continue; }
        if (c == '|' && paren == 0) return;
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
            else if (cls_first && c == '^') {}
            else if (!cls_first && c == ']') in_cls = false;
            else cls_first = false;
            clen = 0u;
            continue;
        }
        if (c == '[') { if (clen > blen) { memcpy(best, cur, clen); blen = clen; } in_cls = true; cls_first = true; clen = 0u; continue; }
        if (c == '(') { if (clen > blen) { memcpy(best, cur, clen); blen = clen; } paren++; clen = 0u; continue; }
        if (c == ')') { if (clen > blen) { memcpy(best, cur, clen); blen = clen; } if (paren > 0) paren--; clen = 0u; continue; }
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
            if (i + 1u >= plen) { if (clen > blen) { memcpy(best, cur, clen); blen = clen; } clen = 0u; break; }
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
        if (clen < sizeof(cur)) cur[clen++] = icase ? prpl_ascii_low(lit_b) : lit_b;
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
    prpl_rx_parser_t ps = { (const uint8_t *)pat, plen, 0u, 0, prog };
    prpl_rx_frag_t f = prpl_rx_parse_alt(&ps);
    if (ps.pos != plen || !prog->ok) {
        prog->ok = false;
        return false;
    }
    int m = prpl_rx_emit(prog, RX_MATCH);
    prpl_rx_patch(prog, &f, m);
    prog->start = f.start;
    if (prog->ok) prpl_rx_extract_prefilter(prog, pat, plen, icase);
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
        } else if (in->op == RX_WORD_BOUND || in->op == RX_NOT_WORD_BOUND) {
            bool wb = prpl_at_word_bound(buf, len, pos);
            if (((in->op == RX_WORD_BOUND) ? wb : !wb) && in->out1 >= 0 && in->out1 < p->count &&
                vm->seen[in->out1] != vm->gen && sp < (int)PRPL_RX_MAX_STATES) {
                vm->seen[in->out1] = vm->gen;
                stack[sp++] = in->out1;
            }
        } else {
            list[(*llen)++] = s;
        }
    }
}

static bool prpl_rx_step_inst(const prpl_rx_prog_t *p, const prpl_rx_inst_t *in, uint8_t b) {
    if (in->op == RX_BYTE) {
        return p->icase ? (prpl_ascii_low(b) == prpl_ascii_low(in->ch)) : (b == in->ch);
    }
    if (in->op == RX_ANY) return p->dotall || (b != '\n');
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

static bool prpl_rx_match_line(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm,
                               const uint8_t *buf, size_t len) {
    if (p->is_pure_lit) {
        if (p->lit_len == 0u) return true;
        if (p->lit_len > len) return false;
        return p->icase ? (prpl_memmem_icase_simd(buf, len, p->lit, p->lit_len) != NULL)
                        : (prpl_memmem_simd(buf, len, p->lit, p->lit_len) != NULL);
    }
    int *cur = vm->list_a;
    int *nxt = vm->list_b;
    int clen = 0;
    vm->gen++;
    if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
    for (size_t pos = 0; pos <= len; ++pos) {
        prpl_rx_add_state(p, vm, cur, &clen, p->start, buf, len, pos);
        for (int i = 0; i < clen; ++i) {
            if (p->insts[cur[i]].op == RX_MATCH) return true;
        }
        if (pos == len) break;
        uint8_t b = buf[pos];
        int nlen = 0;
        vm->gen++;
        if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
        for (int i = 0; i < clen; ++i) {
            const prpl_rx_inst_t *in = &p->insts[cur[i]];
            if (prpl_rx_step_inst(p, in, b) && in->out1 >= 0) {
                prpl_rx_add_state(p, vm, nxt, &nlen, in->out1, buf, len, pos + 1u);
            }
        }
        int *tmp = cur; cur = nxt; nxt = tmp;
        clen = nlen;
    }
    return false;
}

static bool prpl_rx_find_span(const prpl_rx_prog_t *p, prpl_rx_vm_t *vm,
                              const uint8_t *buf, size_t len, size_t from,
                              bool word_re, bool line_re,
                              size_t *out_s, size_t *out_e) {
    if (from > len) return false;
    if (p->is_pure_lit) {
        if (p->lit_len == 0u) {
            if (line_re && len != 0u) return false;
            *out_s = from; *out_e = from;
            return true;
        }
        size_t pos = from;
        while (pos + p->lit_len <= len) {
            const uint8_t *hit = p->icase
                ? prpl_memmem_icase_simd(buf + pos, len - pos, p->lit, p->lit_len)
                : prpl_memmem_simd(buf + pos, len - pos, p->lit, p->lit_len);
            if (!hit) return false;
            size_t ms = (size_t)(hit - buf);
            size_t me = ms + p->lit_len;
            bool ok = true;
            if (line_re && (ms != 0u || me != len)) ok = false;
            if (word_re && ((ms > 0u && prpl_is_word_byte(buf[ms - 1u])) ||
                            (me < len && prpl_is_word_byte(buf[me])))) ok = false;
            if (ok) { *out_s = ms; *out_e = me; return true; }
            pos = ms + 1u;
        }
        return false;
    }
    size_t max_start = line_re ? 0u : len;
    if (line_re && from > 0u) return false;
    for (size_t start = from; start <= max_start; ++start) {
        if (word_re && start > 0u && prpl_is_word_byte(buf[start - 1u])) continue;
        bool found = false;
        size_t best_end = start;
        int *cur = vm->list_a;
        int *nxt = vm->list_b;
        int clen = 0;
        vm->gen++;
        if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
        prpl_rx_add_state(p, vm, cur, &clen, p->start, buf, len, start);
        for (size_t pos = start; pos <= len; ++pos) {
            for (int i = 0; i < clen; ++i) {
                if (p->insts[cur[i]].op == RX_MATCH) {
                    bool ok = true;
                    if (line_re && pos != len) ok = false;
                    if (word_re && pos < len && prpl_is_word_byte(buf[pos])) ok = false;
                    if (ok) { found = true; best_end = pos; }
                }
            }
            if (pos == len || clen == 0) break;
            uint8_t b = buf[pos];
            int nlen = 0;
            vm->gen++;
            if (vm->gen == 0u) { memset(vm->seen, 0, sizeof(vm->seen)); vm->gen = 1u; }
            for (int i = 0; i < clen; ++i) {
                const prpl_rx_inst_t *in = &p->insts[cur[i]];
                if (prpl_rx_step_inst(p, in, b) && in->out1 >= 0) {
                    prpl_rx_add_state(p, vm, nxt, &nlen, in->out1, buf, len, pos + 1u);
                }
            }
            int *tmp = cur; cur = nxt; nxt = tmp;
            clen = nlen;
        }
        if (found) { *out_s = start; *out_e = best_end; return true; }
    }
    return false;
}
"#;
