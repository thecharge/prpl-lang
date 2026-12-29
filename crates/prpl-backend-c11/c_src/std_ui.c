/* Pure C11 W3C DTCG 2025.10 token helper & ANSI terminal styling (std/ui, Task 18.12). */
#if !defined(PRPL_EMBEDDED_NO_STD)

static int prpl_ui_hex_nibble(char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return 10 + (c - 'a');
    }
    if (c >= 'A' && c <= 'F') {
        return 10 + (c - 'A');
    }
    return -1;
}

static bool prpl_parse_hex_rgb(const char *s, int *r, int *g, int *b) {
    if (!s || s[0] != '#' || strlen(s) != 7) {
        return false;
    }
    int d[6];
    for (int i = 0; i < 6; i++) {
        d[i] = prpl_ui_hex_nibble(s[i + 1]);
        if (d[i] < 0) {
            return false;
        }
    }
    *r = (d[0] << 4) | d[1];
    *g = (d[2] << 4) | d[3];
    *b = (d[4] << 4) | d[5];
    return true;
}

static bool prpl_style_token_code(const char *tok, char *buf, size_t cap) {
    int r = 0, g = 0, b = 0;
    if (strncmp(tok, "bg:#", 4) == 0 && prpl_parse_hex_rgb(tok + 3, &r, &g, &b)) {
        snprintf(buf, cap, "48;2;%d;%d;%d", r, g, b);
        return true;
    }
    if (tok[0] == '#' && prpl_parse_hex_rgb(tok, &r, &g, &b)) {
        snprintf(buf, cap, "38;2;%d;%d;%d", r, g, b);
        return true;
    }
    static const struct {
        const char *name;
        const char *code;
    } tbl[] = {
        {"bold", "1"},           {"dim", "2"},           {"italic", "3"},
        {"underline", "4"},      {"blink", "5"},         {"reverse", "7"},
        {"strikethrough", "9"},  {"black", "30"},        {"red", "31"},
        {"green", "32"},         {"yellow", "33"},       {"blue", "34"},
        {"magenta", "35"},       {"cyan", "36"},         {"white", "37"},
        {"bright_black", "90"},  {"bright_red", "91"},   {"bright_green", "92"},
        {"bright_yellow", "93"}, {"bright_blue", "94"},  {"bright_magenta", "95"},
        {"bright_cyan", "96"},   {"bright_white", "97"}, {"bg_black", "40"},
        {"bg_red", "41"},        {"bg_green", "42"},     {"bg_yellow", "43"},
        {"bg_blue", "44"},       {"bg_magenta", "45"},   {"bg_cyan", "46"},
        {"bg_white", "47"},
    };
    for (size_t i = 0; i < sizeof(tbl) / sizeof(tbl[0]); i++) {
        if (strcmp(tok, tbl[i].name) == 0) {
            snprintf(buf, cap, "%s", tbl[i].code);
            return true;
        }
    }
    return false;
}

static size_t prpl_collect_style_codes(const char *style, char *codes, size_t cap) {
    size_t codes_len = 0;
    const char *p = style ? style : "";
    while (*p) {
        while (*p == ',' || isspace((unsigned char)*p)) {
            p++;
        }
        if (!*p) {
            break;
        }
        char tok[48];
        size_t ti = 0;
        while (*p && *p != ',' && !isspace((unsigned char)*p)) {
            if (ti + 1 < sizeof(tok)) {
                tok[ti++] = (char)tolower((unsigned char)*p);
            }
            p++;
        }
        tok[ti] = '\0';
        char code[32];
        if (prpl_style_token_code(tok, code, sizeof(code))) {
            int n =
                snprintf(codes + codes_len, cap - codes_len, "%s%s", codes_len ? ";" : "", code);
            if (n > 0 && codes_len + (size_t)n < cap) {
                codes_len += (size_t)n;
            }
        }
    }
    return codes_len;
}

/* Wrap `text` in ANSI SGR codes matching comma/whitespace-separated `style`. Caller frees result.
 */
static char *prpl_ui_ansi_style(const char *text, const char *style) {
    if (!text) {
        return NULL;
    }
    char codes[256] = {0};
    size_t codes_len = prpl_collect_style_codes(style, codes, sizeof(codes));
    size_t tlen = strlen(text);
    if (codes_len == 0) {
        char *dup = (char *)malloc(tlen + 1);
        if (dup) {
            memcpy(dup, text, tlen + 1);
        }
        return dup;
    }
    size_t total = 2 + codes_len + 1 + tlen + 4 + 1;
    char *out = (char *)malloc(total);
    if (out) {
        snprintf(out, total, "\x1b[%sm%s\x1b[0m", codes, text);
    }
    return out;
}

