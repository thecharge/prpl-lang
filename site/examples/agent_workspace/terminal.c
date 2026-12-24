// Unix PTY driver. Only an explicit argv supplied by the user can launch a child.
#define _GNU_SOURCE
#include "connect.h"
#include "pane.h"
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <sys/wait.h>

static volatile sig_atomic_t stopping, resized;
static void handle_signal(int sig) {
    if (sig == SIGWINCH)
        resized = 1;
    else
        stopping = sig;
}

static bool handlers(bool child) {
    const int signals[] = {SIGWINCH, SIGINT, SIGHUP, SIGTERM, SIGQUIT, SIGTSTP, SIGPIPE};
    struct sigaction action = {.sa_handler = child ? SIG_DFL : handle_signal};
    sigemptyset(&action.sa_mask);
    for (size_t i = 0; i < sizeof(signals) / sizeof(*signals); ++i) {
        if (sigaction(signals[i], &action, NULL))
            return false;
    }
    return true;
}

static int read_output(struct pane *p) {
    uint8_t bytes[16384];
    ssize_t n = read(p->master, bytes, sizeof(bytes));
    if (n > 0) {
        ghostty_terminal_vt_write(p->terminal, bytes, (size_t)n);
        return 1;
    }
    if (!n || errno == EIO)
        return 0;
    return errno == EAGAIN || errno == EINTR ? 2 : -1;
}

enum { MAX_PANES = 4 };
struct workspace {
    struct pane tabs[MAX_PANES];
    int total, active, mask, result;
    int64_t next_sample, next_paint;
    bool dirty, sampling;
    bool pasting;
    size_t matched;
};

static int finish(struct pane *p, bool normal);

static int64_t route_key(struct workspace *w, struct pane *p, uint8_t byte) {
    bool literal = w->pasting;
    if (p->chat) {
        const char *marker = literal ? "\033[201~" : "\033[200~";
        w->matched = byte == marker[w->matched] ? w->matched + 1 : byte == 27 ? 1 : 0;
        if (!marker[w->matched]) {
            w->matched = 0;
            w->pasting = !literal;
        }
    }
    return literal ? 0 : pane_action(byte, p->chat);
}

static bool forward(struct workspace *w) {
    uint8_t bytes[4096];
    ssize_t n = read(STDIN_FILENO, bytes, sizeof(bytes));
    if (n < 0 && errno == EINTR)
        return true;
    if (n <= 0)
        return false;
    for (ssize_t i = 0; i < n; ++i) {
        struct pane *p = &w->tabs[w->active];
        int64_t action = route_key(w, p, bytes[i]);
        if (action == 1) {
            stopping = SIGINT;
            return true;
        }
        if (action == 2) {
            w->active = (int)next_pane(w->active, w->total, w->mask);
            w->dirty = true;
        } else if (action == 3) {
            p->help = !p->help;
            w->dirty = true;
        } else if (w->mask & (1 << w->active)) {
            p->pending[p->count++] = bytes[i];
        }
    }
    return true;
}

static bool flush_keys(struct pane *p) {
    ssize_t sent = write(p->master, p->pending + p->off, p->count);
    if (sent < 0)
        return errno == EAGAIN || errno == EINTR;
    p->off += (size_t)sent;
    p->count -= (size_t)sent;
    if (!p->count)
        p->off = 0;
    return true;
}

static bool exited(pid_t pid) {
    siginfo_t info = {0};
    return waitid(P_PID, (id_t)pid, &info, WNOHANG | WNOWAIT | WEXITED) == 0 && info.si_pid == pid;
}

static bool refresh(struct workspace *w) {
    int64_t now = clock_ns();
    if (now < 0)
        return false;
    bool resize = resized != 0;
    bool sample_due = w->sampling && now >= w->next_sample;
    if (resize)
        resized = 0;
    for (int i = 0; i < w->total; ++i) {
        struct pane *p = &w->tabs[i];
        if (!(w->mask & (1 << i)))
            continue;
        if (resize && !p->eof && !resize_display(p))
            return false;
        if (sample_due)
            p->stats = measure(p->measured, &p->stats);
    }
    if (resize || sample_due) {
        w->next_sample = now + 250000000;
        w->dirty = true;
    }
    if (w->dirty && now >= w->next_paint) {
        if (!paint(&w->tabs[w->active]))
            return false;
        w->dirty = false;
        w->next_paint = now + 8000000;
    }
    return true;
}

