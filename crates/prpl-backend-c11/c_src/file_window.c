#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
#include <errno.h>
static int64_t prpl_file_shard_remaining(FILE *fp, int64_t shard, int64_t total);

typedef struct {
    prpl_fs_node_t *node;
    size_t lcap;
    int64_t remaining;
} prpl_file_lines_frame_t;

static bool pv_file_read_line(prpl_file_lines_frame_t *f, size_t *raw_length) {
    size_t len = 0;
    for (;;) {
        if (len + 2 >= f->lcap) {
            size_t ncap = f->lcap * 2u;
            char *nb = (char *)realloc(f->node->buf1, ncap);
            if (!nb) {
                prpl_fs_node_close(f->node);
                return false;
            }
            f->node->buf1 = nb;
            f->lcap = ncap;
        }
        char *res = fgets(f->node->buf1 + len, (int)(f->lcap - len), f->node->fp);
        if (!res) {
            if (ferror(f->node->fp)) {
                prpl_fs_node_close(f->node);
                prpl_fault(PRPL_CODE_F005, PRPL_MSG_CANNOT_READ_FILE, 0);
                return false;
            }
            if (len == 0) {
                prpl_fs_node_close(f->node);
                return false;
            }
            break;
        }
        size_t chunk = strlen(res);
        len += chunk;
        if (len > 0 && f->node->buf1[len - 1] == '\n') {
            break;
        }
    }
    if (f->remaining > 0)
        f->remaining = len >= (uint64_t)f->remaining ? 0 : f->remaining - (int64_t)len;
    *raw_length = len;
    return true;
}

static bool pv_file_lines_step(void *raw_frame, prpl_val_t *out) {
    prpl_file_lines_frame_t *f = (prpl_file_lines_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp)
        return false;
    if (f->remaining == 0) {
        prpl_fs_node_close(f->node);
        return false;
    }
    size_t len = 0;
    if (!pv_file_read_line(f, &len))
        return false;
    while (len > 0 && (f->node->buf1[len - 1] == '\n' || f->node->buf1[len - 1] == '\r')) {
        f->node->buf1[--len] = '\0';
    }
    char *cp = (char *)prpl_rt_alloc(len + 1u);
    memcpy(cp, f->node->buf1, len);
    cp[len] = '\0';
    *out = pv_text(cp);
    return true;
}

static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    if (argc < 1)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
    const char *path = pv_to_str(argv[0]);
    bool is_stdin = (strcmp(path, "-") == 0);
    FILE *fp = is_stdin ? stdin : fopen(path, "rb");
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) {
        if (!is_stdin)
            fclose(fp);
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    }
    size_t lcap = 65536u;
    node->buf1 = (char *)malloc(lcap);
    node->buf2 = is_stdin ? NULL : (char *)malloc(65536u);
    if (!node->buf1 || (!is_stdin && !node->buf2)) {
        free(node->buf1);
        free(node->buf2);
        free(node);
        if (!is_stdin)
            fclose(fp);
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    }
    if (!is_stdin && node->buf2) {
        setvbuf(fp, node->buf2, _IOFBF, 65536u);
    }
    node->fp = fp;
    node->is_stdin = is_stdin;
    (void)prpl_fs_register(node, false);
    prpl_file_lines_frame_t *fr =
        (prpl_file_lines_frame_t *)prpl_rt_alloc(sizeof(prpl_file_lines_frame_t));
    fr->node = node;
    fr->lcap = lcap;
    fr->remaining =
        argc >= 3 && !is_stdin ? prpl_file_shard_remaining(fp, argv[1].as.i, argv[2].as.i) : -1;
    return pv_stream_new(fr, sizeof(*fr), NULL, pv_file_lines_step);
}

typedef struct {
    prpl_fs_node_t *node;
    size_t chunk_bytes;
    size_t capacity;
    uint64_t offset;
    size_t carry_len;
    bool eof_hit;
} prpl_file_chunks_frame_t;

static size_t pv_file_window_cut(prpl_file_chunks_frame_t *f, char *cbuf, char *carry,
                                 size_t total) {
    if (f->eof_hit)
        return total;
    size_t cut = total;
    while (cut > 0 && cbuf[cut - 1] != '\n')
        cut--;
    if (cut > 0 && cut < total) {
        f->carry_len = total - cut;
        memcpy(carry, cbuf + cut, f->carry_len);
        return cut;
    }
    return total;
}

