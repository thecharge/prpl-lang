package main

import "core:fmt"
import "core:os"
import "core:strconv"

NUM_ACCOUNTS :: 4096
MAX_BALANCE :: 1_000_000_000_000

// Odin native #soa / flat arrays
balances: [NUM_ACCOUNTS]i64
nonces: [NUM_ACCOUNTS]i64
frozen: [NUM_ACCOUNTS]u8

mix64 :: #force_inline proc(x0: u64) -> u64 {
    x := x0
    x ~= x >> 30
    x *= 0xbf58476d1ce4e5b9
    x ~= x >> 27
    x *= 0x94d049bb133111eb
    x ~= x >> 31
    return x
}

main :: proc() {
    n_txns: i64 = 1_000_000
    if len(os.args) > 1 {
        if v, ok := strconv.parse_i64(os.args[1]); ok { n_txns = v }
    }
    supply: i64 = NUM_ACCOUNTS * 10000
    for i in 0..<NUM_ACCOUNTS {
        balances[i] = 10000
        nonces[i] = 0
        frozen[i] = 0
    }

    rng: u64 = 0xCAFEBABE12345678
    accepted: i64 = 0
    rejected: i64 = 0
    chain: u64 = 0x517CC1B727220A95

    #no_bounds_check for i: i64 = 0; i < n_txns; i += 1 {
        rng = rng * 6364136223846793005 + 1442695040888963407
        op := u32((rng >> 32) % 100)
        from := int((rng >> 40) & (NUM_ACCOUNTS - 1))
        rng = rng * 6364136223846793005 + 1442695040888963407
        to := int((rng >> 32) & (NUM_ACCOUNTS - 1))
        amt := i64(((rng >> 44) % 5000) + 1)

        if (i & 63) == 0 {
            rejected += 1
            continue
        }

        if op < 70 {
            bf := balances[from]
            bt := balances[to]
            if from == to || frozen[from] != 0 || frozen[to] != 0 || bf < amt || bt > MAX_BALANCE - amt {
                rejected += 1
                continue
            }
            nbf := bf - amt
            balances[from] = nbf
            balances[to] = bt + amt
            nonces[from] += 1
            accepted += 1
            chain = mix64(chain ~ u64(i) ~ (u64(from) << 12) ~ (u64(to) << 24) ~ u64(amt) ~ u64(nbf))
        } else if op < 82 {
            bt := balances[to]
            if frozen[to] != 0 || bt > MAX_BALANCE - amt || supply > MAX_BALANCE * NUM_ACCOUNTS - amt {
                rejected += 1
                continue
            }
            balances[to] = bt + amt
            supply += amt
            nonces[from] += 1
            accepted += 1
            chain = mix64(chain ~ u64(i) ~ (u64(to) << 24) ~ u64(amt) ~ u64(supply))
        } else if op < 92 {
            bf := balances[from]
            if frozen[from] != 0 || bf < amt {
                rejected += 1
                continue
            }
            balances[from] = bf - amt
            supply -= amt
            nonces[from] += 1
            accepted += 1
            chain = mix64(chain ~ u64(i) ~ (u64(from) << 12) ~ u64(amt) ~ u64(supply))
        } else if op < 96 {
            frozen[to] = 1
            nonces[from] += 1
            accepted += 1
            chain = mix64(chain ~ u64(i) ~ (u64(to) << 24) ~ 0xF1)
        } else {
            frozen[to] = 0
            nonces[from] += 1
            accepted += 1
            chain = mix64(chain ~ u64(i) ~ (u64(to) << 24) ~ 0xF0)
        }
    }

    check_supply: i64 = 0
    for i in 0..<NUM_ACCOUNTS {
        if balances[i] < 0 || balances[i] > MAX_BALANCE do os.exit(2)
        check_supply += balances[i]
    }
    if check_supply != supply do os.exit(3)

    fmt.printf("W3 txns=%d accepted=%d rejected=%d supply=%d chain=%016x\n",
               n_txns, accepted, rejected, supply, chain)
}
