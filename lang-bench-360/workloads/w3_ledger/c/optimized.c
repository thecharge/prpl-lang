#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define NUM_ACCOUNTS 4096
#define MAX_BALANCE 1000000000000LL

static inline uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

// SoA layout for cache locality
static int64_t balances[NUM_ACCOUNTS];
static int64_t nonces[NUM_ACCOUNTS];
static uint8_t frozen[NUM_ACCOUNTS];

int main(int argc, char **argv) {
    int64_t n_txns = (argc > 1) ? atoll(argv[1]) : 1000000;
    int64_t supply = (int64_t)NUM_ACCOUNTS * 10000LL;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        balances[i] = 10000;
        nonces[i] = 0;
        frozen[i] = 0;
    }

    uint64_t rng = 0xCAFEBABE12345678ULL;
    int64_t accepted = 0, rejected = 0;
    uint64_t chain = 0x517CC1B727220A95ULL;

    for (int64_t i = 0; i < n_txns; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        uint32_t op = (uint32_t)((rng >> 32) % 100ULL);
        uint32_t from = (uint32_t)((rng >> 40) & (NUM_ACCOUNTS - 1));
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        uint32_t to = (uint32_t)((rng >> 32) & (NUM_ACCOUNTS - 1));
        int64_t amt = (int64_t)(((rng >> 44) % 5000ULL) + 1);

        if (__builtin_expect((i & 63) == 0, 0)) {
            rejected++;
            continue;
        }

        if (__builtin_expect(op < 70, 1)) {
            int64_t bf = balances[from];
            int64_t bt = balances[to];
            if (__builtin_expect((from == to) | frozen[from] | frozen[to] | (bf < amt) | (bt > MAX_BALANCE - amt), 0)) {
                rejected++;
                continue;
            }
            bf -= amt;
            balances[from] = bf;
            balances[to] = bt + amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)from << 12) ^ ((uint64_t)to << 24) ^ (uint64_t)amt ^ (uint64_t)bf);
        } else if (op < 82) {
            int64_t bt = balances[to];
            if (frozen[to] || bt > MAX_BALANCE - amt || supply > MAX_BALANCE * NUM_ACCOUNTS - amt) {
                rejected++;
                continue;
            }
            balances[to] = bt + amt;
            supply += amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ (uint64_t)amt ^ (uint64_t)supply);
        } else if (op < 92) {
            int64_t bf = balances[from];
            if (frozen[from] || bf < amt) {
                rejected++;
                continue;
            }
            balances[from] = bf - amt;
            supply -= amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)from << 12) ^ (uint64_t)amt ^ (uint64_t)supply);
        } else if (op < 96) {
            frozen[to] = 1;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ 0xF1ULL);
        } else {
            frozen[to] = 0;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ 0xF0ULL);
        }
    }

    int64_t check_supply = 0;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        if (balances[i] < 0 || balances[i] > MAX_BALANCE) return 2;
        check_supply += balances[i];
    }
    if (check_supply != supply) return 3;

    printf("W3 txns=%lld accepted=%lld rejected=%lld supply=%lld chain=%016llx\n",
           (long long)n_txns, (long long)accepted, (long long)rejected,
           (long long)supply, (unsigned long long)chain);
    return 0;
}
