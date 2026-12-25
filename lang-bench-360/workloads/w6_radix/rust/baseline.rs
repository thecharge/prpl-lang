use std::env;

fn main() {
    let n: usize = env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    let mut src = vec![0u32; n];
    let mut dst = vec![0u32; n];
    let mut rng: u64 = 0x1234_5678_9ABC_DEF0;
    for p in src.iter_mut() {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *p = (rng >> 32) as u32;
    }

    let mut counts = [0usize; 256];
    for shift in (0..32).step_by(8) {
        counts.fill(0);
        for &v in &src { counts[((v >> shift) & 255) as usize] += 1; }
        let mut sum = 0usize;
        for c in counts.iter_mut() { let t = *c; *c = sum; sum += t; }
        for &v in &src {
            let b = ((v >> shift) & 255) as usize;
            dst[counts[b]] = v;
            counts[b] += 1;
        }
        std::mem::swap(&mut src, &mut dst);
    }

    let mut checksum: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut sorted = 1;
    for i in 0..n {
        if i > 0 && src[i] < src[i - 1] { sorted = 0; }
        checksum = checksum.wrapping_mul(31).wrapping_add(src[i] as u64);
    }
    println!("W6 pixels={} sorted={} min={} mid={} max={} checksum={:016x}",
        n, sorted, src[0], src[n / 2], src[n - 1], checksum);
}
