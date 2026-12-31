/* Extended std/fs operations for C11/LLVM (fail-closed on WASM/no_std). */

#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)

static prpl_val_t prpl_fs_err_msg(const char *msg) { return pv_err("IoError", msg); }

static prpl_val_t prpl_fs_err_errno(const char *fallback) {
    const char *msg = strerror(errno);
    return prpl_fs_err_msg((msg && msg[0]) ? prpl_rt_strdup(msg) : fallback);
}

static int prpl_fs_name_cmp(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static const char **prpl_fs_names_grow(const char **names, const char **stack_names, size_t len,
                                       size_t *cap) {
    size_t next_cap = (*cap) * 2u;
    const char **next = (names == stack_names)
                            ? (const char **)malloc(next_cap * sizeof(const char *))
                            : (const char **)realloc(names, next_cap * sizeof(const char *));
    if (!next)
        return NULL;
    if (names == stack_names)
        memcpy(next, stack_names, len * sizeof(const char *));
    *cap = next_cap;
    return next;
}

/* Fast directory entry name listing: pure opendir/readdir with ZERO lstat/getpwuid syscalls. */
static prpl_val_t pv_fs_list_names(const char *dir, bool include_hidden) {
    prpl_val_t out = pv_list_new();
    DIR *d = opendir(dir);
    if (!d)
        return out;
    const char *stack_names[256];
    const char **names = stack_names;
    size_t len = 0u, cap = 256u;
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        const char *nm = ent->d_name;
        if (nm[0] == '.' && (!nm[1] || (nm[1] == '.' && !nm[2])))
            continue;
        if (!include_hidden && nm[0] == '.')
            continue;
        if (len == cap) {
            const char **next = prpl_fs_names_grow(names, stack_names, len, &cap);
            if (!next)
                break;
            names = next;
        }
        names[len++] = prpl_rt_strdup(nm);
    }
    closedir(d);
    if (len > 1u)
        qsort(names, len, sizeof(const char *), prpl_fs_name_cmp);
    for (size_t i = 0u; i < len; ++i)
        pv_list_push_mut(out.as.list, pv_text(names[i]));
    if (names != stack_names)
        free(names);
    return out;
}

static prpl_val_t pv_fs_mkdir_all(const char *path) {
    if (!path || !path[0])
        return prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE);
    char *buf = strdup(path);
    if (!buf)
        return prpl_fs_err_msg(PRPL_MSG_OUT_OF_MEMORY);
    size_t len = strlen(buf);
    while (len > 1u && buf[len - 1u] == '/')
        buf[--len] = '\0';
    for (char *p = buf + 1; *p; ++p) {
        if (*p == '/') {
            *p = '\0';
            if (mkdir(buf, 0755) != 0 && errno != EEXIST) {
                prpl_val_t err = prpl_fs_err_errno("mkdir failed");
                free(buf);
                return err;
            }
            *p = '/';
        }
    }
    int rc = mkdir(buf, 0755);
    int saved = errno;
    free(buf);
    if (rc != 0 && saved != EEXIST) {
        errno = saved;
        return prpl_fs_err_errno("mkdir_all failed");
    }
    return pv_bool(true);
}

static int prpl_fs_remove_all_rec(const char *path) {
    struct stat st;
    if (lstat(path, &st) != 0)
        return -1;
    if (!S_ISDIR(st.st_mode))
        return unlink(path);
    DIR *d = opendir(path);
    if (!d)
        return -1;
    struct dirent *ent;
    int rc = 0;
    while ((ent = readdir(d)) != NULL) {
        if (!strcmp(ent->d_name, ".") || !strcmp(ent->d_name, ".."))
            continue;
        size_t need = strlen(path) + strlen(ent->d_name) + 2u;
        char *child = (char *)malloc(need);
        if (!child) {
            rc = -1;
            break;
        }
        snprintf(child, need, "%s/%s", path, ent->d_name);
        if (prpl_fs_remove_all_rec(child) != 0)
            rc = -1;
        free(child);
    }
    closedir(d);
    return rc == 0 ? rmdir(path) : -1;
}

