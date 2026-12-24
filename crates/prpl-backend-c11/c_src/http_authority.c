// Host syntax for the origin-form listener and the fixed-response subset.
// Validate the original bytes. No name lookup or percent decoding is needed.
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <arpa/inet.h>

static bool prpl_host_hex(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static bool prpl_host_char(char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
           (c && strchr("-._~!$&'()*+;=", c));
}

static bool prpl_host_name(const char *p, const char *end) {
    if (p == end)
        return false;
    for (; p < end; ++p) {
        if (*p == '%' && end - p >= 3 && prpl_host_hex(p[1]) && prpl_host_hex(p[2]))
            p += 2;
        else if (!prpl_host_char(*p))
            return false;
    }
    return true;
}

static bool prpl_host_future(const char *p, const char *end) {
    const char *digits = p;
    while (p < end && prpl_host_hex(*p))
        ++p;
    if (p == digits || end - p < 2 || *p++ != '.')
        return false;
    for (; p < end; ++p)
        if (*p != ':' && !prpl_host_char(*p))
            return false;
    return true;
}

static bool prpl_host_literal(const char *p, const char *end) {
    if (p < end && (*p == 'v' || *p == 'V'))
        return prpl_host_future(p + 1, end);
    char text[INET6_ADDRSTRLEN];
    struct in6_addr address;
    size_t n = (size_t)(end - p);
    if (!n || n >= sizeof(text))
        return false;
    memcpy(text, p, n);
    text[n] = 0;
    return inet_pton(AF_INET6, text, &address) == 1;
}

static bool prpl_host_port(const char *p, const char *end) {
    if (p < end && *p++ != ':')
        return false;
    for (; p < end; ++p)
        if (*p < '0' || *p > '9')
            return false;
    return true;
}

static bool prpl_http_host(const char *p, const char *end) {
    while (p < end && (*p == ' ' || *p == '\t'))
        ++p;
    while (p < end && (end[-1] == ' ' || end[-1] == '\t'))
        --end;
    if (p == end)
        return false;
    if (*p == '[') {
        const char *close = memchr(p, ']', (size_t)(end - p));
        if (!close || !prpl_host_literal(p + 1, close))
            return false;
        p = close + 1;
    } else {
        const char *port = memchr(p, ':', (size_t)(end - p));
        if (!prpl_host_name(p, port ? port : end))
            return false;
        p = port ? port : end;
    }
    return prpl_host_port(p, end);
}
#endif
