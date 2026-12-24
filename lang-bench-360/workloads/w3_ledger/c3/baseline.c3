module w3;
import libc;

const int NUM_ACCOUNTS = 4096;
const long MAX_BALANCE = 1000000000000L;

struct Account {
    long balance;
    long nonce;
    bool frozen;
}

fn ulong mix64(ulong x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

<*
 @require from >= 0 && from < NUM_ACCOUNTS
 @require to >= 0 && to < NUM_ACCOUNTS
 @require amt > 0
 @ensure accts[from].balance >= 0 && accts[to].balance <= MAX_BALANCE
*>
fn bool try_transfer(Account* accts, int from, int to, long amt) {
    if (from == to || accts[from].frozen || accts[to].frozen ||
        accts[from].balance < amt || accts[to].balance > MAX_BALANCE - amt) {
        return false;
    }
    accts[from].balance -= amt;
    accts[to].balance += amt;
    accts[from].nonce++;
    return true;
}

Account[NUM_ACCOUNTS] accts;

fn int main(int argc, char** argv) {
    long n_txns = (argc > 1) ? libc::atoll((ZString)argv[1]) : 1000000;
    long supply = (long)NUM_ACCOUNTS * 10000L;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        accts[i].balance = 10000;
        accts[i].nonce = 0;
        accts[i].frozen = false;
    }

    ulong rng = 0xCAFEBABE12345678UL;
    long accepted = 0;
    long rejected = 0;
    ulong chain = 0x517CC1B727220A95UL;

    for (long i = 0; i < n_txns; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        uint op = (uint)((rng >> 32) % 100UL);
        int from = (int)((rng >> 40) & (NUM_ACCOUNTS - 1));
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        int to = (int)((rng >> 32) & (NUM_ACCOUNTS - 1));
        long amt = (long)(((rng >> 44) % 5000UL) + 1);

        if ((i & 63) == 0) {
            rejected++;
            continue;
        }

        if (op < 70) {
            if (!try_transfer(&accts[0], from, to, amt)) {
                rejected++;
                continue;
            }
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)from << 12) ^ ((ulong)to << 24) ^ (ulong)amt ^ (ulong)accts[from].balance);
        } else if (op < 82) {
            if (accts[to].frozen || accts[to].balance > MAX_BALANCE - amt || supply > MAX_BALANCE * NUM_ACCOUNTS - amt) {
                rejected++;
                continue;
            }
            accts[to].balance += amt;
            supply += amt;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ (ulong)amt ^ (ulong)supply);
        } else if (op < 92) {
            if (accts[from].frozen || accts[from].balance < amt) {
                rejected++;
                continue;
            }
            accts[from].balance -= amt;
            supply -= amt;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)from << 12) ^ (ulong)amt ^ (ulong)supply);
        } else if (op < 96) {
            accts[to].frozen = true;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ 0xF1UL);
        } else {
            accts[to].frozen = false;
            accts[from].nonce++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ 0xF0UL);
        }
    }

    long check_supply = 0;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        if (accts[i].balance < 0 || accts[i].balance > MAX_BALANCE) return 2;
        check_supply += accts[i].balance;
    }
    if (check_supply != supply) return 3;

    libc::printf("W3 txns=%lld accepted=%lld rejected=%lld supply=%lld chain=%016llx\n",
                 n_txns, accepted, rejected, supply, chain);
    return 0;
}