static size_t prpl_skip_ansi_seq(const char *text, size_t len, size_t i) {
    if (text[i + 1] == '[') {
        i += 2;
        while (i < len && ((unsigned char)text[i] < 0x40 || (unsigned char)text[i] > 0x7e)) {
            i++;
        }
        return i < len ? i + 1 : i;
    }
    if (text[i + 1] == ']') {
        i += 2;
        while (i < len) {
            if (text[i] == 0x07) {
                return i + 1;
            }
            if ((unsigned char)text[i] == 0x1b && i + 1 < len && text[i + 1] == '\\') {
                return i + 2;
            }
            i++;
        }
        return i;
    }
    return i;
}

/* Strip ANSI CSI and OSC escape sequences from `text`. Caller frees result. */
static char *prpl_ui_strip_ansi(const char *text) {
    if (!text) {
        return NULL;
    }
    size_t len = strlen(text);
    char *out = (char *)malloc(len + 1);
    if (!out) {
        return NULL;
    }
    size_t oi = 0;
    for (size_t i = 0; i < len;) {
        if ((unsigned char)text[i] == 0x1b && i + 1 < len) {
            size_t next = prpl_skip_ansi_seq(text, len, i);
            if (next != i) {
                i = next;
                continue;
            }
        }
        out[oi++] = text[i++];
    }
    out[oi] = '\0';
    return out;
}

/* Resolve a simple W3C DTCG flat or nested `$value` string token by dotted path. */
typedef struct {
    char key[128];
    char value[256];
} prpl_dtcg_entry;

static const char *prpl_dtcg_lookup_raw(const prpl_dtcg_entry *entries, size_t n, const char *key) {
    for (size_t i = 0; i < n; i++) {
        if (strcmp(entries[i].key, key) == 0) {
            return entries[i].value;
        }
    }
    return NULL;
}

/* Resolve `{alias.path}` up to 16 hops with cycle protection. */
static const char *prpl_dtcg_resolve_alias(const prpl_dtcg_entry *entries, size_t n,
                                           const char *key) {
    const char *cur = prpl_dtcg_lookup_raw(entries, n, key);
    for (int depth = 0; cur && depth < 16; depth++) {
        size_t len = strlen(cur);
        if (len >= 3 && cur[0] == '{' && cur[len - 1] == '}') {
            char ref[128];
            size_t rlen = len - 2;
            if (rlen >= sizeof(ref)) {
                return NULL;
            }
            memcpy(ref, cur + 1, rlen);
            ref[rlen] = '\0';
            cur = prpl_dtcg_lookup_raw(entries, n, ref);
        } else {
            return cur;
        }
    }
    return NULL;
}

static void pv_ui_collect_tokens(const prpl_vrec_t *obj, const char *prefix, prpl_vrec_t *flat) {
    if (!obj) {
        return;
    }
    int64_t val_idx = pv_rec_position(obj, "$value");
    if (val_idx >= 0) {
        if (prefix[0] != '\0') {
            pv_rec_set_mut(flat, prpl_rt_strdup(prefix), obj->entries[val_idx].val);
        }
        return;
    }
    for (int64_t i = 0; i < obj->len; i++) {
        const char *k = obj->entries[i].key;
        if (!k || k[0] == '$') {
            continue;
        }
        if (obj->entries[i].val.tag == PV_REC) {
            prpl_sbuf_t child = {0};
            if (prefix[0] != '\0') {
                sb_append(&child, prefix);
                sb_append(&child, ".");
            }
            sb_append(&child, k);
            pv_ui_collect_tokens(obj->entries[i].val.as.rec, child.data ? child.data : "", flat);
        }
    }
}

static prpl_val_t pv_ui_resolve_val(prpl_val_t val, const prpl_vrec_t *flat, int depth) {
    if (depth > 16 || val.tag != PV_TEXT || !val.as.s) {
        return val;
    }
    size_t len = strlen(val.as.s);
    if (len < 3u || val.as.s[0] != '{' || val.as.s[len - 1u] != '}') {
        return val;
    }
    char *ref = (char *)prpl_rt_alloc(len - 1u);
    memcpy(ref, val.as.s + 1u, len - 2u);
    ref[len - 2u] = '\0';
    int64_t idx = pv_rec_position(flat, ref);
    if (idx < 0) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_DOCUMENT);
    }
    return pv_ui_resolve_val(flat->entries[idx].val, flat, depth + 1);
}

