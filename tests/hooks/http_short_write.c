// Force partial writes on the real loopback socket even on hosts with large TCP windows.
#include <assert.h>
#include <sys/socket.h>

ssize_t __real_sendmsg(int, const struct msghdr *, int);
ssize_t __wrap_sendmsg(int fd, const struct msghdr *msg, int flags) {
    if (msg->msg_iovlen == 2 && msg->msg_iov[1].iov_len > 65536) {
        int bytes = 4096;
        assert(setsockopt(fd, SOL_SOCKET, SO_SNDBUF, &bytes, sizeof(bytes)) == 0);
    }
    ssize_t sent = __real_sendmsg(fd, msg, flags);
    if (msg->msg_iovlen == 2 && msg->msg_iov[1].iov_len > 65536)
        assert(sent < (ssize_t)msg->msg_iov[1].iov_len);
    return sent;
}