static void descriptors(struct workspace *w, struct pollfd *fds) {
    bool pending = false;
    for (int i = 0; i < w->total; ++i) {
        struct pane *p = &w->tabs[i];
        bool active = (w->mask & (1 << i)) && !p->eof;
        fds[i] = (struct pollfd){active ? p->master : -1, POLLIN | (p->count ? POLLOUT : 0), 0};
        pending |= active && p->count;
    }
    fds[w->total] = (struct pollfd){pending ? -1 : STDIN_FILENO, POLLIN, 0};
}

static bool pump(struct workspace *w, int i, short events) {
    struct pane *p = &w->tabs[i];
    int state = 0;
    if (events & (POLLIN | POLLHUP | POLLERR)) {
        state = read_output(p);
        if (state < 0)
            return false;
        if (state == 0)
            p->eof = true;
        if (i == w->active)
            w->dirty = true;
    }
    // Drain queued output after exit, even with an inherited slave descriptor.
    if (exited(p->pid) && (state == 0 || --p->drain == 0)) {
        int status = finish(p, true);
        if (!w->result)
            w->result = status;
        w->mask &= ~(1 << i);
        p->closed = true;
        if (i == w->active)
            return paint(p);
        return true;
    }
    return !(events & POLLOUT) || p->eof || flush_keys(p);
}

static bool drive(struct workspace *w) {
    struct pollfd fds[MAX_PANES + 1];
    while (!stopping && w->mask) {
        if (!refresh(w))
            return false;
        descriptors(w, fds);
        int ready = poll(fds, (nfds_t)w->total + 1, w->dirty ? 8 : 100);
        if (ready < 0) {
            if (errno == EINTR)
                continue;
            return false;
        }
        for (int i = 0; i < w->total; ++i) {
            if ((w->mask & (1 << i)) && !pump(w, i, fds[i].revents))
                return false;
        }
        if (w->mask && fds[w->total].revents && !forward(w))
            return false;
    }
    return !stopping;
}

static int finish(struct pane *p, bool normal) {
    int status;
    close(p->master);
    // Keep the leader unreaped until its process group can no longer outlive the pane.
    if (!normal)
        kill(-p->pid, SIGTERM);
    for (int i = 0; i < 30 && !exited(p->pid); ++i)
        usleep(10000);
    kill(-p->pid, SIGKILL);
    if (!exited(p->pid))
        kill(p->pid, SIGKILL);
    while (waitpid(p->pid, &status, 0) < 0) {
        if (errno != EINTR)
            return 125;
    }
    if (stopping)
        return 128 + stopping;
    if (!normal)
        return 125;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}

static void hold_result(struct pane *p, int status) {
    printf("\033[?25l\033[%d;1H\033[2KExit %d  Enter to close", p->size.ws_row + 3, status);
    fflush(stdout);
    while (!stopping) {
        struct pollfd input = {STDIN_FILENO, POLLIN, 0};
        if (poll(&input, 1, 150) <= 0)
            continue;
        char ch;
        if (read(STDIN_FILENO, &ch, 1) != 1 || ch == '\r' || ch == '\n' || ch == 3 || stop_key(ch))
            break;
    }
}

static bool launch_process(struct workspace *w, int i, const struct termios *original,
                           const char *resume, int report[2]) {
    struct pane *p = &w->tabs[i];
    struct termios modes = *original;
    if (resume) {
        cfmakeraw(&modes);
        modes.c_oflag |= OPOST | ONLCR;
    }
    p->pid = forkpty(&p->master, NULL, &modes, &p->size);
    if (p->pid < 0)
        return false;
    if (!p->pid) {
        for (int j = 0; j < i; ++j)
            close(w->tabs[j].master);
        if (!handlers(true))
            _exit(125);
        if (p->directory && chdir(p->directory))
            _exit(125);
        if (resume) {
            close(report[0]);
            p->caps.resume = i == 0 ? resume : "";
            start_client(p->args, report[1], p->caps);
        }
        execvp(p->args[0], p->args);
        _exit(errno == ENOENT ? 127 : 126);
    }
    w->mask |= 1 << i;
    return fcntl(p->master, F_SETFL, O_NONBLOCK) == 0;
}

static bool launch(struct workspace *w, int i, const struct termios *original, const char *resume) {
    struct pane *p = &w->tabs[i];
    p->drain = 64;
    p->number = i + 1;
    p->total = w->total;
    p->chat = resume != NULL;
    p->sampling = w->sampling;
    if (!open_display(p)) {
        fputs("Cannot open the pane. Use at least 24 columns and five rows.\n", stderr);
        return false;
    }
    int report[2] = {-1, -1};
    if (resume && pipe(report))
        return false;
    bool ok = launch_process(w, i, original, resume, report);
    p->measured = p->pid;
    if (resume) {
        close(report[1]);
        if (ok)
            ok = read(report[0], &p->measured, sizeof(pid_t)) == sizeof(pid_t);
        close(report[0]);
    }
    return ok;
}

