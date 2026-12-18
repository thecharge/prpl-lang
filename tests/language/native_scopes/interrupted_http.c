// Interrupt each real socket operation once, including MSG_PEEK and the JSON refill.
#define main prpl_program_main
#include "auth.c"
#undef main
#include <assert.h>

ssize_t __real_recv(int, void *, size_t, int);
static unsigned attempts;
ssize_t __wrap_recv(int fd, void *bytes, size_t count, int flags) {
    if (++attempts % 2) {
        errno = EINTR;
        return -1;
    }
    return __real_recv(fd, bytes, count, flags);
}

int main(void) {
    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    const char request[] = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\n\r\n7";
    assert(write(pair[0], request, sizeof(request) - 1) == sizeof(request) - 1);
    assert(shutdown(pair[0], SHUT_WR) == 0);
    prpl_http_input input = {0};
    prpl_http_limits limits = {.body = 64};
    assert(prpl_http_head(pair[1], &input, &limits) == 0 && input.body == 1);
    unsigned char window[1];
    prpl_json_stream stream = {.fd = pair[1], .window = window, .chunk = 1, .unread = 1};
    assert(http_peek(&stream) == '7' && !stream.error);
    assert(!prpl_http_consume(pair[1], (char *)window, 1));
    assert(attempts == 8);
    close(pair[0]);
    close(pair[1]);
}
