// Interrupt each receive once. One successful read takes the head and the first body byte.
#define main prpl_program_main
#include "auth.c"
#undef main
#include <assert.h>

ssize_t __real_recv(int, void *, size_t, int);
static volatile unsigned attempts;
static bool interrupt_read(int flags) {
    assert(!(flags & MSG_PEEK));
    if (++attempts % 2) {
        errno = EINTR;
        return true;
    }
    return false;
}

ssize_t __wrap_recv(int fd, void *bytes, size_t count, int flags) {
    return interrupt_read(flags) ? -1 : __real_recv(fd, bytes, count, flags);
}

#ifdef __GLIBC__
// Fortified reads of the fixed header array may use this entry point.
ssize_t __real___recv_chk(int, void *, size_t, size_t, int);
ssize_t __wrap___recv_chk(int fd, void *bytes, size_t count, size_t capacity, int flags) {
    return interrupt_read(flags) ? -1 : __real___recv_chk(fd, bytes, count, capacity, flags);
}
#endif

int main(void) {
    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    const char request[] = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\n\r\n7";
    assert(write(pair[0], request, sizeof(request) - 1) == sizeof(request) - 1);
    prpl_http_input input = {0};
    prpl_http_limits limits = {.body = 64};
    assert(prpl_http_head_step(pair[1], &input, &limits) == 0 && input.body == 1);
    assert(attempts == 2 && input.size == input.header + 1 && input.bytes[input.header] == '7');
    assert(write(pair[0], "8", 1) == 1);
    assert(shutdown(pair[0], SHUT_WR) == 0);
    unsigned char window[1];
    prpl_json_stream stream = {
        .fd = pair[1], .window = window, .chunk = 1, .unread = 1, .deadline = input.deadline};
    assert(http_peek(&stream) == '8' && !stream.error);
    assert(!prpl_http_consume(pair[1], (char *)window, 1, input.deadline));
    assert(attempts == 6);
    close(pair[0]);
    close(pair[1]);
}
