/* Client only. Use one host reading before the first lookup. Never adjust a system clock. */
typedef struct {
    int64_t epoch_ns, offset_us, delay_us, uncertainty_us;
    int attempts, stratum;
    const char *reason;
} pv_clock_sample_t;

#if defined(PRPL_NTP_HOST) && PRPL_NTP_NET && (defined(__unix__) || defined(__APPLE__)) &&         \
    !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_NTP_SUPPORTED 1
#include <arpa/inet.h>
#include <fcntl.h>
#include <poll.h>

static uint64_t pv_ntp_stamp(int64_t ns) {
    uint64_t seconds = (uint64_t)ns / 1000000000 + 2208988800u;
    return (seconds << 32) | ((((uint64_t)ns % 1000000000) << 32) / 1000000000);
}

static uint64_t pv_ntp_read(const unsigned char *p, int n) {
    uint64_t value = 0;
    for (int i = 0; i < n; ++i)
        value = (value << 8) | p[i];
    return value;
}

/* Signed modular differences, keeping the seconds and fractions separate across the era wrap. */
static int64_t pv_ntp_delta(uint64_t a, uint64_t b) {
    uint64_t diff = a - b;
    int negative = (int)(diff >> 63);
    if (negative)
        diff = 0 - diff;
    uint64_t frac = ((diff & UINT32_MAX) * 1000000 + UINT64_C(2147483648)) >> 32;
    int64_t us = (int64_t)((diff >> 32) * 1000000 + frac);
    return negative ? -us : us;
}

static const char *pv_ntp_header(const unsigned char *p, size_t n, uint64_t sent,
                                 int64_t *distance) {
    if (n != 48 || (p[0] & 63) != 0x24 || pv_ntp_read(p + 24, 8) != sent)
        return PRPL_MSG_CLOCK_MISMATCH;
    if ((p[0] >> 6) == 3 || p[1] < 1 || p[1] > 15)
        return PRPL_MSG_CLOCK_QUALITY;
    uint64_t ref = pv_ntp_read(p + 16, 8), rx = pv_ntp_read(p + 32, 8), tx = pv_ntp_read(p + 40, 8);
    int64_t age = pv_ntp_delta(tx, ref);
    if (!ref || !rx || !tx || age < 0 || age > 86400000000LL)
        return PRPL_MSG_CLOCK_STALE;
    uint64_t root = pv_ntp_read(p + 4, 4);
    int64_t scaled = (int64_t)((root > INT32_MAX ? 0 : root) + 2 * pv_ntp_read(p + 8, 4));
    if (scaled > 32 * 65536)
        return PRPL_MSG_CLOCK_QUALITY;
    *distance = (scaled * 1000000 + 131071) / 131072;
    return NULL;
}

static const char *pv_ntp_response(pv_clock_sample_t *sample, const unsigned char *p, size_t n,
                                   int64_t sent_ns, int64_t now) {
    uint64_t sent = pv_ntp_stamp(sent_ns), arrival = pv_ntp_stamp(now);
    int64_t distance = 0;
    const char *error = pv_ntp_header(p, n, sent, &distance);
    if (error)
        return error;
    uint64_t rx = pv_ntp_read(p + 32, 8), tx = pv_ntp_read(p + 40, 8);
    int64_t outward = pv_ntp_delta(rx, sent), inward = pv_ntp_delta(tx, arrival);
    int64_t processing = pv_ntp_delta(tx, rx), delay = pv_ntp_delta(arrival, sent) - processing;
    if (now < sent_ns || processing < 0 || delay < -1 || llabs(outward) > 86400000000LL ||
        llabs(inward) > 86400000000LL)
        return PRPL_MSG_CLOCK_STALE;
    int64_t offset = (outward + inward) / 2;
    if (offset > 0 && now > INT64_MAX - offset * 1000)
        return PRPL_MSG_CLOCK_STALE;
    sample->epoch_ns = now + offset * 1000;
    sample->stratum = p[1];
    sample->offset_us = offset;
    sample->delay_us = delay < 0 ? 0 : delay;
    sample->uncertainty_us = (sample->delay_us + 1) / 2 + distance + 1;
    return NULL;
}

typedef struct {
    struct sockaddr_storage address;
    socklen_t len;
} pv_ntp_address_t;

static int pv_ntp_numeric(pv_ntp_address_t *dest) {
    struct sockaddr_in ipv4 = {0};
    struct sockaddr_in6 ipv6 = {0};
    if (inet_pton(AF_INET, PRPL_NTP_HOST, &ipv4.sin_addr) == 1) {
        ipv4.sin_family = AF_INET;
        ipv4.sin_port = htons(PRPL_NTP_PORT);
        dest->len = sizeof(ipv4);
        memcpy(&dest->address, &ipv4, sizeof(ipv4));
        return 1;
    }
    if (inet_pton(AF_INET6, PRPL_NTP_HOST, &ipv6.sin6_addr) == 1) {
        ipv6.sin6_family = AF_INET6;
        ipv6.sin6_port = htons(PRPL_NTP_PORT);
        dest->len = sizeof(ipv6);
        memcpy(&dest->address, &ipv6, sizeof(ipv6));
        return 1;
    }
    return 0;
}

