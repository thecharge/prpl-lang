// An opt-in private transcript. Offline reading never launches the peer.
#ifndef WORKSPACE_JOURNAL_H
#define WORKSPACE_JOURNAL_H
#include <fcntl.h>
#include <sys/stat.h>

static bool save_chunk(int fd, const char *role, const char *body) {
    if (!*body && strcmp(role, "finish"))
        return true;
    prpl_val_t args[] = {pv_text(role), pv_text(body)};
    const char *line = pv_to_str(prpl_fn_journal_entry(NULL, 2, args));
    if (strpbrk(line, "\n\r") || dprintf(fd, "%s\n", line) < 0)
        return false;
    return strcmp(role, "finish") || !fdatasync(fd);
}

static bool journal_event(struct connection *c, prpl_val_t event, const char *line) {
    if (c->journal < 0)
        return true;
    const char *kind = pv_to_str(pv_rec_get_field(event, "kind"));
    const char *next = pv_to_str(pv_rec_get_field(event, "phase"));
    if (!strcmp(c->phase, "ready") && !strcmp(next, "stream"))
        return save_chunk(c->journal, "user", line);
    if (!strcmp(kind, "assistant") || !strcmp(kind, "user"))
        return save_chunk(c->journal, kind, pv_to_str(pv_rec_get_field(event, "output")));
    if (!strcmp(kind, "finished"))
        return save_chunk(c->journal, "finish", "");
    return true;
}

static bool print_entry(const char *line, bool redact) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {pv_text(line), pv_bool(redact)};
    const char *body = pv_to_str(prpl_fn_history_line(NULL, 2, args));
    bool ok = *body != 0;
    if (redact && ok)
        puts(body);
    else if (ok)
        visible(body);
    prpl_arena_rewind(mark);
    return ok;
}

static int read_history(const char *path, bool redact) {
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    struct stat info;
    if (fd < 0 || fstat(fd, &info) || !S_ISREG(info.st_mode))
        return 125;
    FILE *source = fdopen(fd, "r");
    if (!source)
        return 125;
    if (!redact)
        puts("Read-only transcript   No agent connected");
    static char line[2 * 1024 * 1024];
    int status = 0;
    while (fgets(line, sizeof(line), source)) {
        char *end = strchr(line, '\n');
        if (!end) {
            if (!feof(source))
                status = 3;
            else
                fputs("Skipped incomplete final record\n", stderr);
            break;
        }
        *end = 0;
        if (!pv_utf8_valid_bytes((const uint8_t *)line, (size_t)(end - line)) ||
            !print_entry(line, redact)) {
            status = 3;
            break;
        }
    }
    if (ferror(source) || fflush(stdout))
        status = 125;
    fclose(source);
    return status;
}
#endif
