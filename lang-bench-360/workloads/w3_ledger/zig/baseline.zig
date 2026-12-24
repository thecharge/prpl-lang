const std = @import("std");
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

const NUM_ACCOUNTS = 4096;
const MAX_BALANCE: i64 = 1_000_000_000_000;

const Account = struct {
    balance: i64 = 10000,
    nonce: i64 = 0,
    frozen: bool = false,
};

fn mix64(x0: u64) u64 {
    var x = x0;
    x ^= x >> 30;
    x *%= 0xbf58476d1ce4e5b9;
    x ^= x >> 27;
    x *%= 0x94d049bb133111eb;
    x ^= x >> 31;
    return x;
}

pub fn main(init: std.process.Init.Minimal) !void {
    var n_txns: i64 = 1_000_000;
    var it = init.args.iterate();
    _ = it.next();
    if (it.next()) |arg| {
        n_txns = std.fmt.parseInt(i64, arg, 10) catch 1_000_000;
    }

    var accts: [NUM_ACCOUNTS]Account = @splat(.{});
    var supply: i64 = NUM_ACCOUNTS * 10000;
    var rng: u64 = 0xCAFEBABE12345678;
    var accepted: i64 = 0;
    var rejected: i64 = 0;
    var chain: u64 = 0x517CC1B727220A95;

    var i: i64 = 0;
    while (i < n_txns) : (i += 1) {
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        const op: u32 = @intCast((rng >> 32) % 100);
        const from: usize = @intCast((rng >> 40) & (NUM_ACCOUNTS - 1));
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        const to: usize = @intCast((rng >> 32) & (NUM_ACCOUNTS - 1));
        const amt: i64 = @intCast(((rng >> 44) % 5000) + 1);

        if ((i & 63) == 0) {
            rejected += 1;
            continue;
        }

        if (op < 70) {
            if (from == to or accts[from].frozen or accts[to].frozen or
                accts[from].balance < amt or accts[to].balance > MAX_BALANCE - amt)
            {
                rejected += 1;
                continue;
            }
            const sub_res = @subWithOverflow(accts[from].balance, amt);
            const add_res = @addWithOverflow(accts[to].balance, amt);
            if (sub_res[1] != 0 or add_res[1] != 0) unreachable;
            accts[from].balance = sub_res[0];
            accts[to].balance = add_res[0];
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ @as(u64, @bitCast(i)) ^ (@as(u64, from) << 12) ^ (@as(u64, to) << 24) ^ @as(u64, @bitCast(amt)) ^ @as(u64, @bitCast(accts[from].balance)));
        } else if (op < 82) {
            if (accts[to].frozen or accts[to].balance > MAX_BALANCE - amt or supply > MAX_BALANCE * NUM_ACCOUNTS - amt) {
                rejected += 1;
                continue;
            }
            accts[to].balance += amt;
            supply += amt;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ @as(u64, @bitCast(i)) ^ (@as(u64, to) << 24) ^ @as(u64, @bitCast(amt)) ^ @as(u64, @bitCast(supply)));
        } else if (op < 92) {
            if (accts[from].frozen or accts[from].balance < amt) {
                rejected += 1;
                continue;
            }
            accts[from].balance -= amt;
            supply -= amt;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ @as(u64, @bitCast(i)) ^ (@as(u64, from) << 12) ^ @as(u64, @bitCast(amt)) ^ @as(u64, @bitCast(supply)));
        } else if (op < 96) {
            accts[to].frozen = true;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ @as(u64, @bitCast(i)) ^ (@as(u64, to) << 24) ^ 0xF1);
        } else {
            accts[to].frozen = false;
            accts[from].nonce += 1;
            accepted += 1;
            chain = mix64(chain ^ @as(u64, @bitCast(i)) ^ (@as(u64, to) << 24) ^ 0xF0);
        }
    }

    var check_supply: i64 = 0;
    for (accts) |a| {
        if (a.balance < 0 or a.balance > MAX_BALANCE) return error.InvariantViolation;
        check_supply += a.balance;
    }
    if (check_supply != supply) return error.ConservationViolation;

    _ = printf("W3 txns=%lld accepted=%lld rejected=%lld supply=%lld chain=%016llx\n",
        @as(c_longlong, n_txns), @as(c_longlong, accepted), @as(c_longlong, rejected),
        @as(c_longlong, supply), @as(c_ulonglong, chain));
}