static prpl_val_t pv_fs_copy(const char *src, const char *dst) {
    FILE *in = fopen(src, "rb");
    if (!in)
        return prpl_fs_err_errno("cannot open source file");
    FILE *out = fopen(dst, "wb");
    if (!out) {
        int saved = errno;
        fclose(in);
        errno = saved;
        return prpl_fs_err_errno("cannot open destination file");
    }
    uint8_t buf[16384];
    int64_t total = 0;
    bool ok = true;
    for (;;) {
        size_t n = fread(buf, 1u, sizeof(buf), in);
        if (n > 0u) {
            if (fwrite(buf, 1u, n, out) != n) {
                ok = false;
                break;
            }
            total += (int64_t)n;
        }
        if (n < sizeof(buf)) {
            if (ferror(in))
                ok = false;
            break;
        }
    }
    int err = errno;
    fclose(in);
    if (fclose(out) != 0)
        ok = false;
    if (!ok) {
        errno = err;
        return prpl_fs_err_errno("file copy failed");
    }
    return pv_int(total);
}

static prpl_val_t pv_fs_append(const char *path, const char *content) {
    FILE *fp = fopen(path, "ab");
    if (!fp)
        return prpl_fs_err_errno("cannot open file for append");
    size_t len = strlen(content);
    bool ok = (len == 0u || fwrite(content, 1u, len, fp) == len);
    int err = errno;
    if (fclose(fp) != 0)
        ok = false;
    if (!ok) {
        errno = err;
        return prpl_fs_err_errno("append failed");
    }
    return pv_bool(true);
}

static prpl_val_t pv_fs_read_bytes(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("cannot read file bytes");
    prpl_val_t list = pv_list_new();
    uint8_t buf[8192];
    for (;;) {
        size_t n = fread(buf, 1u, sizeof(buf), fp);
        for (size_t i = 0u; i < n; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)buf[i]));
        if (n < sizeof(buf))
            break;
    }
    bool failed = ferror(fp) != 0;
    fclose(fp);
    return failed ? prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE) : list;
}

static prpl_val_t pv_fs_write_bytes(const char *path, prpl_val_t val) {
    if (val.tag != PV_LIST || !val.as.list)
        return prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
    FILE *fp = fopen(path, "wb");
    if (!fp)
        return prpl_fs_err_errno("cannot write file bytes");
    int64_t n = val.as.list->len;
    bool ok = true;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = pv_at(val.as.list, i);
        if (it.tag != PV_INT || it.as.i < 0 || it.as.i > 255) {
            fclose(fp);
            return prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
        }
        uint8_t b = (uint8_t)it.as.i;
        if (fwrite(&b, 1u, 1u, fp) != 1u) {
            ok = false;
            break;
        }
    }
    if (fclose(fp) != 0)
        ok = false;
    return ok ? pv_bool(true) : prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
}

static const char *prpl_fs_tmp_root(void) {
    const char *root = getenv(PRPL_ENV_TMPDIR);
#ifdef P_tmpdir
    if (!root || !root[0])
        root = P_tmpdir;
#endif
    return (root && root[0]) ? root : "/tmp";
}

static prpl_val_t pv_fs_temp_file(const char *prefix) {
    const char *root = prpl_fs_tmp_root();
    const char *pref = (prefix && prefix[0]) ? prefix : "prpl_";
    size_t need = strlen(root) + strlen(pref) + 16u;
    char *tmpl = (char *)malloc(need);
    if (!tmpl)
        return prpl_fs_err_msg(PRPL_MSG_OUT_OF_MEMORY);
    snprintf(tmpl, need, "%s/%sXXXXXX", root, pref);
    int fd = mkstemp(tmpl);
    if (fd < 0) {
        prpl_val_t err = prpl_fs_err_errno("cannot create temp file");
        free(tmpl);
        return err;
    }
    close(fd);
    prpl_val_t out = pv_text(prpl_rt_strdup(tmpl));
    free(tmpl);
    return out;
}

