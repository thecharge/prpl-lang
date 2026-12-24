// One binary32 encoding per storage word. Integer lanes preserve signed zero
// and subnormal values even when the adapter flushes floating point inputs.
@group(0) @binding(0) var<storage, read> prpl_x: array<u32>;
@group(0) @binding(1) var<storage, read_write> prpl_y: array<u32>;

fn prpl_round(bits: u32, mode: u32) -> u32 {
    let sign = bits & 0x80000000u;
    let mag = bits & 0x7fffffffu;
    let exponent = mag >> 23u;
    if (exponent >= 150u || mag == 0u) { return bits; }
    let away = (mode == 1u && sign == 0u) || (mode == 2u && sign != 0u);
    if (exponent < 127u) {
        let up = away || (mode == 3u && mag > 0x3f000000u);
        return sign | select(0u, 0x3f800000u, up);
    }
    let unit = 1u << (150u - exponent);
    let fraction = bits & (unit - 1u);
    let base = bits - fraction;
    let odd = exponent == 127u || (base & unit) != 0u;
    let half_unit = unit >> 1u;
    let nearest = fraction > half_unit || (fraction == half_unit && odd);
    let up = (away && fraction != 0u) || (mode == 3u && nearest);
    return base + select(0u, unit, up);
}

fn prpl_next(a: u32, b: u32) -> u32 {
    let x = a & 0x7fffffffu;
    let y = b & 0x7fffffffu;
    if (x > 0x7f800000u || y > 0x7f800000u) { return 0x7fc00000u; }
    if (a == b || (x == 0u && y == 0u)) { return b; }
    if (x == 0u) { return (b & 0x80000000u) | 1u; }
    let same_sign = ((a ^ b) >> 31u) == 0u;
    return select(a - 1u, a + 1u, same_sign && x < y);
}

fn prpl_root(bits: u32) -> u32 {
    let mag = bits & 0x7fffffffu;
    if (mag == 0u || bits == 0x7f800000u) { return bits; }
    if (bits > 0x7f800000u) { return 0x7fc00000u; }
    var e = i32(bits >> 23u) - 127;
    var m = bits & 0x7fffffu;
    if (e == -127) {
        let distance = countLeadingZeros(m) - 8u;
        e = -126 - i32(distance);
        m = m << distance;
    } else {
        m = m | 0x800000u;
    }
    if ((e & 1) != 0) {
        m = m << 1u;
        e = e - 1;
    }
    // Consume the 48-bit radicand m * 2^23 two bits at a time.
    var digits = m << 7u;
    var root = 0u;
    var residue = 0u;
    for (var k = 0u; k < 24u; k++) {
        residue = (residue << 2u) | (digits >> 30u);
        digits = digits << 2u;
        let trial = (root << 2u) | 1u;
        root = root << 1u;
        if (residue >= trial) {
            residue = residue - trial;
            root = root + 1u;
        }
    }
    // An integer residue cannot equal root + 1/4 at a halfway square.
    let rounded = root + select(0u, 1u, residue > root);
    return (u32(e / 2 + 126) << 23u) + rounded;
}

@compute @workgroup_size(PRPL_WIDTH)
fn PRPL_ENTRY(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (gid.y == 0u && gid.z == 0u && i < min(arrayLength(&prpl_x), arrayLength(&prpl_y))) {
        let a = prpl_x[i];
        let b = prpl_y[i];
        prpl_y[i] = PRPL_OPERATION;
    }
}
