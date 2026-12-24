module w3_opt;
import libc;

const int NUM_ACCOUNTS = 4096;
const long MAX_BALANCE = 1000000000000L;

long[NUM_ACCOUNTS] balances;
long[NUM_ACCOUNTS] nonces;
char[NUM_ACCOUNTS] frozen;

fn ulong mix64(ulong x) @inline {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

fn int main(int argc, char** argv) {
    long n_txns = (argc > 1) ? libc::atoll((ZString)argv[1]) : 1000000;
    long supply = (long)NUM_ACCOUNTS * 10000L;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        balances[i] = 10000;
        nonces[i] = 0;
        frozen[i] = 0;
    }

    ulong rng = 0xCAFEBABE12345678UL;
    long accepted = 0;
    long rejected = 0;
    ulong chain = 0x517CC1B727220A95UL;

    for (long i = 0; i < n_txns; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        uint op = (uint)((rng >> 32) % 100UL);
        uint from = (uint)((rng >> 40) & (NUM_ACCOUNTS - 1));
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        uint to = (uint)((rng >> 32) & (NUM_ACCOUNTS - 1));
        long amt = (long)(((rng >> 44) % 5000UL) + 1);

        if ((i & 63) == 0) {
            rejected++;
            continue;
        }

        if (op < 70) {
            long bf = balances[from];
            long bt = balances[to];
            if (from == to || frozen[from] != 0 || frozen[to] != 0 || bf < amt || bt > MAX_BALANCE - amt) {
                rejected++;
                continue;
            }
            long nbf = bf - amt;
            balances[from] = nbf;
            balances[to] = bt + amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)from << 12) ^ ((ulong)to << 24) ^ (ulong)amt ^ (ulong)nbf);
        } else if (op < 82) {
            long bt = balances[to];
            if (frozen[to] != 0 || bt > MAX_BALANCE - amt || supply > MAX_BALANCE * NUM_ACCOUNTS - amt) {
                rejected++;
                continue;
            }
            balances[to] = bt + amt;
            supply += amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ (ulong)amt ^ (ulong)supply);
        } else if (op < 92) {
            long bf = balances[from];
            if (frozen[from] != 0 || bf < amt) {
                rejected++;
                continue;
            }
            balances[from] = bf - amt;
            supply -= amt;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)from << 12) ^ (ulong)amt ^ (ulong)supply);
        } else if (op < 96) {
            frozen[to] = 1;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ 0xF1UL);
        } else {
            frozen[to] = 0;
            nonces[from]++;
            accepted++;
            chain = mix64(chain ^ (ulong)i ^ ((ulong)to << 24) ^ 0xF0UL);
        }
    }

    long check_supply = 0;
    for (int i = 0; i < NUM_ACCOUNTS; i++) {
        if (balances[i] < 0 || balances[i] > MAX_BALANCE) return 2;
        check_supply += balances[i];
    }
    if (check_supply != supply) return 3;

    libc::printf("W3 txns=%lld accepted=%lld rejected=%lld supply=%lld chain=%016llx\n",
                 n_txns, accepted, rejected, supply, chain);
    return 0;
}
