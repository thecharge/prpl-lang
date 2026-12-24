#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define NUM_ACCOUNTS 4096
#define MAX_BALANCE 1000000000000LL

typedef struct {
    int64_t balance;
    int64_t nonce;
    int frozen;
} Account;

static uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

int main(int argc, char **argv) {
    int64_t n_txns = (argc > 1) ? atoll(argv[1]) : 1000000;
    Account *accts = calloc(NUM_ACCOUNTS, sizeof(Account));
    int64_t supply = 0;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        accts[i].balance = 10000;
        supply += 10000;
    }

    uint64_t rng = 0xCAFEBABE12345678ULL;
    int64_t accepted = 0, rejected = 0;
    uint64_t chain = 0x517CC1B727220A95ULL;

    for (int64_t i = 0; i < n_txns; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        int op = (int)((rng >> 32) % 100ULL);
        int from = (int)((rng >> 40) & (NUM_ACCOUNTS - 1));
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        int to = (int)((rng >> 32) & (NUM_ACCOUNTS - 1));
        int64_t amt = (int64_t)(((rng >> 44) % 5000ULL) + 1);
        int bad_nonce = ((i & 63) == 0);
        int64_t tx_nonce = bad_nonce ? (accts[from].nonce + 1) : accts[from].nonce;

        if (from < 0 || from >= NUM_ACCOUNTS || to < 0 || to >= NUM_ACCOUNTS) {
            rejected++;
            continue;
        }
        if (tx_nonce != accts[from].nonce) {
            rejected++;
            continue;
        }

        if (op < 70) {
            // TRANSFER
            if (from == to || accts[from].frozen || accts[to].frozen ||
                accts[from].balance < amt || accts[to].balance > MAX_BALANCE - amt) {
                rejected++;
                continue;
            }
            accts[from].balance -= amt;
            accts[to].balance += amt;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)from << 12) ^ ((uint64_t)to << 24) ^ (uint64_t)amt ^ (uint64_t)accts[from].balance);
        } else if (op < 82) {
            // MINT
            if (accts[to].frozen || accts[to].balance > MAX_BALANCE - amt || supply > MAX_BALANCE * NUM_ACCOUNTS - amt) {
                rejected++;
                continue;
            }
            accts[to].balance += amt;
            supply += amt;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ (uint64_t)amt ^ (uint64_t)supply);
        } else if (op < 92) {
            // BURN
            if (accts[from].frozen || accts[from].balance < amt) {
                rejected++;
                continue;
            }
            accts[from].balance -= amt;
            supply -= amt;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)from << 12) ^ (uint64_t)amt ^ (uint64_t)supply);
        } else if (op < 96) {
            // FREEZE
            accts[to].frozen = 1;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ 0xF1ULL);
        } else {
            // UNFREEZE
            accts[to].frozen = 0;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (uint64_t)i ^ ((uint64_t)to << 24) ^ 0xF0ULL);
        }
    }

    // Verify conservation invariant
    int64_t check_supply = 0;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        if (accts[i].balance < 0 || accts[i].balance > MAX_BALANCE) {
            fprintf(stderr, "INVARIANT VIOLATION\n");
            return 2;
        }
        check_supply += accts[i].balance;
    }
    if (check_supply != supply) {
        fprintf(stderr, "CONSERVATION VIOLATION\n");
        return 3;
    }
    free(accts);

    printf("W3 txns=%lld accepted=%lld rejected=%lld supply=%lld chain=%016llx\n",
           (long long)n_txns, (long long)accepted, (long long)rejected,
           (long long)supply, (unsigned long long)chain);
    return 0;
}