static int restore_terminal(const struct termios *original, bool normal, int status);

static int run(struct workspace *w, bool hold, const char *resume) {
    struct termios original, raw;
    if (tcgetattr(STDIN_FILENO, &original) || !handlers(false))
        return 125;
    for (int i = 0; i < w->total; ++i) {
        if (!launch(w, i, &original, resume))
            return 125;
    }
    raw = original;
    cfmakeraw(&raw);
    if (tcsetattr(STDIN_FILENO, TCSANOW, &raw))
        return 125;
    fputs("\033[?1049h\033[2J", stdout);
    if (resume)
        fputs("\033[?2004h", stdout);
    bool normal = drive(w);
    if (hold && normal && !stopping)
        hold_result(&w->tabs[w->active], w->result);
    if (resume)
        fputs("\033[?2004l", stdout);
    fputs("\033[0m\033[?25h\033[?1049l", stdout);
    fflush(stdout);
    return restore_terminal(&original, normal, w->result);
}

static int restore_terminal(const struct termios *original, bool normal, int status) {
    int rc;
    do {
        rc = tcsetattr(STDIN_FILENO, TCSANOW, original);
    } while (rc && errno == EINTR);
    if (stopping)
        return 128 + stopping;
    return normal && !rc ? status : 125;
}

static int sessions(char **args, bool hold, struct permissions caps, bool replay, bool sampling) {
    const char *resume = caps.resume;
    struct workspace w = {.total = 1, .dirty = true, .sampling = sampling};
    w.tabs[0].args = args;
    w.tabs[0].caps = caps;
    w.tabs[0].replay = replay;
    for (int i = 0; resume && args[i]; ++i) {
        if (strcmp(args[i], ":::"))
            continue;
        if (!i || !args[i + 1] || !args[i + 2] || w.total == MAX_PANES)
            return 125;
        args[i] = NULL;
        w.tabs[w.total].directory = args[i + 1];
        w.tabs[w.total].args = args + i + 2;
        w.tabs[w.total].replay = replay;
        ++w.total;
        i += 2;
    }
    int status = run(&w, hold, resume);
    for (int i = 0; i < w.total; ++i) {
        struct pane *p = &w.tabs[i];
        if (w.mask & (1 << i))
            finish(p, false);
        if (p->formatter)
            ghostty_formatter_free(p->formatter);
        if (p->terminal)
            ghostty_terminal_free(p->terminal);
    }
    fprintf(stderr, "PRPL workspace exit %d\n", status);
    return status;
}

static int flags(int argc, char **argv, int first, struct permissions *caps) {
    caps->resume = "";
    while (argc > first && strcmp(argv[first - 1], "--")) {
        const char *option = argv[first - 1];
        if (!*argv[first])
            return argc;
        if (!strcmp(option, "--resume") && !*caps->resume)
            caps->resume = argv[first];
        else if (!strcmp(option, "--journal") && !caps->journal)
            caps->journal = argv[first];
        else if (!strcmp(option, "--review") && !caps->review)
            caps->review = argv[first];
        else
            return argc;
        first += 2;
    }
    return first;
}

static int options(int argc, char **argv, bool sampling) {
    bool hold = argc > 1 && !strcmp(argv[1], "--hold");
    int first = hold ? 3 : 2;
    bool replay = argc >= first && !strcmp(argv[first - 1], "--replay");
    struct permissions caps = {0};
    if (replay || (argc >= first && !strcmp(argv[first - 1], "--acp")))
        first = flags(argc, argv, first + 1, &caps);
    if (argc <= first || strcmp(argv[first - 1], "--") || !isatty(STDIN_FILENO) ||
        !isatty(STDOUT_FILENO)) {
        fputs("In a terminal run prpl-workspace [--hold] [--acp|--replay [--resume ID] "
              "[--journal FILE] [--review FILE]] -- PROGRAM [ARG ...] [::: DIR PROGRAM ...]\n",
              stderr);
        return 125;
    }
    return sessions(argv + first, hold, caps, replay, sampling);
}

int main(int argc, char **argv) {
    if (strcmp(ghostty_version(), GHOSTTY_VT_VERSION)) {
        fprintf(stderr, "Expected libghostty-vt %s, loaded %s\n", GHOSTTY_VT_VERSION,
                ghostty_version());
        return 125;
    }
    if (argc == 2 && !strcmp(argv[1], "--version")) {
        printf("PRPL workspace / libghostty-vt %s\n", ghostty_version());
        return 0;
    }
    if (argc > 1 && !strcmp(argv[1], "--no-sample"))
        return options(argc - 1, argv + 1, false);
    return options(argc, argv, true);
}
