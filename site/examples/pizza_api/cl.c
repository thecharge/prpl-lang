#include <arpa/inet.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
static double now() {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e6 + t.tv_nsec / 1e3;
}
static int con(int p) {
    int s = socket(AF_INET, SOCK_STREAM, 0), o = 1;
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_port = htons(p);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(s, (void *)&a, sizeof a)) {
        perror("connect");
        exit(1);
    }
    setsockopt(s, 6, TCP_NODELAY, &o, 4);
    return s;
}
static int ask(int s, const char *r, int n, char *b) {
    if (write(s, r, n) != n)
        return -1;
    int k = 0;
    while (1) {
        int g = read(s, b + k, 8000 - k);
        if (g <= 0)
            return -1;
        k += g;
        b[k] = 0;
        char *e = strstr(b, "\r\n\r\n");
        if (e) {
            char *c = strcasestr(b, "content-length:");
            int l = c ? atoi(c + 15) : 0;
            if (k >= (e - b) + 4 + l)
                return atoi(b + 9);
        }
    }
}
static int cmp(const void *a, const void *b) {
    double x = *(double *)a - *(double *)b;
    return x < 0 ? -1 : x > 0;
}
#define B "Content-Type: application/json\r\n"
#define A "Authorization: Bearer hungry\r\n"
#define H "Host: localhost\r\n"
static const char *R[] = {"GET /piza HTTP/1.1\r\n" H "\r\n", "GET /pizza HTTP/1.1\r\n" H "\r\n",
                          "GET /pizza HTTP/1.1\r\n" H A "\r\n",
                          "POST /pizza HTTP/1.1\r\n" H A B
                          "Content-Length: 35\r\n\r\n{\"size\":4000,\"topping\":\"pineapple\"}",
                          "POST /pizza HTTP/1.1\r\n" H A B
                          "Content-Length: 33\r\n\r\n{\"size\":40,\"topping\":\"pineapple\"}"};
static volatile int go = 1;
static int port;
static void *run(void *v) {
    long c = 0;
    int s = con(port);
    char b[8001];
    while (go) {
        int r = ask(s, R[4], strlen(R[4]), b);
        if (r != 201) {
            close(s);
            s = con(port);
            if (r < 0)
                continue;
            printf("status %d\n", r);
        }
        c++;
    }
    return (void *)c;
}
int main(int c, char **v) {
    port = atoi(v[1]);
    char b[8001];
    int M = 20000;
    double *d = malloc(M * 8);
    for (int i = 0; i < 5; i++) {
        int s = con(port), st = 0;
        for (int k = 0; k < M; k++) {
            double t = now();
            st = ask(s, R[i], strlen(R[i]), b);
            d[k] = now() - t;
            if (st < 0) {
                close(s);
                s = con(port);
                k--;
            }
        }
        close(s);
        qsort(d, M, 8, cmp);
        printf("%d bytes %zu status %d median %.1f us p10 %.1f p99 %.1f\n", i, strlen(R[i]), st,
               d[M / 2], d[M / 10], d[M * 99 / 100]);
    }
    int n = atoi(v[2]);
    pthread_t t[256];
    double a = now();
    for (int i = 0; i < n; i++)
        pthread_create(t + i, 0, run, 0);
    sleep(5);
    go = 0;
    long tot = 0;
    for (int i = 0; i < n; i++) {
        void *x;
        pthread_join(t[i], &x);
        tot += (long)x;
    }
    printf("%d connections: %.0f orders/s\n", n, tot / ((now() - a) / 1e6));
}
