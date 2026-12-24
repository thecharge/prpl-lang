#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

// CBMC 5 lacks these libc bodies. Model delimiter and byte searches exactly
// for this request. The only header name is the literal mixed-case "Host".
static char *crlf(const char *p, const char *needle) {
    assert(needle[0] == '\r' && needle[1] == '\n' && needle[2] == 0);
    for (; *p; ++p)
        if (p[0] == '\r' && p[1] == '\n')
            return (char *)p;
    return NULL;
}
static void *find_byte(const char *p, int value, size_t n) {
    for (size_t i = 0; i < n; ++i)
        if (p[i] == value)
            return (void *)(p + i);
    return NULL;
}
static int host_cmp(const char *p, const char *q, size_t n) {
    assert(n == 4 && !memcmp(p, "Host", 4) && !memcmp(q, "Host", 4));
    return 0;
}
#define strstr crlf
#define memchr find_byte
#define strncasecmp host_cmp
#include "../../crates/prpl-backend-c11/c_src/http_authority.c"
#include "../../crates/prpl-backend-c11/c_src/http_fixed.c"

// All four-byte route suffixes in one canonical HTTP frame.
extern char nondet_char(void);
int main(void) {
    char frame[] = "GET /ping HTTP/1.1\r\nHost: local\r\n\r\n";
    bool valid = true;
    for (int i = 5; i <= 8; ++i) {
        frame[i] = nondet_char();
        unsigned char byte = (unsigned char)frame[i];
        valid = valid && byte >= 33 && byte <= 126;
    }
    const fx_config cfg = {.path = "/ping", .path_len = 5};
    bool closing = false;
    bool hit = frame[5] == 'p' && frame[6] == 'i' && frame[7] == 'n' && frame[8] == 'g';
    int status = fx_parse(frame, frame + sizeof(frame) - 5, &cfg, &closing);
    assert(status == (!valid ? 400 : hit ? 200 : 404));
    assert(!closing);
}
