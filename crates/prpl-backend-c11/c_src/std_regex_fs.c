/* ===== std/fs & std/regex Core (Part 4C) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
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
    while (*p == '*')
        p++;
    return *p == '\0';
}

static bool prpl_type_matches_name(const char *tname, const char *fname) {
    static const struct {
        const char *t;
        const char *ext;
    } tbl[] = {
        {"rust", "*.rs"},     {"prpl", "*.prpl"}, {"c", "*.c"},         {"c", "*.h"},
        {"cpp", "*.cpp"},     {"cpp", "*.cc"},    {"cpp", "*.cxx"},     {"cpp", "*.hpp"},
        {"cpp", "*.hh"},      {"cpp", "*.h"},     {"py", "*.py"},       {"py", "*.pyi"},
        {"js", "*.js"},       {"js", "*.mjs"},    {"js", "*.cjs"},      {"js", "*.jsx"},
        {"ts", "*.ts"},       {"ts", "*.mts"},    {"ts", "*.tsx"},      {"md", "*.md"},
        {"md", "*.markdown"}, {"json", "*.json"}, {"json", "*.jsonl"},  {"json", "*.ndjson"},
        {"toml", "*.toml"},   {"sh", "*.sh"},     {"sh", "*.bash"},     {"sh", "*.zsh"},
        {"go", "*.go"},       {"html", "*.html"}, {"html", "*.htm"},    {"css", "*.css"},
        {"yaml", "*.yaml"},   {"yaml", "*.yml"},  {"xml", "*.xml"},     {"sql", "*.sql"},
        {"txt", "*.txt"},     {"java", "*.java"}, {"make", "Makefile"}, {"make", "*.mk"},
    };
    size_t n = sizeof(tbl) / sizeof(tbl[0]);
    for (size_t i = 0; i < n; ++i) {
        if (strcmp(tbl[i].t, tname) == 0 && prpl_glob_match(tbl[i].ext, fname)) {
            return true;
        }
    }
    return false;
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
typedef struct {
    char **items;
    size_t len;
    size_t cap;
} prpl_strvec_t;

static void prpl_strvec_push(prpl_strvec_t *v, const char *s) {
    if (v->len == v->cap) {
        size_t ncap = v->cap ? v->cap * 2u : 32u;
        char **ni = (char **)realloc(v->items, ncap * sizeof(char *));
        if (!ni)
            return;
        v->items = ni;
        v->cap = ncap;
    }
    size_t sl = strlen(s);
    char *cp = (char *)malloc(sl + 1u);
    if (!cp)
        return;
    memcpy(cp, s, sl + 1u);
    v->items[v->len++] = cp;
}

static void prpl_strvec_free(prpl_strvec_t *v) {
    for (size_t i = 0; i < v->len; ++i)
        free(v->items[i]);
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
    if (!fp)
        return false;
    uint8_t buf[8192];
    size_t n = fread(buf, 1u, sizeof(buf), fp);
    fclose(fp);
    return prpl_memchr_simd(buf, n, 0u) != NULL;
}

static void prpl_load_ignore_file(const char *path, prpl_strvec_t *ig) {
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return;
    char line[512];
    while (fgets(line, sizeof(line), fp)) {
        size_t len = strlen(line);
        while (len > 0 &&
               (line[len - 1] == '\n' || line[len - 1] == '\r' || line[len - 1] == ' ')) {
            line[--len] = '\0';
        }
        char *p = line;
        while (*p == ' ' || *p == '\t')
            p++;
        if (!*p || *p == '#')
            continue;
        size_t pl = strlen(p);
        while (pl > 0 && p[pl - 1] == '/')
            p[--pl] = '\0';
        if (pl > 0)
            prpl_strvec_push(ig, p);
    }
    fclose(fp);
}

static void prpl_load_dir_ignores(const char *dir, prpl_strvec_t *ig) {
    static const char *names[3] = {".gitignore", ".ignore", ".rgignore"};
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
        if (!pat[0])
            continue;
        bool hit = prpl_glob_match(pat, name) || prpl_glob_match(pat, rel);
        if (hit)
            ignored = !neg;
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

static bool prpl_walk_has_type(const prpl_strvec_t *types, const char *name) {
    for (size_t i = 0; i < types->len; ++i)
        if (prpl_type_matches_name(types->items[i], name))
            return true;
    return false;
}

static bool prpl_walk_matches_filters(const prpl_walk_cfg_t *cfg, const char *name,
                                      const char *rel) {
    if (cfg->globs.len > 0u) {
        bool has_pos = false;
        bool pos_hit = false;
        for (size_t i = 0; i < cfg->globs.len; ++i) {
            const char *g = cfg->globs.items[i];
            if (g[0] == '!') {
                const char *ng = g + 1;
                if (prpl_glob_match(ng, name) || prpl_glob_match(ng, rel))
                    return false;
            } else {
                has_pos = true;
                if (prpl_glob_match(g, name) || prpl_glob_match(g, rel))
                    pos_hit = true;
            }
        }
        if (has_pos && !pos_hit)
            return false;
    }
    return (!cfg->types.len || prpl_walk_has_type(&cfg->types, name)) &&
           !prpl_walk_has_type(&cfg->types_not, name);
}

static bool prpl_anc_contains(const prpl_walk_cfg_t *cfg, dev_t d, ino_t ino) {
    for (int i = 0; i < cfg->anc_len; ++i) {
        if (cfg->anc_dev[i] == d && cfg->anc_ino[i] == ino)
            return true;
    }
    return false;
}

static char *prpl_walk_child_path(const char *cur, const char *name) {
    if (!strcmp(cur, "."))
        cur = "";
    size_t len = strlen(cur);
    const char *separator = len && cur[len - 1] != '/' ? "/" : "";
    size_t capacity = len + strlen(name) + 2;
    char *result = malloc(capacity);
    if (result)
        snprintf(result, capacity, "%s%s%s", cur, separator, name);
    return result;
}

static void prpl_walk_dir_rec(const char *cur, int depth, prpl_walk_cfg_t *cfg, prpl_strvec_t *ig,
                              prpl_strvec_t *out);

static void prpl_walk_child(const char *name, const char *path, int depth, prpl_walk_cfg_t *cfg,
                            prpl_strvec_t *ig, prpl_strvec_t *out) {
    if (!cfg->no_ignore && prpl_is_ignored(ig, name, path))
        return;
    struct stat st;
    if ((cfg->follow ? stat(path, &st) : lstat(path, &st)) != 0)
        return;
    if (S_ISDIR(st.st_mode)) {
        if ((cfg->max_depth && depth >= cfg->max_depth) || cfg->anc_len >= 128 ||
            prpl_anc_contains(cfg, st.st_dev, st.st_ino))
            return;
        cfg->anc_dev[cfg->anc_len] = st.st_dev;
        cfg->anc_ino[cfg->anc_len++] = st.st_ino;
        prpl_walk_dir_rec(path, depth + 1, cfg, ig, out);
        --cfg->anc_len;
    } else if (S_ISREG(st.st_mode) && prpl_walk_matches_filters(cfg, name, path) &&
               (cfg->text_binary || !prpl_fs_is_binary(path))) {
        prpl_strvec_push(out, path);
    }
}

static void prpl_walk_dir_rec(const char *cur, int depth, prpl_walk_cfg_t *cfg, prpl_strvec_t *ig,
                              prpl_strvec_t *out) {
    if (cfg->max_depth > 0 && depth > cfg->max_depth)
        return;
    DIR *d = opendir(cur);
    if (!d)
        return;
    size_t ig_mark = ig->len;
    if (!cfg->no_ignore)
        prpl_load_dir_ignores(cur, ig);
    struct dirent *entry;
    while ((entry = readdir(d)) != NULL) {
        const char *name = entry->d_name;
        if (name[0] == '.' &&
            (!cfg->hidden || !strcmp(name, ".") || !strcmp(name, "..") || !strcmp(name, ".git")))
            continue;
        char *child = prpl_walk_child_path(cur, name);
        if (!child)
            continue;
        prpl_walk_child(name, child, depth, cfg, ig, out);
        free(child);
    }
    closedir(d);
    prpl_strvec_pop_to(ig, ig_mark);
}

static void prpl_copy_vlist_to_strvec(prpl_val_t v, prpl_strvec_t *dst) {
    if (v.tag == PV_LIST && v.as.list) {
        for (int64_t i = 0; i < v.as.list->len; ++i) {
            const char *s = pv_to_str(pv_at(v.as.list, i));
            if (s && s[0])
                prpl_strvec_push(dst, s);
        }
    } else if (v.tag == PV_TEXT && v.as.s && v.as.s[0]) {
        prpl_strvec_push(dst, v.as.s);
    }
}
static void prpl_walk_options(prpl_walk_cfg_t *cfg, const char *method, int argc,
                              const prpl_val_t *argv) {
    if (strcmp(method, "walk_opts") == 0 && argc >= 2) {
        prpl_val_t o = argv[1];
        prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "globs"), &cfg->globs);
        prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "types"), &cfg->types);
        prpl_copy_vlist_to_strvec(pv_rec_get_field(o, "types_not"), &cfg->types_not);
        cfg->hidden = pv_truthy(pv_rec_get_field(o, "hidden"));
        cfg->no_ignore = pv_truthy(pv_rec_get_field(o, "no_ignore"));
        cfg->follow = pv_truthy(pv_rec_get_field(o, "follow"));
        cfg->text_binary = pv_truthy(pv_rec_get_field(o, "text_binary"));
        prpl_val_t md = pv_rec_get_field(o, "max_depth");
        cfg->max_depth = (md.tag == PV_INT && md.as.i > 0) ? (int)md.as.i : 0;
    } else {
        const char *glob = (argc >= 2) ? pv_to_str(argv[1]) : "";
        if (glob && glob[0])
            prpl_strvec_push(&cfg->globs, glob);
        cfg->hidden = (argc >= 3) && pv_truthy(argv[2]);
        cfg->no_ignore = (argc >= 4) && pv_truthy(argv[3]);
    }
}

static prpl_val_t prpl_walk_path(const char *path, const char *method, int argc,
                                 const prpl_val_t *argv) {
    prpl_walk_cfg_t cfg;
    memset(&cfg, 0, sizeof(cfg));
    prpl_walk_options(&cfg, method, argc, argv);
    struct stat st;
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
static prpl_val_t pv_fs_stat(const char *path, const char *method) {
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
    if (strcmp(method, "modified_seconds") == 0) {
        if (lstat(path, &st) == 0 && S_ISREG(st.st_mode) && st.st_mtime >= 0)
            return pv_int((int64_t)st.st_mtime);
        return pv_int(-1);
    }
    if (strcmp(method, "file_size") == 0) {
        if (stat(path, &st) == 0)
            return pv_int((int64_t)st.st_size);
        return pv_int(-1);
    }
    return pv_null();
}
#endif

static void pv_path_separator(prpl_sbuf_t *path) {
    if (path->len && path->data[path->len - 1] != '/')
        sb_append(path, "/");
}

// This checks lexical components. The caller owns the directory and its symlink policy.
static prpl_val_t pv_safe_path(int argc, const prpl_val_t *argv) {
    if (argc != 2 || argv[0].tag != PV_TEXT || argv[1].tag != PV_TEXT || argv[1].as.s[0] == '/')
        return pv_err("IoError", PRPL_MSG_UNSAFE_RELATIVE_PATH);
    prpl_sbuf_t path = {0};
    sb_append(&path, argv[0].as.s);
    pv_path_separator(&path);
    const char *part = argv[1].as.s;
    while (*part) {
        const char *end = part;
        while (*end && *end != '/')
            ++end;
        size_t n = (size_t)(end - part);
        if (n == 2 && !memcmp(part, "..", 2))
            return pv_err("IoError", PRPL_MSG_UNSAFE_RELATIVE_PATH);
        if (n && !(n == 1 && *part == '.')) {
            pv_path_separator(&path);
            sb_append_n(&path, part, n);
        }
        part = *end ? end + 1 : end;
    }
    return pv_text(path.data);
}

// One lock per program. The descriptor outlives requests and closes on exit, including SIGKILL.
#if (defined(__linux__) || defined(__APPLE__)) && !defined(__wasm__) &&                            \
    !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/file.h>
static _Atomic int prpl_directory_fd = -1;

static void prpl_directory_close(void) {
    int fd = atomic_exchange(&prpl_directory_fd, -1);
    if (fd >= 0)
        close(fd);
}

static bool prpl_lock_directory(const char *path) {
    int fd = open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0)
        return false;
    int empty = -1;
    if (flock(fd, LOCK_EX | LOCK_NB) ||
        !atomic_compare_exchange_strong(&prpl_directory_fd, &empty, fd)) {
        close(fd);
        return false;
    }
    if (atexit(prpl_directory_close)) {
        prpl_directory_close();
        return false;
    }
    return true;
}
#else
static bool prpl_lock_directory(const char *path) {
    (void)path;
    return false;
}
#endif

static prpl_val_t pv_directory_lock(int argc, const prpl_val_t *argv) {
    return pv_bool(argc == 1 && argv[0].tag == PV_TEXT && prpl_lock_directory(argv[0].as.s));
}

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
PRPL_STD_INLINE static prpl_val_t pv_std_fs_hosted(const char *method, int argc,
                                                   const prpl_val_t *argv) {
    if (strcmp(method, "is_stdin_pipe") == 0)
        return pv_bool(isatty(STDIN_FILENO) == 0);
    if (strcmp(method, "is_stdout_tty") == 0)
        return pv_bool(isatty(STDOUT_FILENO) != 0);
    const char *path = (argc >= 1) ? pv_to_str(argv[0]) : "";
    bool follow = (argc >= 2 && argv[1].tag == PV_BOOL && argv[1].as.b);
    if (strcmp(method, "list_entries") == 0)
        return pv_fs_list_entries(path, follow);
    if (strcmp(method, "stat_entry") == 0)
        return pv_fs_stat_entry(path, follow);
    if (strcmp(method, "walk") == 0 || strcmp(method, "walk_opts") == 0)
        return prpl_walk_path(path, method, argc, argv);
    if (!strcmp(method, "sha256"))
        return pv_file_digest(path);
    bool handled = false;
    prpl_val_t mres = pv_std_fs_ops_mut(method, path, argc, argv, &handled);
    if (handled)
        return mres;
    prpl_val_t eres = pv_std_fs_ops_ext(method, path, argc, argv, &handled);
    if (handled)
        return eres;
    return pv_fs_stat(path, method);
}
#elif defined(_WIN32) && !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) &&                        \
    !defined(PRPL_EMBEDDED_NO_STD)
static void pv_fs_win32_walk_rec(const char *dir, prpl_vlist_t *out) {
    size_t dlen = strlen(dir);
    char *pattern = (char *)malloc(dlen + 3u);
    if (!pattern)
        return;
    snprintf(pattern, dlen + 3u, "%s\\*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    free(pattern);
    if (h == INVALID_HANDLE_VALUE)
        return;
    do {
        const char *nm = fd.cFileName;
        if (nm[0] == '.' && (!nm[1] || (nm[1] == '.' && !nm[2])))
            continue;
        size_t need = dlen + strlen(nm) + 2u;
        char *child = (char *)malloc(need);
        if (!child)
            break;
        snprintf(child, need, "%s/%s", dir, nm);
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            if (!(fd.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
                pv_fs_win32_walk_rec(child, out);
        } else {
            pv_list_push_mut(out, pv_text(prpl_rt_strdup(child)));
        }
        free(child);
    } while (FindNextFileA(h, &fd));
    FindClose(h);
}

static prpl_val_t pv_fs_win32_walk(const char *path) {
    prpl_val_t out = pv_list_new();
    DWORD attrs = GetFileAttributesA(path);
    if (attrs == INVALID_FILE_ATTRIBUTES)
        return out;
    if (!(attrs & FILE_ATTRIBUTE_DIRECTORY)) {
        pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(path)));
        return out;
    }
    pv_fs_win32_walk_rec(path, out.as.list);
    return out;
}

static prpl_val_t pv_fs_win32_stat(const char *path, const char *method) {
    DWORD attrs = GetFileAttributesA(path);
    if (strcmp(method, "exists") == 0)
        return pv_bool(attrs != INVALID_FILE_ATTRIBUTES);
    if (strcmp(method, "is_dir") == 0)
        return pv_bool(attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0);
    if (strcmp(method, "is_file") == 0)
        return pv_bool(attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0);
    struct __stat64 st;
    if (strcmp(method, "modified_seconds") == 0)
        return pv_int((_stat64(path, &st) == 0 && st.st_mtime >= 0) ? (int64_t)st.st_mtime : -1);
    if (strcmp(method, "file_size") == 0)
        return pv_int(_stat64(path, &st) == 0 ? (int64_t)st.st_size : -1);
    return pv_null();
}

static prpl_val_t pv_fs_win32_stdio(const char *method, bool *handled) {
    *handled = true;
    if (strcmp(method, "is_stdin_pipe") == 0) {
        HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
        DWORD ft = (h && h != INVALID_HANDLE_VALUE) ? GetFileType(h) : FILE_TYPE_UNKNOWN;
        return pv_bool(ft == FILE_TYPE_PIPE || ft == FILE_TYPE_DISK);
    }
    if (strcmp(method, "is_stdout_tty") == 0) {
        HANDLE h = GetStdHandle(STD_OUTPUT_HANDLE);
        DWORD ft = (h && h != INVALID_HANDLE_VALUE) ? GetFileType(h) : FILE_TYPE_UNKNOWN;
        return pv_bool(ft == FILE_TYPE_CHAR);
    }
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_fs_hosted(const char *method, int argc,
                                                   const prpl_val_t *argv) {
    bool handled = false;
    prpl_val_t io = pv_fs_win32_stdio(method, &handled);
    if (handled)
        return io;
    const char *path = (argc >= 1) ? pv_to_str(argv[0]) : "";
    bool follow = (argc >= 2 && argv[1].tag == PV_BOOL && argv[1].as.b);
    if (strcmp(method, "list_entries") == 0)
        return pv_fs_list_entries(path, follow);
    if (strcmp(method, "stat_entry") == 0)
        return pv_fs_stat_entry(path, follow);
    if (strcmp(method, "walk") == 0 || strcmp(method, "walk_opts") == 0)
        return pv_fs_win32_walk(path);
    if (!strcmp(method, "sha256"))
        return pv_file_digest(path);
    prpl_val_t mres = pv_std_fs_ops_mut(method, path, argc, argv, &handled);
    if (handled)
        return mres;
    prpl_val_t eres = pv_std_fs_ops_ext(method, path, argc, argv, &handled);
    if (handled)
        return eres;
    return pv_fs_win32_stat(path, method);
}
#endif

PRPL_STD_INLINE static prpl_val_t pv_std_fs(const char *method, int argc, const prpl_val_t *argv) {
    if (!strcmp(method, "lock_directory"))
        return pv_directory_lock(argc, argv);
    if (!strcmp(method, "safe_path"))
        return pv_safe_path(argc, argv);
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    return pv_std_fs_hosted(method, argc, argv);
#else
    (void)argc;
    (void)argv;
    if (strcmp(method, "is_stdin_pipe") == 0 || strcmp(method, "is_stdout_tty") == 0)
        return pv_bool(false);
    if (strcmp(method, "walk") == 0 || strcmp(method, "walk_opts") == 0 ||
        strcmp(method, "list_entries") == 0 || strcmp(method, "list_names") == 0)
        return pv_list_new();
    return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
#endif
}