static bool pv_window_error(prpl_file_chunks_frame_t *f, const char *code, const char *message) {
    prpl_fs_node_close(f->node);
    prpl_fault(code, message, 0);
    return false;
}

/* A full window with no LF belongs to one record. Read only through its
   terminator, leaving subsequent records in the buffered FILE. */
static bool pv_window_extend(prpl_file_chunks_frame_t *f, size_t *len) {
    while (!f->eof_hit) {
        int c = fgetc(f->node->fp);
        if (c == EOF) {
            if (ferror(f->node->fp))
                return pv_window_error(f, PRPL_CODE_F005, PRPL_MSG_CANNOT_READ_FILE);
            f->eof_hit = true;
            break;
        }
        if (*len == PRPL_MAX_RECORD_BYTES) {
            char msg[128];
            snprintf(msg, sizeof(msg), "%s %llu", PRPL_MSG_RECORD_TOO_LONG,
                     (unsigned long long)f->offset);
            return pv_window_error(f, PRPL_CODE_F005, msg);
        }
        if (*len == f->capacity) {
            size_t next = f->capacity * 2u;
            if (next > PRPL_MAX_RECORD_BYTES)
                next = PRPL_MAX_RECORD_BYTES;
            char *grown = (char *)realloc(f->node->buf1, next + 1u);
            if (!grown)
                return pv_window_error(f, PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY);
            f->node->buf1 = grown;
            f->capacity = next;
        }
        f->node->buf1[(*len)++] = (char)c;
        if (c == '\n')
            break;
    }
    return true;
}

static bool pv_file_window(void *raw_frame, prpl_val_t *out, bool borrow) {
    prpl_file_chunks_frame_t *f = (prpl_file_chunks_frame_t *)raw_frame;
    if (!f || !f->node || !f->node->fp)
        return false;
    char *cbuf = f->node->buf1;
    char *carry = f->node->buf2;
    size_t total = 0;
    if (f->carry_len > 0) {
        memcpy(cbuf, carry, f->carry_len);
        total = f->carry_len;
        f->carry_len = 0;
    }
    if (!f->eof_hit && total < f->chunk_bytes) {
        size_t need = f->chunk_bytes - total;
        size_t got = fread(cbuf + total, 1, need, f->node->fp);
        total += got;
        if (ferror(f->node->fp))
            return pv_window_error(f, PRPL_CODE_F005, PRPL_MSG_CANNOT_READ_FILE);
        if (got < need && feof(f->node->fp))
            f->eof_hit = true;
    }
    if (total == 0) {
        prpl_fs_node_close(f->node);
        return false;
    }
    size_t emit_len = pv_file_window_cut(f, cbuf, carry, total);
    if (emit_len == total && cbuf[total - 1] != '\n' && !pv_window_extend(f, &emit_len))
        return false;
    cbuf = f->node->buf1;
    f->offset += emit_len;
    cbuf[emit_len] = '\0';
    if (borrow) {
        *out = pv_text(cbuf);
        return true;
    }
    char *cp = (char *)prpl_rt_alloc(emit_len + 1u);
    memcpy(cp, cbuf, emit_len);
    cp[emit_len] = '\0';
    *out = pv_text(cp);
    return true;
}

static bool pv_file_chunks_step(void *frame, prpl_val_t *out) {
    return pv_file_window(frame, out, false);
}

static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    if (argc < 1)
        return pv_err("IoError", PRPL_MSG_MISSING_FILE_PATH);
    const char *path = pv_to_str(argv[0]);
    int64_t req = (argc >= 2 && argv[1].tag == PV_INT && argv[1].as.i > 0) ? argv[1].as.i : 262144;
    if (req < 1024)
        req = 1024;
    if (req > PRPL_MAX_RECORD_BYTES)
        req = PRPL_MAX_RECORD_BYTES;
    size_t chunk_bytes = (size_t)req;
    FILE *fp = fopen(path, "rb");
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    prpl_fs_node_t *node = (prpl_fs_node_t *)calloc(1, sizeof(prpl_fs_node_t));
    if (!node) {
        fclose(fp);
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    }
    node->buf1 = (char *)malloc(chunk_bytes + 1u);
    node->buf2 = (char *)malloc(chunk_bytes + 1u);
    if (!node->buf1 || !node->buf2) {
        free(node->buf1);
        free(node->buf2);
        free(node);
        fclose(fp);
        return pv_err("IoError", PRPL_MSG_OUT_OF_MEMORY);
    }
    node->fp = fp;
    (void)prpl_fs_register(node, false);
    prpl_file_chunks_frame_t *fr =
        (prpl_file_chunks_frame_t *)prpl_rt_alloc(sizeof(prpl_file_chunks_frame_t));
    fr->node = node;
    fr->chunk_bytes = chunk_bytes;
    fr->capacity = chunk_bytes;
    fr->offset = 0;
    fr->carry_len = 0;
    fr->eof_hit = false;
    return pv_stream_new(fr, sizeof(*fr), NULL, pv_file_chunks_step);
}