static prpl_val_t pv_fs_read_text(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("cannot read file");
    prpl_sbuf_t sb = {0};
    char buf[8192];
    size_t n;
    while ((n = fread(buf, 1u, sizeof(buf), fp)) > 0u)
        sb_append_n(&sb, buf, n);
    bool err = ferror(fp) != 0;
    fclose(fp);
    return err ? prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE) : pv_text(sb.data ? sb.data : "");
}

static prpl_val_t pv_fs_write_text(const char *path, const char *s) {
    FILE *fp = fopen(path, "wb");
    if (!fp)
        return prpl_fs_err_errno("cannot write file");
    size_t len = strlen(s);
    bool ok = (len == 0u || fwrite(s, 1u, len, fp) == len);
    int saved = errno;
    if (fclose(fp) != 0)
        ok = false;
    if (!ok) {
        errno = saved;
        return prpl_fs_err_errno("write failed");
    }
    return pv_bool(true);
}

static prpl_val_t pv_fs_remove_one(const char *path) {
    struct stat st;
    int rc = (lstat(path, &st) == 0 && S_ISDIR(st.st_mode)) ? rmdir(path) : unlink(path);
    return rc == 0 ? pv_bool(true) : prpl_fs_err_errno("remove failed");
}

static prpl_val_t pv_std_fs_ops_rw(const char *method, const char *path, int argc,
                                   const prpl_val_t *argv, bool *handled) {
    *handled = true;
    if (!strcmp(method, "copy") && argc >= 2)
        return pv_fs_copy(path, pv_to_str(argv[1]));
    if (!strcmp(method, "append") && argc >= 2)
        return pv_fs_append(path, pv_to_str(argv[1]));
    if (!strcmp(method, "read"))
        return pv_fs_read_text(path);
    if (!strcmp(method, "write") && argc >= 2)
        return pv_fs_write_text(path, pv_to_str(argv[1]));
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_fs_ops_mut(const char *method, const char *path, int argc,
                                                    const prpl_val_t *argv, bool *handled) {
    prpl_val_t rw = pv_std_fs_ops_rw(method, path, argc, argv, handled);
    if (*handled)
        return rw;
    *handled = true;
    if (!strcmp(method, "mkdir"))
        return mkdir(path, 0755) == 0 ? pv_bool(true) : prpl_fs_err_errno("mkdir failed");
    if (!strcmp(method, "mkdir_all"))
        return pv_fs_mkdir_all(path);
    if (!strcmp(method, "remove"))
        return pv_fs_remove_one(path);
    if (!strcmp(method, "remove_all"))
        return prpl_fs_remove_all_rec(path) == 0 ? pv_bool(true)
                                                 : prpl_fs_err_errno("remove_all failed");
    if (!strcmp(method, "rename") && argc >= 2)
        return rename(path, pv_to_str(argv[1])) == 0 ? pv_bool(true)
                                                     : prpl_fs_err_errno("rename failed");
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_fs_flush_posix(const char *path) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0)
        return prpl_fs_err_errno("flush open failed");
    int rc = fsync(fd);
    int saved = errno;
    close(fd);
    if (rc != 0) {
        errno = saved;
        return prpl_fs_err_errno("flush failed");
    }
    return pv_bool(true);
}

