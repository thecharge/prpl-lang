use std::env;

const NUM_ACCOUNTS: usize = 4096;
const MAX_BALANCE: i64 = 1_000_000_000_000;

#[derive(Clone, Copy)]
struct Account {
    balance: i64,
    nonce: i64,
    frozen: bool,
}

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
    let mut accts = vec![Account { balance: 10000, nonce: 0, frozen: false }; NUM_ACCOUNTS];
    let mut supply: i64 = (NUM_ACCOUNTS as i64) * 10000;
    let mut rng: u64 = 0xCAFEBABE12345678;
    let mut accepted: i64 = 0;
    let mut rejected: i64 = 0;
    let mut chain: u64 = 0x517CC1B727220A95;

    for i in 0..n_txns {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let op = ((rng >> 32) % 100) as u32;
        let from = ((rng >> 40) & (NUM_ACCOUNTS as u64 - 1)) as usize;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let to = ((rng >> 32) & (NUM_ACCOUNTS as u64 - 1)) as usize;
        let amt = (((rng >> 44) % 5000) + 1) as i64;
        let tx_nonce = if (i & 63) == 0 { accts[from].nonce + 1 } else { accts[from].nonce };

        if tx_nonce != accts[from].nonce {
            rejected += 1;
            continue;
        }

        if op < 70 {
            if from == to || accts[from].frozen || accts[to].frozen
                || accts[from].balance < amt || accts[to].balance > MAX_BALANCE - amt
            {
                rejected += 1;
                continue;
            }
            accts[from].balance = accts[from].balance.checked_sub(amt).unwrap();
            accts[to].balance = accts[to].balance.checked_add(amt).unwrap();
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((from as u64) << 12) ^ ((to as u64) << 24) ^ (amt as u64) ^ (accts[from].balance as u64));
        } else if op < 82 {
            if accts[to].frozen || accts[to].balance > MAX_BALANCE - amt || supply > MAX_BALANCE * (NUM_ACCOUNTS as i64) - amt {
                rejected += 1;
                continue;
            }
            accts[to].balance = accts[to].balance.checked_add(amt).unwrap();
            supply = supply.checked_add(amt).unwrap();
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ (amt as u64) ^ (supply as u64));
        } else if op < 92 {
            if accts[from].frozen || accts[from].balance < amt {
                rejected += 1;
                continue;
            }
            accts[from].balance = accts[from].balance.checked_sub(amt).unwrap();
            supply = supply.checked_sub(amt).unwrap();
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((from as u64) << 12) ^ (amt as u64) ^ (supply as u64));
        } else if op < 96 {
            accts[to].frozen = true;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ 0xF1);
        } else {
            accts[to].frozen = false;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ (i as u64) ^ ((to as u64) << 24) ^ 0xF0);
        }
    }

    let check_supply: i64 = accts.iter().map(|a| {
        assert!(a.balance >= 0 && a.balance <= MAX_BALANCE);
        a.balance
    }).sum();
    assert_eq!(check_supply, supply);
    println!("W3 txns={} accepted={} rejected={} supply={} chain={:016x}",
             n_txns, accepted, rejected, supply, chain);
}
