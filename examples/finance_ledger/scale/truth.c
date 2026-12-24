/* Independent closing-state oracle. Reconstruct only final active rows. */
#include <errno.h>
#include <inttypes.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int64_t number(const char *arg) {
    char *end;
    errno = 0;
    int64_t n = strtoll(arg, &end, 10);
    if (errno || *end || end == arg || n < 0 || n > INT32_MAX)
        exit(2);
    return n;
}
static void add(int64_t *value, int64_t delta) {
    if (__builtin_add_overflow(*value, delta, value))
        exit(3);
}
static void final_row(int64_t accounts[16][3], int64_t id, int64_t seed, int correction) {
    int64_t cents = (7919 * id + seed) % 99991 + 100 + correction;
    int64_t fee = cents % 97 + 1;
    int64_t *row = accounts[id % 16];
    add(&row[0], cents - fee);
    add(&row[1], fee);
    add(&row[2], -cents);
}
static void reconstruct(int64_t accounts[16][3], int64_t start, int64_t end, int64_t seed,
                        bool mixed) {
    for (int64_t block = start; block < end; block += 100) {
        for (int j = 0; j < (mixed ? 90 : 100); j++) {
            if (mixed && (j == 5 || j == 21))
                continue;
            bool adjusted = mixed && (j == 1 || j == 3 || j == 44 || j == 80);
            final_row(accounts, block + j, seed, adjusted ? 37 : 0);
        }
    }
}
int main(int argc, char **argv) {
    if (argc != 5)
        return 2;
    int64_t start = number(argv[1]), end = number(argv[2]), seed = number(argv[3]);
    bool mixed = strcmp(argv[4], "mixed") == 0;
    if ((!mixed && strcmp(argv[4], "unique") != 0) || start >= end || end > 2000000000 ||
        start % 100 || end % 100)
        return 2;
    int64_t accounts[16][3] = {0};
    reconstruct(accounts, start, end, seed, mixed);
    int64_t pairs = mixed ? (end - start) / 50 : 0;
    printf("%" PRId64 " %" PRId64 " %" PRId64 " %" PRId64 " %" PRId64 " %" PRId64 " %" PRId64 "\n",
           start, end, end - start - 5 * pairs, pairs, pairs, pairs, 2 * pairs);
    for (int i = 0; i < 16; ++i)
        printf("%d %" PRId64 " %" PRId64 " %" PRId64 "\n", i, accounts[i][0], accounts[i][1],
               accounts[i][2]);
    return 0;
}
