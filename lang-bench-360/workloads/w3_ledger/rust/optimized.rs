use std::env;

const NUM_ACCOUNTS: usize = 4096;
const MAX_BALANCE: i64 = 1_000_000_000_000;

#[inline(always)]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    x
}

fn main() {
    let n_txns: i64 = env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    // Stack-allocated SoA arrays for cache locality (zero unsafe, LLVM elides bounds via & 4095)
    let mut balances = [10000i64; NUM_ACCOUNTS];
    let mut nonces = [0i64; NUM_ACCOUNTS];
    let mut frozen = [0u8; NUM_ACCOUNTS];
    let mut supply: i64 = (NUM_ACCOUNTS as i64) * 10000;

    let mut rng: u64 = 0xCAFEBABE12345678;
    let mut accepted: i64 = 0;
    let mut rejected: i64 = 0;
    let mut chain: u64 = 0x517CC1B727220A95;

    for i in 0..n_txns {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let op = ((rng >> 32) % 100) as u32;
        let from = ((rng >> 40) & 4095) as usize;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let to = ((rng >> 32) & 4095) as usize;
        let amt = (((rng >> 44) % 5000) + 1) as i64;

        if (i & 63) == 0 {
            rejected += 1;
            continue;
        }

        if op < 70 {
            let bf = balances[from];
            let bt = balances[to];
            if (from == to) | (frozen[from] != 0) | (frozen[to] != 0) | (bf < amt) | (bt > MAX_BALANCE - amt) {
                rejected += 1;
                continue;
            }
            let nbf = bf - amt;
            balances[from] = nbf;
            balances[to] = bt + amt;
            nonces[from] += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((from as u64) << 12) ^ ((to as u64) << 24) ^ (amt as u64) ^ (nbf as u64));
        } else if op < 82 {
            let bt = balances[to];
            if frozen[to] != 0 || bt > MAX_BALANCE - amt || supply > MAX_BALANCE * (NUM_ACCOUNTS as i64) - amt {
                rejected += 1;
                continue;
            }
            balances[to] = bt + amt;
            supply += amt;
            nonces[from] += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ (amt as u64) ^ (supply as u64));
        } else if op < 92 {
            let bf = balances[from];
            if frozen[from] != 0 || bf < amt {
                rejected += 1;
                continue;
            }
            balances[from] = bf - amt;
            supply -= amt;
            nonces[from] += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((from as u64) << 12) ^ (amt as u64) ^ (supply as u64));
        } else if op < 96 {
            frozen[to] = 1;
            nonces[from] += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ 0xF1);
        } else {
            frozen[to] = 0;
            nonces[from] += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ 0xF0);
        }
    }

    let mut check_supply: i64 = 0;
    for &b in &balances {
        assert!(b >= 0 && b <= MAX_BALANCE);
        check_supply += b;
    }
    assert_eq!(check_supply, supply);
    println!("W3 txns={} accepted={} rejected={} supply={} chain={:016x}",
             n_txns, accepted, rejected, supply, chain);
}
