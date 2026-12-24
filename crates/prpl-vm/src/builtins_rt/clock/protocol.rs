//! An unauthenticated, single-server RFC 5905 timestamp exchange.
//! Differences use signed fixed point modulo an era, including across 2036.
use prpl_diag::native;

const EPOCH: u64 = 2_208_988_800;
const DAY_US: i64 = 86_400_000_000;

use super::Reading;

fn stamp(ns: i64) -> u64 {
    let n = ns.unsigned_abs();
    let seconds = n / 1_000_000_000 + EPOCH;
    (seconds << 32) | (((n % 1_000_000_000) << 32) / 1_000_000_000)
}

fn delta(a: u64, b: u64) -> i64 {
    let difference = a.wrapping_sub(b).cast_signed();
    let scaled = i128::from(difference.unsigned_abs()) * 1_000_000 + (1 << 31);
    i64::try_from(scaled >> 32).expect("32-bit seconds fit microseconds") * difference.signum()
}

pub(super) fn request(ns: i64) -> [u8; 48] {
    let mut packet = [0; 48];
    packet[0] = 0x23;
    packet[40..].copy_from_slice(&stamp(ns).to_be_bytes());
    packet
}

fn read(packet: &[u8], pos: usize) -> u64 {
    u64::from_be_bytes(
        packet[pos..pos + 8]
            .try_into()
            .expect("checked packet length"),
    )
}

fn distance(packet: &[u8]) -> Result<i64, &'static str> {
    let root = i32::from_be_bytes(packet[4..8].try_into().unwrap());
    let dispersion = u32::from_be_bytes(packet[8..12].try_into().unwrap());
    let scaled = i64::from(root.max(0)) + 2 * i64::from(dispersion);
    if scaled > 32 * 65536 {
        return Err(native::CLOCK_QUALITY);
    }
    Ok((scaled * 1_000_000 + 131_071) / 131_072)
}

fn check_header(packet: &[u8], sent: u64) -> Result<(), &'static str> {
    if packet.len() != 48 || packet[0] & 63 != 0x24 || read(packet, 24) != sent {
        return Err(native::CLOCK_MISMATCH);
    }
    if packet[0] >> 6 == 3 || !(1..=15).contains(&packet[1]) {
        return Err(native::CLOCK_QUALITY);
    }
    let reference = read(packet, 16);
    let received = read(packet, 32);
    let transmitted = read(packet, 40);
    if reference == 0
        || received == 0
        || transmitted == 0
        || !(0..=DAY_US).contains(&delta(transmitted, reference))
    {
        return Err(native::CLOCK_STALE);
    }
    Ok(())
}

pub(super) fn response(packet: &[u8], sent_ns: i64, now_ns: i64) -> Result<Reading, &'static str> {
    let sent = stamp(sent_ns);
    check_header(packet, sent)?;
    let received = read(packet, 32);
    let transmitted = read(packet, 40);
    let arrival = stamp(now_ns);
    let outward = delta(received, sent);
    let inward = delta(transmitted, arrival);
    let processing = delta(transmitted, received);
    let delay = delta(arrival, sent) - processing;
    if now_ns < sent_ns
        || processing < 0
        || delay < -1
        || outward.abs() > DAY_US
        || inward.abs() > DAY_US
    {
        return Err(native::CLOCK_STALE);
    }
    let delay_us = delay.max(0);
    let offset_us = i64::midpoint(outward, inward);
    let epoch_ns = now_ns
        .checked_add(offset_us * 1000)
        .ok_or(native::CLOCK_STALE)?;
    Ok(Reading {
        epoch_ns,
        offset_us,
        delay_us,
        uncertainty_us: (delay_us + 1) / 2 + distance(packet)? + 1,
        stratum: packet[1],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_exchange_across_the_era_wrap() {
        let base = 2_085_978_496_000_000_000;
        let start = base - 10_000_000;
        let end = base + 30_000_000;
        let mut reply = request(start);
        assert_eq!(reply[0], 35);
        assert_eq!(&reply[40..44], &[255; 4]);
        reply.copy_within(40..48, 24);
        reply[0] = 0x24;
        reply[1] = 2;
        reply[8..12].copy_from_slice(&8192u32.to_be_bytes());
        reply[16..24].copy_from_slice(&stamp(base - 1_000_000_000).to_be_bytes());
        reply[32..40].copy_from_slice(&stamp(base + 105_000_000).to_be_bytes());
        reply[40..48].copy_from_slice(&stamp(base + 115_000_000).to_be_bytes());
        let expected = Reading {
            epoch_ns: end + 100_000_000,
            offset_us: 100_000,
            delay_us: 30_000,
            uncertainty_us: 140_001,
            stratum: 2,
        };
        assert_eq!(response(&reply, start, end), Ok(expected));
        assert_eq!(
            response(&reply, start + 1000, end),
            Err(native::CLOCK_MISMATCH)
        );
        reply[1] = 16;
        assert_eq!(response(&reply, start, end), Err(native::CLOCK_QUALITY));
        reply[1] = 2;
        reply[16..24].fill(0);
        assert_eq!(response(&reply, start, end), Err(native::CLOCK_STALE));
    }
}