/* One detached platform lookup at most. A timed-out worker owns no caller memory. */
enum { PV_DNS_IDLE, PV_DNS_PENDING, PV_DNS_DONE, PV_DNS_EXPIRED };
static atomic_int pv_dns_state = PV_DNS_IDLE;
static pv_ntp_address_t pv_dns_result;
static void *pv_ntp_lookup(void *unused) {
    (void)unused;
    struct addrinfo hints = {0}, *result = NULL;
    hints.ai_socktype = SOCK_DGRAM;
    hints.ai_family = AF_UNSPEC;
    char service[8];
    snprintf(service, sizeof(service), "%d", PRPL_NTP_PORT);
    pv_dns_result.len = 0;
    if (getaddrinfo(PRPL_NTP_HOST, service, &hints, &result) == 0 && result) {
        if (result->ai_addrlen <= sizeof(pv_dns_result.address)) {
            memcpy(&pv_dns_result.address, result->ai_addr, result->ai_addrlen);
            pv_dns_result.len = result->ai_addrlen;
        }
        freeaddrinfo(result);
    }
    int expected = PV_DNS_PENDING;
    if (!atomic_compare_exchange_strong(&pv_dns_state, &expected, PV_DNS_DONE))
        atomic_store(&pv_dns_state, PV_DNS_IDLE);
    return NULL;
}

static const char *pv_ntp_address(pv_ntp_address_t *dest, int64_t end) {
    if (pv_ntp_numeric(dest))
        return NULL;
    int expected = PV_DNS_IDLE;
    if (!atomic_compare_exchange_strong(&pv_dns_state, &expected, PV_DNS_PENDING))
        return PRPL_MSG_CLOCK_RESOLUTION;
    pthread_t resolver;
    if (pthread_create(&resolver, NULL, pv_ntp_lookup, NULL) != 0) {
        atomic_store(&pv_dns_state, PV_DNS_IDLE);
        return PRPL_MSG_CLOCK_RESOLUTION;
    }
    pthread_detach(resolver);
    while (atomic_load(&pv_dns_state) != PV_DNS_DONE) {
        if (pv_monotonic_now_ns() >= end) {
            expected = PV_DNS_PENDING;
            if (atomic_compare_exchange_strong(&pv_dns_state, &expected, PV_DNS_EXPIRED))
                return PRPL_MSG_CLOCK_TIMEOUT;
            break;
        }
        struct timespec pause = {0, 500000};
        nanosleep(&pause, NULL);
    }
    *dest = pv_dns_result;
    atomic_store(&pv_dns_state, PV_DNS_IDLE);
    return dest->len ? NULL : PRPL_MSG_CLOCK_RESOLUTION;
}

static const char *pv_ntp_exchange(pv_clock_sample_t *sample, int fd, int64_t end) {
    unsigned char request[48] = {0x23}, reply[49];
    int64_t sent = pv_utc_now_ns();
    uint64_t timestamp = pv_ntp_stamp(sent);
    for (int i = 0; i < 8; ++i)
        request[47 - i] = (unsigned char)(timestamp >> (8 * i));
    if (send(fd, request, sizeof(request), 0) != 48)
        return PRPL_MSG_CLOCK_IO;
    const char *error = PRPL_MSG_CLOCK_TIMEOUT;
    for (;;) {
        int64_t remaining = end - pv_monotonic_now_ns();
        if (remaining <= 0)
            return error;
        struct pollfd item = {fd, POLLIN, 0};
        int ready = poll(&item, 1, (int)((remaining + 999999) / 1000000));
        if (ready < 0 && errno == EINTR)
            continue;
        if (!ready)
            return error;
        if (ready < 0)
            return PRPL_MSG_CLOCK_IO;
        ssize_t size = recv(fd, reply, sizeof(reply), 0);
        int64_t now = pv_utc_now_ns();
        if (size < 0)
            return PRPL_MSG_CLOCK_IO;
        if (pv_monotonic_now_ns() > end)
            return error;
        error = pv_ntp_response(sample, reply, (size_t)size, sent, now);
        if (!error)
            return NULL;
    }
}

static const char *pv_ntp_query(pv_clock_sample_t *sample) {
    int64_t end = pv_monotonic_now_ns() + PRPL_NTP_DEADLINE_MS * 1000000LL;
    pv_ntp_address_t dest = {0};
    const char *error = pv_ntp_address(&dest, end);
    if (error)
        return error;
    int fd = socket(dest.address.ss_family, SOCK_DGRAM, 0);
    if (fd < 0)
        return PRPL_MSG_CLOCK_IO;
    error = PRPL_MSG_CLOCK_IO;
    if (fcntl(fd, F_SETFL, O_NONBLOCK) == 0 &&
        connect(fd, (struct sockaddr *)&dest.address, dest.len) == 0) {
        error = PRPL_MSG_CLOCK_TIMEOUT;
        for (int left = PRPL_NTP_RETRIES + 1; left > 0; --left) {
            int64_t now = pv_monotonic_now_ns();
            if (now >= end)
                break;
            sample->attempts++;
            error = pv_ntp_exchange(sample, fd, now + (end - now) / left);
            if (!error)
                break;
        }
    }
    close(fd);
    return error;
}
#endif