typedef struct {
    FILE *fp;
    int fd;
    char *buf;
    size_t cap;
    size_t pos;
    size_t len;
    int64_t read_off;
    int64_t line_off;
    int64_t end_off;
    bool bounded;
    bool is_stdin;
    bool use_pread;
    bool eof;
} prpl_uline_reader_t;

static void prpl_uline_close(prpl_uline_reader_t *r);

static void prpl_uline_read_error(prpl_uline_reader_t *r) {
    /* A shard size probe borrows its stream from the registered file node. */
    if (r->buf)
        prpl_uline_close(r);
    prpl_fault(PRPL_CODE_F005, PRPL_MSG_CANNOT_READ_FILE, 0);
}

static inline int64_t prpl_shard_offset(int64_t fsize, int64_t num, int64_t total) {
    if (fsize <= 0 || num <= 0 || total <= 0)
        return 0;
    if (num >= total)
        return fsize;
#if defined(__SIZEOF_INT128__)
    return (int64_t)((__int128)fsize * (__int128)num / (__int128)total);
#else
    uint64_t uf = (uint64_t)fsize;
    uint64_t un = (uint64_t)num;
    uint64_t ut = (uint64_t)total;
    uint64_t q = uf / ut;
    uint64_t r = uf % ut;
    uint64_t rem_term = 0u;
    if (r == 0u) {
        rem_term = 0u;
    } else if (r <= UINT64_MAX / un) {
        rem_term = (r * un) / ut;
    } else {
        uint64_t acc_q = 0u;
        uint64_t acc_r = 0u;
        uint64_t cur_q = 0u;
        uint64_t cur_r = r;
        uint64_t mult = un;
        while (mult > 0u) {
            if (mult & 1u) {
                acc_q += cur_q;
                if (acc_r >= ut - cur_r) {
                    acc_r -= (ut - cur_r);
                    acc_q += 1u;
                } else {
                    acc_r += cur_r;
                }
            }
            mult >>= 1u;
            if (mult > 0u) {
                cur_q <<= 1u;
                if (cur_r >= ut - cur_r) {
                    cur_r -= (ut - cur_r);
                    cur_q += 1u;
                } else {
                    cur_r += cur_r;
                }
            }
        }
        rem_term = acc_q;
    }
    return (int64_t)(q * un + rem_term);
#endif
}

#if defined(__linux__) || defined(__APPLE__) || defined(__unix__)
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
static size_t prpl_uline_pread(prpl_uline_reader_t *r, size_t offset) {
    ssize_t got;
    do {
        got = pread(r->fd, r->buf + offset, r->cap - offset, (off_t)r->read_off);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        prpl_uline_read_error(r);
        return 0;
    }
    return (size_t)got;
}

static void prpl_uline_skip_first_pread(prpl_uline_reader_t *r, int64_t fsize) {
    while (r->read_off < fsize) {
        size_t got = prpl_uline_pread(r, 0);
        if (got == 0)
            break;
        const uint8_t *nl = prpl_memchr_simd((const uint8_t *)r->buf, (size_t)got, '\n');
        if (nl) {
            size_t skip = (size_t)((const char *)nl - r->buf) + 1u;
            r->pos = skip;
            r->len = (size_t)got;
            r->read_off += (int64_t)got;
            r->line_off += (int64_t)skip;
            if (r->bounded && r->line_off >= r->end_off)
                r->eof = true;
            return;
        }
        r->read_off += (int64_t)got;
        r->line_off += (int64_t)got;
        if (r->bounded && r->line_off >= r->end_off)
            break;
    }
    r->eof = true;
}

static int prpl_uline_open_fd(const char *path, int64_t *out_size) {
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return -1;
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        return -1;
    }
    *out_size = (int64_t)st.st_size;
    return fd;
}

static bool prpl_uline_bad_shard(bool bounded, int64_t shard, int64_t total) {
    return bounded && (total <= 0 || shard < 0 || shard >= total);
}

