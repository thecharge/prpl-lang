use std::env;

fn main() {
    let n: usize = env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
    let mut a = vec![0u32; n];
    let mut b = vec![0u32; n];
    let mut c0 = [0usize; 2048];
    let mut c1 = [0usize; 2048];
    let mut c2 = [0usize; 1024];

    let mut rng: u64 = 0x1234_5678_9ABC_DEF0;
    for p in a.iter_mut() {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let v = (rng >> 32) as u32;
        *p = v;
        c0[(v & 2047) as usize] += 1;
        c1[((v >> 11) & 2047) as usize] += 1;
        c2[(v >> 22) as usize] += 1;
    }

    let (mut s0, mut s1, mut s2) = (0usize, 0usize, 0usize);
    for k in 0..2048 {
        let t0 = c0[k]; c0[k] = s0; s0 += t0;
        let t1 = c1[k]; c1[k] = s1; s1 += t1;
    }
    for k in 0..1024 { let t2 = c2[k]; c2[k] = s2; s2 += t2; }

    unsafe {
        let bp = b.as_mut_ptr();
        for &v in &a {
            let idx = (v & 2047) as usize;
            let pos = *c0.get_unchecked(idx);
            *c0.get_unchecked_mut(idx) = pos + 1;
            *bp.add(pos) = v;
        }
        let ap = a.as_mut_ptr();
        for &v in &b {
            let idx = ((v >> 11) & 2047) as usize;
            let pos = *c1.get_unchecked(idx);
            *c1.get_unchecked_mut(idx) = pos + 1;
            *ap.add(pos) = v;
        }
        for &v in &a {
            let idx = (v >> 22) as usize;
            let pos = *c2.get_unchecked(idx);
            *c2.get_unchecked_mut(idx) = pos + 1;
            *bp.add(pos) = v;
        }
    }

    let mut checksum: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut sorted = 1;
    let mut prev = 0u32;
    for (i, &v) in b.iter().enumerate() {
        if i > 0 && v < prev { sorted = 0; }
        prev = v;
        checksum = checksum.wrapping_mul(31).wrapping_add(v as u64);
    }
    println!("W6 pixels={} sorted={} min={} mid={} max={} checksum={:016x}",
        n, sorted, b[0], b[n / 2], b[n - 1], checksum);
}
