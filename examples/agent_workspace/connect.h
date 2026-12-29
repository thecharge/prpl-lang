// Start the operator-selected command inside the PTY's process group.
// Its stdout and stdin carry only protocol frames. The controller owns the PTY.
#ifndef WORKSPACE_CONNECT_H
#define WORKSPACE_CONNECT_H
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

struct permissions {
    const char *resume, *journal, *review;
};

static void peer_process(char **args, int input, int output) {
    int quiet = open("/dev/null", O_WRONLY);
    if (dup2(input, STDIN_FILENO) < 0 || dup2(output, STDOUT_FILENO) < 0 || quiet < 0 ||
        dup2(quiet, STDERR_FILENO) < 0)
        _exit(125);
    close(quiet);
    close(input);
    close(output);
    execvp(args[0], args);
    _exit(errno == ENOENT ? 127 : 126);
}

static int archive_file(const char *path) {
    if (!path)
        return -1;
    int fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    if (fd < 0) {
        dprintf(STDERR_FILENO, "Choose a new journal file\n");
        _exit(125);
    }
    return fd;
}

static int reviewed_file(const char *path) {
    if (!path)
        return -1;
    const char *allowed = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.";
    if (!*path || *path == '.' || strlen(path) > 48 || strspn(path, allowed) != strlen(path))
        _exit(125);
    struct stat info;
    if (lstat(path, &info) || !S_ISREG(info.st_mode) || info.st_nlink != 1)
        _exit(125);
    int fd = open(path, O_RDWR | O_NONBLOCK | O_NOFOLLOW);
    if (fd < 0)
        _exit(125);
    return fd;
}

static void controller(int recv, int send, int archive, int edit, struct permissions caps) {
    char executable[PATH_MAX], input[24], output[24], journal_fd[24], edit_fd[24];
    ssize_t length = readlink("/proc/self/exe", executable, sizeof(executable) - 1);
    if (length <= 0 || (size_t)length == sizeof(executable) - 1)
        _exit(125);
    executable[length] = 0;
    char *file = strrchr(executable, '/');
    if (!file || (size_t)(file - executable) + sizeof("/prpl-chat") > sizeof(executable))
        _exit(125);
    memcpy(file, "/prpl-chat", sizeof("/prpl-chat"));
    snprintf(input, sizeof(input), "%d", recv);
    snprintf(output, sizeof(output), "%d", send);
    snprintf(journal_fd, sizeof(journal_fd), "%d", archive);
    snprintf(edit_fd, sizeof(edit_fd), "%d", edit);
    execl(executable, "prpl-chat", input, output, caps.resume, journal_fd, edit_fd,
          caps.review ? caps.review : "", (char *)NULL);
    _exit(125);
}

static void start_client(char **args, int report, struct permissions caps) {
    int edit = reviewed_file(caps.review);
    int archive = archive_file(caps.journal);
    int send_pipe[2], receive_pipe[2];
    if (pipe(send_pipe) || pipe(receive_pipe))
        _exit(125);
    pid_t pid = fork();
    if (pid < 0)
        _exit(125);
    if (!pid) {
        if (archive >= 0)
            close(archive);
        if (edit >= 0)
            close(edit);
        close(report);
        close(send_pipe[1]);
        close(receive_pipe[0]);
        peer_process(args, send_pipe[0], receive_pipe[1]);
    }
    if (write(report, &pid, sizeof(pid)) != sizeof(pid))
        _exit(125);
    close(report);
    close(send_pipe[0]);
    close(receive_pipe[1]);
    controller(receive_pipe[0], send_pipe[1], archive, edit, caps);
}
#endif