static prpl_val_t pv_ui_tokens_load(prpl_val_t raw_arg) {
    prpl_val_t doc = pv_std_json("decode", 1, &raw_arg);
    if (doc.tag != PV_REC) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_DOCUMENT);
    }
    prpl_val_t flat = pv_rec_new();
    pv_ui_collect_tokens(doc.as.rec, "", flat.as.rec);
    prpl_val_t out = pv_rec_new();
    for (int64_t i = 0; i < flat.as.rec->len; i++) {
        prpl_val_t resolved = pv_ui_resolve_val(flat.as.rec->entries[i].val, flat.as.rec, 0);
        if (resolved.tag == PV_ERR) {
            return resolved;
        }
        pv_rec_set_mut(out.as.rec, flat.as.rec->entries[i].key, resolved);
    }
    return out;
}

static int pv_ui_cmp_str_ptr(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static prpl_val_t pv_ui_tokens_css_vars(const prpl_vrec_t *rec) {
    prpl_sbuf_t sb = {0};
    sb_append(&sb, ":root {\n");
    if (rec && rec->len > 0) {
        size_t n = (size_t)rec->len;
        const char **keys = (const char **)malloc(n * sizeof(char *));
        if (keys) {
            for (size_t i = 0; i < n; i++) {
                keys[i] = rec->entries[i].key;
            }
            qsort(keys, n, sizeof(char *), pv_ui_cmp_str_ptr);
            for (size_t i = 0; i < n; i++) {
                int64_t idx = pv_rec_position(rec, keys[i]);
                if (idx < 0) {
                    continue;
                }
                sb_append(&sb, "  --");
                for (const char *p = keys[i]; *p; p++) {
                    char ch = (*p == '.') ? '-' : *p;
                    sb_append_n(&sb, &ch, 1u);
                }
                sb_append(&sb, ": ");
                sb_append(&sb, pv_to_str(rec->entries[idx].val));
                sb_append(&sb, ";\n");
            }
            free(keys);
        }
    }
    sb_append(&sb, "}\n");
    return pv_text(sb.data ? sb.data : ":root {\n}\n");
}

static prpl_val_t pv_ui_ansi_call(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    char *s =
        (strcmp(method, "ansi_style") == 0) ? prpl_ui_ansi_style(a0, a1) : prpl_ui_strip_ansi(a0);
    prpl_val_t res = pv_text(s ? prpl_rt_strdup(s) : "");
    free(s);
    return res;
}

#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/ioctl.h>
#endif

static int64_t pv_ui_term_dim(bool width) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    struct winsize ws;
    if (ioctl(STDOUT_FILENO, TIOCGWINSZ, &ws) == 0) {
        int v = width ? (int)ws.ws_col : (int)ws.ws_row;
        if (v > 0)
            return (int64_t)v;
    }
    const char *env = getenv(width ? "COLUMNS" : "LINES");
    if (env && *env) {
        long v = strtol(env, NULL, 10);
        if (v > 0)
            return (int64_t)v;
    }
#endif
    return width ? 80 : 24;
}

static size_t pv_ui_visible_len(const char *s) {
    char *plain = prpl_ui_strip_ansi(s ? s : "");
    size_t n = 0u;
    if (plain) {
        for (const unsigned char *p = (const unsigned char *)plain; *p; p++) {
            if ((*p & 0xc0u) != 0x80u)
                n++;
        }
        free(plain);
    }
    return n;
}

static char *pv_ui_strdup(const char *s) {
    const char *src = s ? s : "";
    size_t n = strlen(src);
    char *copy = (char *)malloc(n + 1u);
    if (copy)
        memcpy(copy, src, n + 1u);
    return copy;
}

static char *pv_ui_render_str(prpl_val_t node);

static size_t pv_ui_line_vis(const char *p, size_t ll) {
    char *tmp = (char *)malloc(ll + 1u);
    if (!tmp)
        return 0u;
    memcpy(tmp, p, ll);
    tmp[ll] = '\0';
    size_t vis = pv_ui_visible_len(tmp);
    free(tmp);
    return vis;
}