static prpl_val_t pv_fs_seek_posix(const char *path, int64_t off, int64_t want) {
    if (off < 0)
        return prpl_fs_err_msg("seek offset must be non-negative");
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("cannot open file for seek");
    if (fseeko(fp, (off_t)off, SEEK_SET) != 0) {
        int saved = errno;
        fclose(fp);
        errno = saved;
        return prpl_fs_err_errno("seek failed");
    }
    prpl_val_t list = pv_list_new();
    uint8_t buf[4096];
    int64_t rem = want > 0 ? want : 0;
    while (rem > 0) {
        size_t chunk = (uint64_t)rem > sizeof(buf) ? sizeof(buf) : (size_t)rem;
        size_t n = fread(buf, 1u, chunk, fp);
        for (size_t i = 0u; i < n; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)buf[i]));
        if (n < chunk)
            break;
        rem -= (int64_t)n;
    }
    bool failed = ferror(fp) != 0;
    fclose(fp);
    return failed ? prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE) : list;
}

static prpl_val_t pv_fs_io_ops_posix(const char *method, const char *path, int argc,
                                     const prpl_val_t *argv, bool *handled) {
    *handled = true;
    if (!strcmp(method, "hard_link") && argc >= 2)
        return link(path, pv_to_str(argv[1])) == 0 ? pv_bool(true)
                                                   : prpl_fs_err_errno("hard_link failed");
    if (!strcmp(method, "truncate") && argc >= 2) {
        if (argv[1].tag != PV_INT || argv[1].as.i < 0)
            return prpl_fs_err_msg("truncate length must be non-negative");
        return truncate(path, (off_t)argv[1].as.i) == 0 ? pv_bool(true)
                                                        : prpl_fs_err_errno("truncate failed");
    }
    if (!strcmp(method, "flush"))
        return pv_fs_flush_posix(path);
    if (!strcmp(method, "seek") && argc >= 3) {
        int64_t off = argv[1].tag == PV_INT ? argv[1].as.i : -1;
        int64_t len = argv[2].tag == PV_INT ? argv[2].as.i : 0;
        return pv_fs_seek_posix(path, off, len);
    }
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_fs_link_ops(const char *method, const char *path, int argc,
                                 const prpl_val_t *argv, bool *handled) {
    prpl_val_t io = pv_fs_io_ops_posix(method, path, argc, argv, handled);
    if (*handled)
        return io;
    *handled = true;
    if (!strcmp(method, "readlink")) {
        char buf[4096];
        ssize_t n = readlink(path, buf, sizeof(buf) - 1u);
        if (n < 0)
            return prpl_fs_err_errno("readlink failed");
        buf[n] = '\0';
        return pv_text(prpl_rt_strdup(buf));
    }
    if (!strcmp(method, "symlink") && argc >= 2)
        return symlink(path, pv_to_str(argv[1])) == 0 ? pv_bool(true)
                                                      : prpl_fs_err_errno("symlink failed");
    if (!strcmp(method, "canonicalize")) {
        char resolved[4096];
        if (!realpath(path, resolved))
            return prpl_fs_err_errno("canonicalize failed");
        return pv_text(prpl_rt_strdup(resolved));
    }
    if (!strcmp(method, "chmod") && argc >= 2) {
        mode_t mode = (argv[1].tag == PV_INT) ? (mode_t)(argv[1].as.i & 07777) : 0644;
        return chmod(path, mode) == 0 ? pv_bool(true) : prpl_fs_err_errno("chmod failed");
    }
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_fs_ops_ext(const char *method, const char *path, int argc,
                                                    const prpl_val_t *argv, bool *handled) {
    prpl_val_t link_res = pv_fs_link_ops(method, path, argc, argv, handled);
    if (*handled)
        return link_res;
    *handled = true;
    if (!strcmp(method, "list_names"))
        return pv_fs_list_names(path, argc >= 2 && argv[1].tag == PV_BOOL && argv[1].as.b);
    if (!strcmp(method, "read_bytes"))
        return pv_fs_read_bytes(path);
    if (!strcmp(method, "write_bytes") && argc >= 2)
        return pv_fs_write_bytes(path, argv[1]);
    if (!strcmp(method, "temp_dir"))
        return pv_text(prpl_rt_strdup(prpl_fs_tmp_root()));
    if (!strcmp(method, "temp_file"))
        return pv_fs_temp_file(argc >= 1 ? path : "");
    *handled = false;
    return pv_null();
}
#elif defined(_WIN32) && !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) &&                        \
    !defined(PRPL_EMBEDDED_NO_STD)

static prpl_val_t prpl_fs_err_msg(const char *msg) { return pv_err("IoError", msg); }

static prpl_val_t prpl_fs_err_errno(const char *fallback) {
    const char *msg = strerror(errno);
    return prpl_fs_err_msg((msg && msg[0]) ? prpl_rt_strdup(msg) : fallback);
}

static int prpl_fs_name_cmp(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static const char **prpl_fs_names_grow(const char **names, const char **stack_names, size_t len,
                                       size_t *cap) {
    size_t next_cap = (*cap) * 2u;
    const char **next = (names == stack_names)
                            ? (const char **)malloc(next_cap * sizeof(const char *))
                            : (const char **)realloc(names, next_cap * sizeof(const char *));
    if (!next)
        return NULL;
    if (names == stack_names)
        memcpy(next, stack_names, len * sizeof(const char *));
    *cap = next_cap;
    return next;
}

static prpl_val_t pv_fs_list_names(const char *dir, bool include_hidden) {
    prpl_val_t out = pv_list_new();
    size_t dlen = strlen(dir);
    char *pattern = (char *)malloc(dlen + 3u);
    if (!pattern)
        return out;
    snprintf(pattern, dlen + 3u, "%s\\*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    free(pattern);
    if (h == INVALID_HANDLE_VALUE)
        return out;
    const char *stack_names[256];
    const char **names = stack_names;
    size_t len = 0u, cap = 256u;
    do {
        const char *nm = fd.cFileName;
        if (nm[0] == '.' && (!nm[1] || (nm[1] == '.' && !nm[2])))
            continue;
        if (!include_hidden && nm[0] == '.')
            continue;
        if (len == cap) {
            const char **next = prpl_fs_names_grow(names, stack_names, len, &cap);
            if (!next)
                break;
            names = next;
        }
        names[len++] = prpl_rt_strdup(nm);
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    if (len > 1u)
        qsort(names, len, sizeof(const char *), prpl_fs_name_cmp);
    for (size_t i = 0u; i < len; ++i)
        pv_list_push_mut(out.as.list, pv_text(names[i]));
    if (names != stack_names)
        free(names);
    return out;
}

static bool pv_fs_win32_sep(char c) { return c == '/' || c == '\\'; }

static prpl_val_t pv_fs_mkdir_all(const char *path) {
    if (!path || !path[0])
        return prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE);
    char *buf = _strdup(path);
    if (!buf)
        return prpl_fs_err_msg(PRPL_MSG_OUT_OF_MEMORY);
    size_t len = strlen(buf);
    while (len > 1u && pv_fs_win32_sep(buf[len - 1u]))
        buf[--len] = '\0';
    for (char *p = buf + 1; *p; ++p) {
        if (!pv_fs_win32_sep(*p) || (p == buf + 2 && buf[1] == ':'))
            continue;
        char saved_c = *p;
        *p = '\0';
        if (_mkdir(buf) != 0 && errno != EEXIST) {
            prpl_val_t err = prpl_fs_err_errno("mkdir failed");
            free(buf);
            return err;
        }
        *p = saved_c;
    }
    int rc = _mkdir(buf);
    int saved = errno;
    free(buf);
    if (rc != 0 && saved != EEXIST) {
        errno = saved;
        return prpl_fs_err_errno("mkdir_all failed");
    }
    return pv_bool(true);
}

static int prpl_fs_remove_all_rec(const char *path) {
    DWORD attrs = GetFileAttributesA(path);
    if (attrs == INVALID_FILE_ATTRIBUTES)
        return -1;
    if (!(attrs & FILE_ATTRIBUTE_DIRECTORY))
        return _unlink(path);
    size_t plen = strlen(path);
    char *pattern = (char *)malloc(plen + 3u);
    if (!pattern)
        return -1;
    snprintf(pattern, plen + 3u, "%s\\*", path);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    free(pattern);
    if (h == INVALID_HANDLE_VALUE)
        return _rmdir(path);
    int rc = 0;
    do {
        if (!strcmp(fd.cFileName, ".") || !strcmp(fd.cFileName, ".."))
            continue;
        size_t need = plen + strlen(fd.cFileName) + 2u;
        char *child = (char *)malloc(need);
        if (!child) {
            rc = -1;
            break;
        }
        snprintf(child, need, "%s\\%s", path, fd.cFileName);
        if (prpl_fs_remove_all_rec(child) != 0)
            rc = -1;
        free(child);
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    return rc == 0 ? _rmdir(path) : -1;
}

static prpl_val_t pv_fs_copy(const char *src, const char *dst) {
    FILE *in = fopen(src, "rb");
    if (!in)
        return prpl_fs_err_errno("cannot open source file");
    FILE *out = fopen(dst, "wb");
    if (!out) {
        int saved = errno;
        fclose(in);
        errno = saved;
        return prpl_fs_err_errno("cannot open destination file");
    }
    uint8_t buf[16384];
    int64_t total = 0;
    bool ok = true;
    for (;;) {
        size_t n = fread(buf, 1u, sizeof(buf), in);
        if (n > 0u) {
            if (fwrite(buf, 1u, n, out) != n) {
                ok = false;
                break;
            }
            total += (int64_t)n;
        }
        if (n < sizeof(buf)) {
            if (ferror(in))
                ok = false;
            break;
        }
    }
    int err = errno;
    fclose(in);
    if (fclose(out) != 0)
        ok = false;
    if (!ok) {
        errno = err;
        return prpl_fs_err_errno("file copy failed");
    }
    return pv_int(total);
}

static prpl_val_t pv_fs_append(const char *path, const char *content) {
    FILE *fp = fopen(path, "ab");
    if (!fp)
        return prpl_fs_err_errno("cannot open file for append");
    size_t len = strlen(content);
    bool ok = (len == 0u || fwrite(content, 1u, len, fp) == len);
    int err = errno;
    if (fclose(fp) != 0)
        ok = false;
    if (!ok) {
        errno = err;
        return prpl_fs_err_errno("append failed");
    }
    return pv_bool(true);
}

static prpl_val_t pv_fs_read_bytes(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("cannot read file bytes");
    prpl_val_t list = pv_list_new();
    uint8_t buf[8192];
    for (;;) {
        size_t n = fread(buf, 1u, sizeof(buf), fp);
        for (size_t i = 0u; i < n; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)buf[i]));
        if (n < sizeof(buf))
            break;
    }
    bool failed = ferror(fp) != 0;
    fclose(fp);
    return failed ? prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE) : list;
}

static prpl_val_t pv_fs_write_bytes(const char *path, prpl_val_t val) {
    if (val.tag != PV_LIST || !val.as.list)
        return prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
    FILE *fp = fopen(path, "wb");
    if (!fp)
        return prpl_fs_err_errno("cannot write file bytes");
    int64_t n = val.as.list->len;
    bool ok = true;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = pv_at(val.as.list, i);
        if (it.tag != PV_INT || it.as.i < 0 || it.as.i > 255) {
            fclose(fp);
            return prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
        }
        uint8_t b = (uint8_t)it.as.i;
        if (fwrite(&b, 1u, 1u, fp) != 1u) {
            ok = false;
            break;
        }
    }
    if (fclose(fp) != 0)
        ok = false;
    return ok ? pv_bool(true) : prpl_fs_err_msg(PRPL_MSG_CANNOT_FINISH_WRITING_FILE);
}

static prpl_val_t pv_fs_read_text(const char *path) {
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("cannot read file");
    prpl_sbuf_t sb = {0};
    char buf[8192];
    size_t n;
    while ((n = fread(buf, 1u, sizeof(buf), fp)) > 0u)
        sb_append_n(&sb, buf, n);
    bool err = ferror(fp) != 0;
    fclose(fp);
    return err ? prpl_fs_err_msg(PRPL_MSG_CANNOT_READ_FILE) : pv_text(sb.data ? sb.data : "");
}

static prpl_val_t pv_fs_write_text(const char *path, const char *s) {
    FILE *fp = fopen(path, "wb");
    if (!fp)
        return prpl_fs_err_errno("cannot write file");
    size_t len = strlen(s);
    bool ok = (len == 0u || fwrite(s, 1u, len, fp) == len);
    int saved = errno;
    if (fclose(fp) != 0)
        ok = false;
    if (!ok) {
        errno = saved;
        return prpl_fs_err_errno("write failed");
    }
    return pv_bool(true);
}

static const char *prpl_fs_tmp_root(void) {
    static _Thread_local char dir[MAX_PATH];
    DWORD dlen = GetTempPathA((DWORD)sizeof(dir), dir);
    if (dlen > 0u && dlen < sizeof(dir))
        return dir;
    return ".";
}

static prpl_val_t pv_fs_temp_file(const char *prefix) {
    char dir[MAX_PATH];
    DWORD dlen = GetTempPathA((DWORD)sizeof(dir), dir);
    if (dlen == 0u || dlen >= sizeof(dir))
        snprintf(dir, sizeof(dir), "%s", prpl_fs_tmp_root());
    char out[MAX_PATH];
    const char *pref = (prefix && prefix[0]) ? prefix : "prp";
    if (GetTempFileNameA(dir, pref, 0u, out) == 0u)
        return prpl_fs_err_msg("cannot create temp file");
    return pv_text(prpl_rt_strdup(out));
}

static prpl_val_t pv_fs_remove_one(const char *path) {
    DWORD attrs = GetFileAttributesA(path);
    if (attrs == INVALID_FILE_ATTRIBUTES)
        return prpl_fs_err_msg("remove failed");
    int rc = (attrs & FILE_ATTRIBUTE_DIRECTORY) ? _rmdir(path) : _unlink(path);
    return rc == 0 ? pv_bool(true) : prpl_fs_err_errno("remove failed");
}

static prpl_val_t pv_std_fs_ops_rw(const char *method, const char *path, int argc,
                                   const prpl_val_t *argv, bool *handled) {
    *handled = true;
    if (!strcmp(method, "copy") && argc >= 2)
        return pv_fs_copy(path, pv_to_str(argv[1]));
    if (!strcmp(method, "append") && argc >= 2)
        return pv_fs_append(path, pv_to_str(argv[1]));
    if (!strcmp(method, "read"))
        return pv_fs_read_text(path);
    if (!strcmp(method, "write") && argc >= 2)
        return pv_fs_write_text(path, pv_to_str(argv[1]));
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_fs_ops_mut(const char *method, const char *path, int argc,
                                                    const prpl_val_t *argv, bool *handled) {
    prpl_val_t rw = pv_std_fs_ops_rw(method, path, argc, argv, handled);
    if (*handled)
        return rw;
    *handled = true;
    if (!strcmp(method, "mkdir"))
        return _mkdir(path) == 0 ? pv_bool(true) : prpl_fs_err_errno("mkdir failed");
    if (!strcmp(method, "mkdir_all"))
        return pv_fs_mkdir_all(path);
    if (!strcmp(method, "remove"))
        return pv_fs_remove_one(path);
    if (!strcmp(method, "remove_all"))
        return prpl_fs_remove_all_rec(path) == 0 ? pv_bool(true)
                                                 : prpl_fs_err_errno("remove_all failed");
    if (!strcmp(method, "rename") && argc >= 2)
        return rename(path, pv_to_str(argv[1])) == 0 ? pv_bool(true)
                                                     : prpl_fs_err_errno("rename failed");
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_fs_seek_win32(const char *path, int64_t off, int64_t rem) {
    if (off < 0)
        return prpl_fs_err_msg("seek offset must be non-negative");
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return prpl_fs_err_errno("seek failed");
    if (_fseeki64(fp, off, SEEK_SET) != 0) {
        fclose(fp);
        return prpl_fs_err_msg("seek failed");
    }
    prpl_val_t list = pv_list_new();
    uint8_t buf[4096];
    while (rem > 0) {
        size_t chunk = (uint64_t)rem > sizeof(buf) ? sizeof(buf) : (size_t)rem;
        size_t n = fread(buf, 1u, chunk, fp);
        for (size_t i = 0u; i < n; ++i)
            pv_list_push_mut(list.as.list, pv_int((int64_t)buf[i]));
        if (n < chunk)
            break;
        rem -= (int64_t)n;
    }
    fclose(fp);
    return list;
}

static prpl_val_t pv_fs_truncate_win32(const char *path, prpl_val_t len_v) {
    if (len_v.tag != PV_INT || len_v.as.i < 0)
        return prpl_fs_err_msg("truncate length must be non-negative");
    FILE *fp = fopen(path, "r+b");
    if (!fp)
        return prpl_fs_err_errno("truncate failed");
    int rc = _chsize_s(_fileno(fp), len_v.as.i);
    fclose(fp);
    return rc == 0 ? pv_bool(true) : prpl_fs_err_msg("truncate failed");
}

static prpl_val_t pv_fs_io_ops_win32(const char *method, const char *path, int argc,
                                     const prpl_val_t *argv, bool *handled) {
    *handled = true;
    if (!strcmp(method, "hard_link") && argc >= 2)
        return CreateHardLinkA(pv_to_str(argv[1]), path, NULL)
                   ? pv_bool(true)
                   : prpl_fs_err_msg("hard_link failed");
    if (!strcmp(method, "truncate") && argc >= 2)
        return pv_fs_truncate_win32(path, argv[1]);
    if (!strcmp(method, "flush"))
        return pv_bool(true);
    if (!strcmp(method, "seek") && argc >= 3) {
        int64_t off = argv[1].tag == PV_INT ? argv[1].as.i : -1;
        int64_t rem = (argv[2].tag == PV_INT && argv[2].as.i > 0) ? argv[2].as.i : 0;
        return pv_fs_seek_win32(path, off, rem);
    }
    *handled = false;
    return pv_null();
}

PRPL_STD_INLINE static prpl_val_t pv_std_fs_ops_ext(const char *method, const char *path, int argc,
                                                    const prpl_val_t *argv, bool *handled) {
    prpl_val_t io = pv_fs_io_ops_win32(method, path, argc, argv, handled);
    if (*handled)
        return io;
    *handled = true;
    if (!strcmp(method, "canonicalize")) {
        char resolved[MAX_PATH];
        if (!_fullpath(resolved, path, sizeof(resolved)))
            return prpl_fs_err_msg("canonicalize failed");
        return pv_text(prpl_rt_strdup(resolved));
    }
    if (!strcmp(method, "list_names"))
        return pv_fs_list_names(path, argc >= 2 && argv[1].tag == PV_BOOL && argv[1].as.b);
    if (!strcmp(method, "read_bytes"))
        return pv_fs_read_bytes(path);
    if (!strcmp(method, "write_bytes") && argc >= 2)
        return pv_fs_write_bytes(path, argv[1]);
    if (!strcmp(method, "temp_dir"))
        return pv_text(prpl_rt_strdup(prpl_fs_tmp_root()));
    if (!strcmp(method, "temp_file"))
        return pv_fs_temp_file(argc >= 1 ? path : "");
    *handled = false;
    return pv_null();
}
#endif
