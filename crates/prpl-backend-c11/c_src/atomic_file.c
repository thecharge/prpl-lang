#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
typedef struct {
    char *path;
    int parent;
    FILE *stream;
} prpl_checkpoint_file;

static int prpl_open_parent(char *copy) {
    char *slash = strrchr(copy, '/');
    if (slash)
        slash[slash == copy ? 1 : 0] = 0;
    return open(slash ? copy : ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
}

static bool prpl_checkpoint_open(prpl_checkpoint_file *file, const char *path) {
    const size_t extra = 64;
    size_t length = strlen(path);
    if (length > SIZE_MAX - extra)
        return false;
    char *copy = malloc(length + extra);
    if (!copy)
        return false;
    memcpy(copy, path, length + 1);
    int parent = prpl_open_parent(copy);
    if (parent < 0) {
        free(copy);
        return false;
    }
    memcpy(copy, path, length);
#if defined(__linux__) && defined(O_TMPFILE)
    // An interrupted write cannot leave a partial file in the directory.
    static _Atomic unsigned long sequence;
    snprintf(copy + length, extra, ".tmp.%ld.%lu", (long)getpid(), atomic_fetch_add(&sequence, 1));
    int fd = openat(parent, ".", O_TMPFILE | O_WRONLY | O_CLOEXEC, 0600);
#else
    memcpy(copy + length, ".tmp.XXXXXX", 12);
    int fd = mkstemp(copy);
#endif
    FILE *stream = fd < 0 ? NULL : fdopen(fd, "wb");
    if (!stream) {
        if (fd >= 0) {
            close(fd);
#if !defined(__linux__) || !defined(O_TMPFILE)
            unlink(copy);
#endif
        }
        close(parent);
        free(copy);
        return false;
    }
    *file = (prpl_checkpoint_file){copy, parent, stream};
    return true;
}

static bool prpl_finish_atomic(prpl_checkpoint_file *file, const char *path, bool complete) {
    FILE *fp = file->stream;
    bool ok = complete && !ferror(fp) && fflush(fp) == 0 && fsync(fileno(fp)) == 0;
#if defined(__linux__) && defined(O_TMPFILE)
    bool linked = ok && linkat(fileno(fp), "", AT_FDCWD, file->path, AT_EMPTY_PATH) == 0;
#else
    bool linked = true;
#endif
    if (fclose(fp))
        ok = false;
    bool installed = ok && linked && fsync(file->parent) == 0 && rename(file->path, path) == 0;
    if (linked && !installed)
        unlink(file->path);
    free(file->path);
    bool durable = installed && fsync(file->parent) == 0;
    return close(file->parent) == 0 && durable;
}

static FILE *pv_open_regular(const char *path) {
    int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    if (fd < 0)
        return NULL;
    struct stat info;
    FILE *fp = NULL;
    if (fstat(fd, &info) == 0 && S_ISREG(info.st_mode))
        fp = fdopen(fd, "rb");
    if (!fp)
        close(fd);
    return fp;
}

static bool prpl_copy_line(FILE *output, prpl_val_t path) {
    if (path.tag != PV_TEXT)
        return false;
    FILE *source = pv_open_regular(path.as.s);
    if (!source)
        return false;
    unsigned char buffer[8192];
    bool complete = true;
    size_t count;
    while ((count = fread(buffer, 1, sizeof(buffer), source))) {
        if (fwrite(buffer, 1, count, output) != count) {
            complete = false;
            break;
        }
    }
    complete = complete && feof(source) && !ferror(source);
    return fclose(source) == 0 && complete && fputc('\n', output) != EOF;
}

static bool prpl_atomic_lines(const char *path, prpl_val_t sources) {
    prpl_checkpoint_file file;
    if (sources.tag != PV_LIST || !prpl_checkpoint_open(&file, path))
        return false;
    bool complete = true;
    for (int64_t i = 0; i < sources.as.list->len && complete; ++i)
        complete = prpl_copy_line(file.stream, pv_at(sources.as.list, i));
    return prpl_finish_atomic(&file, path, complete);
}
#elif defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
#include <errno.h>

static char *prpl_wasm_tmp_path(const char *path) {
    size_t n = strlen(path);
    char *tmp = malloc(n + 5);
    if (!tmp)
        return NULL;
    memcpy(tmp, path, n);
    memcpy(tmp + n, ".tmp", 5);
    return tmp;
}

static bool prpl_wasm_copy_line(FILE *out, prpl_val_t item) {
    if (item.tag != PV_TEXT)
        return false;
    FILE *in = fopen(item.as.s, "rb");
    if (!in)
        return false;
    unsigned char buf[4096];
    size_t got;
    bool ok = true;
    while ((got = fread(buf, 1, sizeof(buf), in))) {
        if (fwrite(buf, 1, got, out) != got) {
            ok = false;
            break;
        }
    }
    ok = ok && feof(in) && !ferror(in);
    return fclose(in) == 0 && ok && fputc('\n', out) != EOF;
}

static bool prpl_atomic_lines(const char *path, prpl_val_t sources) {
    if (sources.tag != PV_LIST)
        return false;
    char *tmp = prpl_wasm_tmp_path(path);
    if (!tmp)
        return false;
    FILE *out = fopen(tmp, "wb");
    if (!out) {
        free(tmp);
        return false;
    }
    bool ok = true;
    for (int64_t i = 0; i < sources.as.list->len && ok; ++i)
        ok = prpl_wasm_copy_line(out, pv_at(sources.as.list, i));
    if (fclose(out) != 0)
        ok = false;
    ok = ok && rename(tmp, path) == 0;
    if (!ok)
        remove(tmp);
    free(tmp);
    return ok;
}
#endif

static bool prpl_write_atomic(const char *path, const char *text) {
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
    prpl_checkpoint_file file;
    if (!prpl_checkpoint_open(&file, path))
        return false;
    size_t size = strlen(text);
    bool complete = fwrite(text, 1, size, file.stream) == size;
    return prpl_finish_atomic(&file, path, complete);
#elif defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    char *tmp = prpl_wasm_tmp_path(path);
    if (!tmp)
        return false;
    FILE *fp = fopen(tmp, "wb");
    if (!fp) {
        free(tmp);
        return false;
    }
    size_t size = strlen(text);
    bool ok = fwrite(text, 1, size, fp) == size;
    if (fclose(fp) != 0)
        ok = false;
    ok = ok && rename(tmp, path) == 0;
    if (!ok)
        remove(tmp);
    free(tmp);
    return ok;
#else
    (void)path;
    (void)text;
    return false;
#endif
}

static bool prpl_remove_durable(const char *path) {
#if defined(__unix__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
    const char *leaf = strrchr(path, '/');
    leaf = leaf ? leaf + 1 : path;
    if (!*leaf)
        return false;
    int parent = prpl_open_parent(prpl_rt_strdup(path));
    if (parent < 0)
        return false;
    bool removed = unlinkat(parent, leaf, 0) == 0 || errno == ENOENT;
    bool durable = removed && fsync(parent) == 0;
    return close(parent) == 0 && durable;
#elif defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
    return remove(path) == 0 || errno == ENOENT;
#else
    (void)path;
    return false;
#endif
}