static size_t pv_ui_box_measure(const char *title, const char *bstr) {
    size_t width = pv_ui_visible_len(title);
    for (const char *p = bstr; *p;) {
        const char *nl = strchr(p, '\n');
        size_t ll = nl ? (size_t)(nl - p) : strlen(p);
        size_t vis = pv_ui_line_vis(p, ll);
        if (vis > width)
            width = vis;
        p = nl ? nl + 1 : p + ll;
    }
    return width;
}

static void pv_ui_box_emit_frame(prpl_sbuf_t *out, const char *title, const char *bstr,
                                 size_t width) {
    sb_append(out, "+");
    if (*title) {
        sb_append(out, "-");
        sb_append(out, title);
        for (size_t i = pv_ui_visible_len(title); i < width; i++)
            sb_append_n(out, "-", 1u);
        sb_append(out, "-+\n");
    } else {
        for (size_t i = 0; i < width + 2u; i++)
            sb_append_n(out, "-", 1u);
        sb_append(out, "+\n");
    }
    for (const char *p = bstr; *p;) {
        const char *nl = strchr(p, '\n');
        size_t ll = nl ? (size_t)(nl - p) : strlen(p);
        size_t vis = pv_ui_line_vis(p, ll);
        sb_append(out, "| ");
        sb_append_n(out, p, ll);
        for (size_t i = vis; i < width; i++)
            sb_append_n(out, " ", 1u);
        sb_append(out, " |\n");
        p = nl ? nl + 1 : p + ll;
    }
    sb_append(out, "+");
    for (size_t i = 0; i < width + 2u; i++)
        sb_append_n(out, "-", 1u);
    sb_append(out, "+");
}

static char *pv_ui_render_box(const prpl_vrec_t *rec) {
    prpl_val_t box = {.tag = PV_REC, .as.rec = (prpl_vrec_t *)rec};
    prpl_val_t tv = pv_rec_get_field(box, "title");
    prpl_val_t bv = pv_rec_get_field(box, "border");
    prpl_val_t cv = pv_rec_get_field(box, "children");
    const char *title = tv.tag == PV_TEXT && tv.as.s ? tv.as.s : "";
    bool border = !(bv.tag == PV_BOOL && !bv.as.b);
    prpl_sbuf_t body = {0};
    if (cv.tag == PV_LIST && cv.as.list) {
        for (int64_t i = 0; i < cv.as.list->len; i++) {
            if (i > 0)
                sb_append_n(&body, "\n", 1u);
            char *part = pv_ui_render_str(pv_at(cv.as.list, i));
            sb_append(&body, part ? part : "");
            free(part);
        }
    }
    const char *bstr = body.data ? body.data : "";
    prpl_sbuf_t out = {0};
    if (!border) {
        if (*title) {
            sb_append(&out, title);
            sb_append_n(&out, "\n", 1u);
        }
        sb_append(&out, bstr);
        return pv_ui_strdup(out.data);
    }
    pv_ui_box_emit_frame(&out, title, bstr, pv_ui_box_measure(title, bstr));
    return pv_ui_strdup(out.data);
}

static char *pv_ui_render_flex(prpl_val_t node, bool is_row) {
    prpl_val_t gv = pv_rec_get_field(node, "gap");
    int64_t gap = (gv.tag == PV_INT && gv.as.i > 0) ? (gv.as.i > 64 ? 64 : gv.as.i) : 0;
    prpl_val_t cv = pv_rec_get_field(node, "children");
    prpl_sbuf_t out = {0};
    if (cv.tag == PV_LIST && cv.as.list) {
        const char *sep = is_row ? " " : "\n";
        int64_t count = is_row ? gap : gap + 1;
        for (int64_t i = 0; i < cv.as.list->len; i++) {
            for (int64_t g = 0; i > 0 && g < count; g++)
                sb_append_n(&out, sep, 1u);
            char *part = pv_ui_render_str(pv_at(cv.as.list, i));
            sb_append(&out, part ? part : "");
            free(part);
        }
    }
    return pv_ui_strdup(out.data);
}