static bool prpl_uline_try_pread(prpl_uline_reader_t *r, const char *path, bool bounded,
                                 int64_t shard, int64_t total) {
    if (prpl_uline_bad_shard(bounded, shard, total)) {
        r->eof = true;
        return true;
    }
    int64_t fsize = 0;
    int fd = prpl_uline_open_fd(path, &fsize);
    if (fd < 0)
        return false;
    r->cap = 131072u;
    r->buf = (char *)malloc(r->cap + 1u);
    if (!r->buf) {
        close(fd);
        return false;
    }
    r->fd = fd;
    r->use_pread = true;
    if (fsize <= 0) {
        r->eof = true;
        return true;
    }
    int64_t start = bounded ? prpl_shard_offset(fsize, shard, total) : 0;
    int64_t end = bounded ? prpl_shard_offset(fsize, shard + 1, total) : fsize;
    r->bounded = bounded && (shard + 1 < total);
    r->end_off = end;
    r->read_off = start;
    r->line_off = start;
#ifdef POSIX_FADV_SEQUENTIAL
    if (start < end)
        (void)posix_fadvise(fd, (off_t)start, (off_t)(end - start), POSIX_FADV_SEQUENTIAL);
#endif
    if (bounded && shard > 0 && start > 0) {
        r->read_off = start - 1;
        r->line_off = start - 1;
        prpl_uline_skip_first_pread(r, fsize);
    }
    return true;
}
#endif

static void prpl_uline_skip_first_fp(prpl_uline_reader_t *r, int64_t start) {
    r->line_off = start - 1;
#if defined(__wasi__) || defined(_WIN32)
    fseek(r->fp, (long)(start - 1), SEEK_SET);
#else
    fseeko(r->fp, (off_t)(start - 1), SEEK_SET);
#endif
    int ch;
    while ((ch = fgetc(r->fp)) != EOF) {
        r->line_off++;
        if (ch == '\n')
            break;
    }
    if (ch == EOF && ferror(r->fp))
        prpl_uline_read_error(r);
    if (ch == EOF || (r->bounded && r->line_off >= r->end_off))
        r->eof = true;
}

static void prpl_uline_seek_shard(prpl_uline_reader_t *r, int64_t shard, int64_t total) {
    if (total <= 0 || shard < 0 || shard >= total) {
        r->eof = true;
        return;
    }
#if defined(__wasi__) || defined(_WIN32)
    if (fseek(r->fp, 0, SEEK_END) != 0)
        return;
    int64_t fsize = (int64_t)ftell(r->fp);
#else
    if (fseeko(r->fp, 0, SEEK_END) != 0)
        return;
    int64_t fsize = (int64_t)ftello(r->fp);
#endif
    if (fsize <= 0) {
        r->eof = true;
        return;
    }
    int64_t start = prpl_shard_offset(fsize, shard, total);
    int64_t end = prpl_shard_offset(fsize, shard + 1, total);
    r->bounded = (shard + 1 < total);
    r->end_off = end;
    r->line_off = start;
#if defined(__wasi__) || defined(_WIN32)
    fseek(r->fp, (long)start, SEEK_SET);
#else
    fseeko(r->fp, (off_t)start, SEEK_SET);
#endif
    if (shard > 0 && start > 0)
        prpl_uline_skip_first_fp(r, start);
}

static int64_t prpl_file_shard_remaining(FILE *fp, int64_t shard, int64_t total) {
    prpl_uline_reader_t reader = {0};
    reader.fp = fp;
    prpl_uline_seek_shard(&reader, shard, total);
    return reader.eof ? 0 : reader.end_off - reader.line_off;
}

static bool prpl_uline_open_common(prpl_uline_reader_t *r, prpl_utext_t path, bool bounded,
                                   int64_t shard, int64_t total) {
    memset(r, 0, sizeof(*r));
    if (!path.ptr)
        return false;
    r->is_stdin = (!bounded && path.len == 1 && path.ptr[0] == '-');
#if defined(__linux__) || defined(__APPLE__) || defined(__unix__)
    if (!r->is_stdin && prpl_uline_try_pread(r, path.ptr, bounded, shard, total))
        return true;
#endif
    r->fp = r->is_stdin ? stdin : fopen(path.ptr, "rb");
    if (!r->fp)
        return false;
    r->cap = 262144u;
    r->buf = (char *)malloc(r->cap + 1u);
    if (!r->buf) {
        if (!r->is_stdin)
            fclose(r->fp);
        r->fp = NULL;
        return false;
    }
    if (bounded)
        prpl_uline_seek_shard(r, shard, total);
    return true;
}

