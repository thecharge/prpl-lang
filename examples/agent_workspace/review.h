// One operator-selected existing file per controller. The peer never chooses a host path.
#ifndef WORKSPACE_REVIEW_H
#define WORKSPACE_REVIEW_H
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/random.h>
struct change {
    char before[257], after[257], session[1025], ticket[17];
    int64_t request, turn;
};
struct review {
    int fd;
    const char *path;
    struct change proposal, accepted;
};

static bool current_base(struct review *r, const char *expected) {
    struct stat target, path;
    if (fstat(r->fd, &target) || lstat(r->path, &path) || !S_ISREG(target.st_mode) ||
        target.st_nlink != 1 || target.st_dev != path.st_dev || target.st_ino != path.st_ino)
        return false;
    char actual[258];
    ssize_t n = pread(r->fd, actual, sizeof(actual), 0);
    return n >= 0 && (size_t)n == strlen(expected) && !memcmp(actual, expected, (size_t)n);
}

static bool replace_body(int fd, const char *body) {
    size_t n = strlen(body);
    return pwrite(fd, body, n, 0) == (ssize_t)n && !ftruncate(fd, (off_t)n) && !fdatasync(fd);
}

static bool replace_checked(struct review *r, const char *before, const char *after) {
    if (flock(r->fd, LOCK_EX | LOCK_NB))
        return false;
    bool ok = current_base(r, before);
    if (ok && !replace_body(r->fd, after)) {
        if (!replace_body(r->fd, before))
            puts("Write failed. Check the original file before continuing.");
        ok = false;
    }
    flock(r->fd, LOCK_UN);
    return ok;
}

static bool fits_preview(const char *text) {
    int rows = 1, cols = 0;
    for (const unsigned char *p = (const unsigned char *)text; *p; ++p) {
        if (*p == '\n') {
            if (++rows > 5)
                return false;
            cols = 0;
        } else if (*p < 32 || *p > 126 || ++cols > 60)
            return false;
    }
    return true;
}

static bool review_size(void) {
    struct winsize size;
    return !ioctl(STDIN_FILENO, TIOCGWINSZ, &size) && size.ws_row >= 20 && size.ws_col >= 76;
}

static void show_edit(struct review *r) {
    struct change *p = &r->proposal;
    printf("\nReview %s   request %lld\n", r->path, (long long)p->request);
    printf("Before (%zu bytes)\n%s<end>\nAfter (%zu bytes)\n%s<end>\n", strlen(p->before),
           p->before, strlen(p->after), p->after);
    printf("/approve %s   or   /deny\n", p->ticket);
    fflush(stdout);
}

static bool offer(struct connection *c, prpl_val_t event) {
    struct review *r = c->review;
    if (r->fd < 0 || r->proposal.ticket[0] || !review_size())
        return false;
    struct change p = {.request = pv_rec_get_field(event, "count").as.i, .turn = c->seq};
    if (strcmp(r->path, pv_to_str(pv_rec_get_field(event, "path"))) ||
        !field(p.before, sizeof(p.before), event, "base") ||
        !field(p.after, sizeof(p.after), event, "proposed"))
        return false;
    if (!fits_preview(p.before) || !fits_preview(p.after) || !strcmp(p.before, p.after) ||
        !current_base(r, p.before))
        return false;
    unsigned int nonce;
    if (getrandom(&nonce, sizeof(nonce), 0) != sizeof(nonce))
        return false;
    snprintf(p.ticket, sizeof(p.ticket), "%08x", nonce);
    snprintf(p.session, sizeof(p.session), "%s", c->session);
    r->proposal = p;
    show_edit(r);
    return true;
}

static int decide(struct connection *c, const char *line) {
    struct review *r = c->review;
    struct change *p = &r->proposal;
    if (!p->ticket[0]) {
        puts("No pending review");
        return -1;
    }
    prpl_val_t args[] = {pv_text(line),       pv_text(p->ticket), pv_text(c->session),
                         pv_text(p->session), pv_int(c->seq),     pv_int(p->turn)};
    const char *decision = pv_to_str(prpl_fn_edit_decision(NULL, 6, args));
    bool apply = !strcmp(decision, "apply") && review_size() && !strcmp(c->phase, "stream");
    bool accepted = apply && replace_checked(r, p->before, p->after);
    if (accepted)
        r->accepted = *p;
    puts(accepted ? "Edit applied" : apply ? "Edit refused. Check the base file" : "Edit denied");
    prpl_val_t reply[] = {pv_int(p->request), pv_bool(accepted)};
    memset(p, 0, sizeof(*p));
    return send_line(c->send, pv_to_str(prpl_fn_edit_reply(NULL, 2, reply))) ? -1 : 125;
}

static void undo_edit(struct connection *c) {
    struct review *r = c->review;
    struct change *p = &r->accepted;
    if (!strcmp(c->phase, "ready") && p->ticket[0] && !strcmp(p->session, c->session) &&
        replace_checked(r, p->after, p->before)) {
        memset(p, 0, sizeof(*p));
        puts("Edit undone");
    } else
        puts("Undo refused");
    fputs("You > ", stdout);
}

static int review_command(struct connection *c, const char *line) {
    prpl_arena_mark_t mark = prpl_arena_save();
    int status = -1;
    if (!strcmp(line, "/undo"))
        undo_edit(c);
    else if (!strcmp(line, "/review") && c->review->proposal.ticket[0])
        show_edit(c->review);
    else
        status = decide(c, line);
    fflush(stdout);
    prpl_arena_rewind(mark);
    return status;
}
#endif