static char *pv_ui_render_str(prpl_val_t node) {
    if (node.tag != PV_REC || !node.as.rec)
        return pv_ui_strdup(pv_to_str(node));
    prpl_val_t kv = pv_rec_get_field(node, "kind");
    const char *kind = kv.tag == PV_TEXT && kv.as.s ? kv.as.s : "";
    if (strcmp(kind, "text") == 0) {
        prpl_val_t cv = pv_rec_get_field(node, "content");
        prpl_val_t sv = pv_rec_get_field(node, "style");
        const char *c = cv.tag == PV_TEXT && cv.as.s ? cv.as.s : "";
        const char *st = sv.tag == PV_TEXT && sv.as.s ? sv.as.s : "";
        return *st ? prpl_ui_ansi_style(c, st) : pv_ui_strdup(c);
    }
    if (strcmp(kind, "row") == 0 || strcmp(kind, "col") == 0)
        return pv_ui_render_flex(node, strcmp(kind, "row") == 0);
    if (strcmp(kind, "box") == 0)
        return pv_ui_render_box(node.as.rec);
    return pv_ui_strdup(pv_to_str(node));
}

static prpl_val_t pv_ui_make_box_node(int argc, const prpl_val_t *argv) {
    prpl_val_t r = pv_rec_new();
    pv_rec_set_mut(r.as.rec, "kind", pv_text("box"));
    pv_rec_set_mut(r.as.rec, "title", pv_text(argc > 0 ? prpl_rt_strdup(pv_to_str(argv[0])) : ""));
    pv_rec_set_mut(r.as.rec, "children",
                   (argc > 1 && argv[1].tag == PV_LIST) ? argv[1] : pv_list_new());
    bool border = !(argc > 2 && argv[2].tag == PV_BOOL && !argv[2].as.b);
    pv_rec_set_mut(r.as.rec, "border", pv_bool(border));
    return r;
}

static prpl_val_t pv_ui_make_flex_node(const char *kind, int argc, const prpl_val_t *argv) {
    prpl_val_t r = pv_rec_new();
    pv_rec_set_mut(r.as.rec, "kind", pv_text(kind));
    pv_rec_set_mut(r.as.rec, "children",
                   (argc > 0 && argv[0].tag == PV_LIST) ? argv[0] : pv_list_new());
    int64_t gap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 0;
    gap = gap < 0 ? 0 : (gap > 64 ? 64 : gap);
    pv_rec_set_mut(r.as.rec, "gap", pv_int(gap));
    return r;
}

static prpl_val_t pv_ui_node_call(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "text_node") == 0) {
        prpl_val_t r = pv_rec_new();
        pv_rec_set_mut(r.as.rec, "kind", pv_text("text"));
        pv_rec_set_mut(r.as.rec, "content",
                       pv_text(argc > 0 ? prpl_rt_strdup(pv_to_str(argv[0])) : ""));
        pv_rec_set_mut(r.as.rec, "style",
                       pv_text(argc > 1 ? prpl_rt_strdup(pv_to_str(argv[1])) : ""));
        return r;
    }
    if (strcmp(method, "box_node") == 0)
        return pv_ui_make_box_node(argc, argv);
    if (strcmp(method, "row_node") == 0 || strcmp(method, "col_node") == 0)
        return pv_ui_make_flex_node(strcmp(method, "row_node") == 0 ? "row" : "col", argc, argv);
    if (strcmp(method, "render") == 0) {
        char *s = argc > 0 ? pv_ui_render_str(argv[0]) : pv_ui_strdup("");
        prpl_val_t res = pv_text(s ? prpl_rt_strdup(s) : "");
        free(s);
        return res;
    }
    return pv_null();
}

static prpl_val_t pv_std_ui(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "tokens_load") == 0) {
        return pv_ui_tokens_load(argc > 0 ? argv[0] : pv_text(""));
    }
    const prpl_vrec_t *rec = (argc > 0 && argv[0].tag == PV_REC) ? argv[0].as.rec : NULL;
    if (strcmp(method, "tokens_resolve") == 0) {
        int64_t idx = rec ? pv_rec_position(rec, argc > 1 ? pv_to_str(argv[1]) : "") : -1;
        return idx >= 0 ? rec->entries[idx].val : pv_null();
    }
    if (strcmp(method, "tokens_css_vars") == 0) {
        return pv_ui_tokens_css_vars(rec);
    }
    if (strcmp(method, "ansi_style") == 0 || strcmp(method, "strip_ansi") == 0) {
        return pv_ui_ansi_call(method, argc, argv);
    }
    if (strcmp(method, "term_width") == 0)
        return pv_int(pv_ui_term_dim(true));
    if (strcmp(method, "term_height") == 0)
        return pv_int(pv_ui_term_dim(false));
    return pv_ui_node_call(method, argc, argv);
}
#endif