static bool prpl_uline_open(prpl_uline_reader_t *r, prpl_utext_t path) {
    return prpl_uline_open_common(r, path, false, 0, 1);
}

static bool prpl_uline_open_shard(prpl_uline_reader_t *r, prpl_utext_t path, int64_t shard,
                                  int64_t total) {
    return prpl_uline_open_common(r, path, true, shard, total);
}

static bool prpl_uline_refill(prpl_uline_reader_t *r) {
    size_t rem = r->len - r->pos;
    if (rem > 0 && r->pos > 0)
        memmove(r->buf, r->buf + r->pos, rem);
    r->pos = 0;
    r->len = rem;
    if (r->len == r->cap) {
        if (r->cap >= (size_t)PRPL_MAX_RECORD_BYTES)
            return false;
        size_t ncap = r->cap * 2u;
        char *nb = (char *)realloc(r->buf, ncap + 1u);
        if (!nb)
            return false;
        r->buf = nb;
        r->cap = ncap;
    }
#if defined(__linux__) || defined(__APPLE__) || defined(__unix__)
    if (r->use_pread) {
        size_t got = prpl_uline_pread(r, r->len);
        if (got == 0) {
            r->eof = true;
            return true;
        }
        r->len += (size_t)got;
        r->read_off += (int64_t)got;
        return true;
    }
#endif
    size_t got = fread(r->buf + r->len, 1u, r->cap - r->len, r->fp);
    if (ferror(r->fp)) {
        prpl_uline_read_error(r);
        return false;
    }
    r->len += got;
    if (got == 0)
        r->eof = true;
    return true;
}

static bool prpl_uline_next(prpl_uline_reader_t *r, prpl_utext_t *out) {
    if (r->bounded && r->line_off >= r->end_off)
        return false;
    for (;;) {
        if (r->pos < r->len) {
            const uint8_t *nl =
                prpl_memchr_simd((const uint8_t *)(r->buf + r->pos), r->len - r->pos, '\n');
            if (nl) {
                char *start = r->buf + r->pos;
                size_t raw_len = (size_t)((const char *)nl - start) + 1u;
                size_t llen = raw_len - 1u;
                r->pos += raw_len;
                r->line_off += (int64_t)raw_len;
                if (llen > 0 && start[llen - 1u] == '\r')
                    llen--;
                *out = (prpl_utext_t){start, (int64_t)llen};
                return true;
            }
        }
        if (r->eof) {
            if (r->pos >= r->len)
                return false;
            char *start = r->buf + r->pos;
            size_t llen = r->len - r->pos;
            r->pos = r->len;
            r->line_off += (int64_t)llen;
            if (llen > 0 && start[llen - 1u] == '\r')
                llen--;
            *out = (prpl_utext_t){start, (int64_t)llen};
            return true;
        }
        if (!prpl_uline_refill(r))
            return false;
    }
}

static void prpl_uline_close(prpl_uline_reader_t *r) {
#if defined(__linux__) || defined(__APPLE__) || defined(__unix__)
    if (r->use_pread) {
        if (r->fd >= 0)
            close(r->fd);
        r->fd = -1;
        r->use_pread = false;
    }
#endif
    if (r->buf)
        free(r->buf);
    if (r->fp && !r->is_stdin)
        fclose(r->fp);
    r->buf = NULL;
    r->fp = NULL;
}
#else
typedef struct {
    int unused;
} prpl_uline_reader_t;
static bool prpl_uline_open(prpl_uline_reader_t *r, prpl_utext_t path) {
    (void)r;
    (void)path;
    return false;
}
static bool prpl_uline_open_shard(prpl_uline_reader_t *r, prpl_utext_t path, int64_t shard,
                                  int64_t total) {
    (void)r;
    (void)path;
    (void)shard;
    (void)total;
    return false;
}
static bool prpl_uline_next(prpl_uline_reader_t *r, prpl_utext_t *out) {
    (void)r;
    (void)out;
    return false;
}
static void prpl_uline_close(prpl_uline_reader_t *r) { (void)r; }
static prpl_val_t pv_builtin_read_lines(int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    return pv_err("IoError", PRPL_MSG_STREAMING_FILE_IO_UNAVAILABLE_ON_THIS_TARGET);
}
static prpl_val_t pv_builtin_read_chunks(int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    return pv_err("IoError", PRPL_MSG_STREAMING_FILE_IO_UNAVAILABLE_ON_THIS_TARGET);
}
#endif
