/* Pure ISO C11 RFC 7748 X25519 & RFC 8032 Ed25519 (zero external dependencies).
 * Uses 5-limb radix-2^51 field arithmetic, optimal inversion/sqrt addition chains,
 * dedicated extended point doubling, and Straus/sliding-window double scalar
 * multiplication for fast RFC 8032 verification with constant-time signing & X25519. */
#if !defined(PRPL_EMBEDDED_NO_STD)

typedef uint64_t prpl_fe[5];

#define PRPL_FE_MASK 0x7ffffffffffffULL
#define PRPL_FE_4P0 0x1fffffffffffb4ULL
#define PRPL_FE_4PN 0x1ffffffffffffcULL

#if defined(__SIZEOF_INT128__)
__extension__ typedef unsigned __int128 prpl_u128;
static inline prpl_u128 prpl_u128_mul(uint64_t a, uint64_t b) {
    return (prpl_u128)a * (prpl_u128)b;
}
static inline prpl_u128 prpl_u128_add(prpl_u128 a, prpl_u128 b) { return a + b; }
static inline prpl_u128 prpl_u128_addu64(prpl_u128 a, uint64_t b) { return a + (prpl_u128)b; }
static inline uint64_t prpl_u128_lo51(prpl_u128 a) { return (uint64_t)a & PRPL_FE_MASK; }
static inline uint64_t prpl_u128_shr51(prpl_u128 a) { return (uint64_t)(a >> 51); }
#else
typedef struct {
    uint64_t lo;
    uint64_t hi;
} prpl_u128;
static inline prpl_u128 prpl_u128_add(prpl_u128 a, prpl_u128 b) {
    prpl_u128 r;
    r.lo = a.lo + b.lo;
    r.hi = a.hi + b.hi + (r.lo < a.lo ? 1ULL : 0ULL);
    return r;
}
static inline prpl_u128 prpl_u128_addu64(prpl_u128 a, uint64_t b) {
    prpl_u128 r;
    r.lo = a.lo + b;
    r.hi = a.hi + (r.lo < a.lo ? 1ULL : 0ULL);
    return r;
}
static inline prpl_u128 prpl_u128_mul(uint64_t a, uint64_t b) {
    uint64_t a0 = a & 0xffffffffULL, a1 = a >> 32;
    uint64_t b0 = b & 0xffffffffULL, b1 = b >> 32;
    uint64_t p00 = a0 * b0, p01 = a0 * b1, p10 = a1 * b0, p11 = a1 * b1;
    uint64_t mid = (p00 >> 32) + (p01 & 0xffffffffULL) + (p10 & 0xffffffffULL);
    prpl_u128 r;
    r.lo = (p00 & 0xffffffffULL) | (mid << 32);
    r.hi = p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32);
    return r;
}
static inline uint64_t prpl_u128_lo51(prpl_u128 a) { return a.lo & PRPL_FE_MASK; }
static inline uint64_t prpl_u128_shr51(prpl_u128 a) { return (a.lo >> 51) | (a.hi << 13); }
#endif

static const prpl_fe PRPL_FE_0 = {0ULL, 0ULL, 0ULL, 0ULL, 0ULL};
static const prpl_fe PRPL_FE_1 = {1ULL, 0ULL, 0ULL, 0ULL, 0ULL};
static const prpl_fe PRPL_FE_D = {929955233495203ULL, 466365720129213ULL, 1662059464998953ULL,
                                  2033849074728123ULL, 1442794654840575ULL};
static const prpl_fe PRPL_FE_D2 = {1859910466990425ULL, 932731440258426ULL, 1072319116312658ULL,
                                   1815898335770999ULL, 633789495995903ULL};
static const prpl_fe PRPL_FE_I = {1718705420411056ULL, 234908883556509ULL, 2233514472574048ULL,
                                  2117202627021982ULL, 765476049583133ULL};
static const prpl_fe PRPL_FE_X = {1738742601995546ULL, 1146398526822698ULL, 2070867633025821ULL,
                                  562264141797630ULL, 587772402128613ULL};
static const prpl_fe PRPL_FE_Y = {1801439850948184ULL, 1351079888211148ULL, 450359962737049ULL,
                                  900719925474099ULL, 1801439850948198ULL};

/* Precomputed odd multiples [1B, 3B, 5B, 7B, 9B, 11B, 13B, 15B] as (y+x, y-x, 2*d*x*y). */
static const prpl_fe PRPL_ED_B_ODD[8][3] = {
    {{1288382639258501ULL, 245678601348599ULL, 269427782077623ULL, 1462984067271730ULL,
      137412439391563ULL},
     {62697248952638ULL, 204681361388450ULL, 631292143396476ULL, 338455783676468ULL,
      1213667448819585ULL},
     {301289933810280ULL, 1259582250014073ULL, 1422107436869536ULL, 796239922652654ULL,
      1953934009299142ULL}},
    {{1601611775252272ULL, 1720807796594148ULL, 1132070835939856ULL, 1260455018889551ULL,
      2147779492816911ULL},
     {316559037616741ULL, 2177824224946892ULL, 1459442586438991ULL, 1461528397712656ULL,
      751590696113597ULL},
     {1850748884277385ULL, 1200145853858453ULL, 1068094770532492ULL, 672251375690438ULL,
      1586055907191707ULL}},
    {{769950342298419ULL, 132954430919746ULL, 844085933195555ULL, 974092374476333ULL,
      726076285546016ULL},
     {425251763115706ULL, 608463272472562ULL, 442562545713235ULL, 837766094556764ULL,
      374555092627893ULL},
     {1086255230780037ULL, 274979815921559ULL, 1960002765731872ULL, 929474102396301ULL,
      1190409889297339ULL}},
    {{665000864555967ULL, 2065379846933859ULL, 370231110385876ULL, 350988370788628ULL,
      1233371373142985ULL},
     {2019367628972465ULL, 676711900706637ULL, 110710997811333ULL, 1108646842542025ULL,
      517791959672113ULL},
     {965130719900578ULL, 247011430587952ULL, 526356006571389ULL, 91986625355052ULL,
      2157223321444601ULL}},
    {{1802695059465007ULL, 1664899123557221ULL, 593559490740857ULL, 2160434469266659ULL,
      927570450755031ULL},
     {1725674970513508ULL, 1933645953859181ULL, 1542344539275782ULL, 1767788773573747ULL,
      1297447965928905ULL},
     {1381809363726107ULL, 1430341051343062ULL, 2061843536018959ULL, 1551778050872521ULL,
      2036394857967624ULL}},
    {{1970894096313054ULL, 528066325833207ULL, 1619374932191227ULL, 2207306624415883ULL,
      1169170329061080ULL},
     {2070390218572616ULL, 1458919061857835ULL, 624171843017421ULL, 1055332792707765ULL,
      433987520732508ULL},
     {893653801273833ULL, 1168026499324677ULL, 1242553501121234ULL, 1306366254304474ULL,
      1086752658510815ULL}},
    {{213454002618221ULL, 939771523987438ULL, 1159882208056014ULL, 317388369627517ULL,
      621213314200687ULL},
     {1971678598905747ULL, 338026507889165ULL, 762398079972271ULL, 655096486107477ULL,
      42299032696322ULL},
     {177130678690680ULL, 1754759263300204ULL, 1864311296286618ULL, 1180675631479880ULL,
      1292726903152791ULL}},
    {{1913163449625248ULL, 460779200291993ULL, 2193883288642314ULL, 1008900146920800ULL,
      1721983679009502ULL},
     {1070401523076875ULL, 1272492007800961ULL, 1910153608563310ULL, 2075579521696771ULL,
      1191169788841221ULL},
     {692896803108118ULL, 500174642072499ULL, 2068223309439677ULL, 1162190621851337ULL,
      1426986007309901ULL}},
};

static inline void prpl_fe_sel(prpl_fe p, prpl_fe q, int b) {
    uint64_t c = (uint64_t)0 - (uint64_t)(b & 1);
    for (int i = 0; i < 5; i++) {
        uint64_t t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

static inline void prpl_fe_add(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    o[0] = a[0] + b[0];
    o[1] = a[1] + b[1];
    o[2] = a[2] + b[2];
    o[3] = a[3] + b[3];
    o[4] = a[4] + b[4];
}

static inline void prpl_fe_sub(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    o[0] = a[0] + PRPL_FE_4P0 - b[0];
    o[1] = a[1] + PRPL_FE_4PN - b[1];
    o[2] = a[2] + PRPL_FE_4PN - b[2];
    o[3] = a[3] + PRPL_FE_4PN - b[3];
    o[4] = a[4] + PRPL_FE_4PN - b[4];
}

static inline void prpl_fe_neg(prpl_fe o, const prpl_fe a) {
    prpl_fe_sub(o, PRPL_FE_0, a);
    uint64_t c = o[0] >> 51;
    o[0] &= PRPL_FE_MASK;
    o[1] += c;
    c = o[1] >> 51;
    o[1] &= PRPL_FE_MASK;
    o[2] += c;
    c = o[2] >> 51;
    o[2] &= PRPL_FE_MASK;
    o[3] += c;
    c = o[3] >> 51;
    o[3] &= PRPL_FE_MASK;
    o[4] += c;
    c = o[4] >> 51;
    o[4] &= PRPL_FE_MASK;
    o[0] += c * 19ULL;
}

static inline void prpl_fe_reduce(prpl_fe o, prpl_u128 t0, prpl_u128 t1, prpl_u128 t2, prpl_u128 t3,
                                  prpl_u128 t4) {
    uint64_t c = prpl_u128_shr51(t0);
    uint64_t r0 = prpl_u128_lo51(t0);
    t1 = prpl_u128_addu64(t1, c);
    c = prpl_u128_shr51(t1);
    uint64_t r1 = prpl_u128_lo51(t1);
    t2 = prpl_u128_addu64(t2, c);
    c = prpl_u128_shr51(t2);
    uint64_t r2 = prpl_u128_lo51(t2);
    t3 = prpl_u128_addu64(t3, c);
    c = prpl_u128_shr51(t3);
    uint64_t r3 = prpl_u128_lo51(t3);
    t4 = prpl_u128_addu64(t4, c);
    c = prpl_u128_shr51(t4);
    uint64_t r4 = prpl_u128_lo51(t4);
    r0 += c * 19ULL;
    c = r0 >> 51;
    o[0] = r0 & PRPL_FE_MASK;
    o[1] = r1 + c;
    o[2] = r2;
    o[3] = r3;
    o[4] = r4;
}

static void prpl_fe_mul(prpl_fe o, const prpl_fe a, const prpl_fe b) {
    uint64_t a0 = a[0], a1 = a[1], a2 = a[2], a3 = a[3], a4 = a[4];
    uint64_t b0 = b[0], b1 = b[1], b2 = b[2], b3 = b[3], b4 = b[4];
    uint64_t b1_19 = b1 * 19ULL, b2_19 = b2 * 19ULL, b3_19 = b3 * 19ULL, b4_19 = b4 * 19ULL;
    prpl_u128 t0 = prpl_u128_add(
        prpl_u128_add(prpl_u128_mul(a0, b0), prpl_u128_mul(a1, b4_19)),
        prpl_u128_add(prpl_u128_mul(a2, b3_19),
                      prpl_u128_add(prpl_u128_mul(a3, b2_19), prpl_u128_mul(a4, b1_19))));
    prpl_u128 t1 = prpl_u128_add(
        prpl_u128_add(prpl_u128_mul(a0, b1), prpl_u128_mul(a1, b0)),
        prpl_u128_add(prpl_u128_mul(a2, b4_19),
                      prpl_u128_add(prpl_u128_mul(a3, b3_19), prpl_u128_mul(a4, b2_19))));
    prpl_u128 t2 = prpl_u128_add(
        prpl_u128_add(prpl_u128_mul(a0, b2), prpl_u128_mul(a1, b1)),
        prpl_u128_add(prpl_u128_mul(a2, b0),
                      prpl_u128_add(prpl_u128_mul(a3, b4_19), prpl_u128_mul(a4, b3_19))));
    prpl_u128 t3 = prpl_u128_add(
        prpl_u128_add(prpl_u128_mul(a0, b3), prpl_u128_mul(a1, b2)),
        prpl_u128_add(prpl_u128_mul(a2, b1),
                      prpl_u128_add(prpl_u128_mul(a3, b0), prpl_u128_mul(a4, b4_19))));
    prpl_u128 t4 =
        prpl_u128_add(prpl_u128_add(prpl_u128_mul(a0, b4), prpl_u128_mul(a1, b3)),
                      prpl_u128_add(prpl_u128_mul(a2, b2),
                                    prpl_u128_add(prpl_u128_mul(a3, b1), prpl_u128_mul(a4, b0))));
    prpl_fe_reduce(o, t0, t1, t2, t3, t4);
}

static void prpl_fe_sq(prpl_fe o, const prpl_fe a) {
    uint64_t a0 = a[0], a1 = a[1], a2 = a[2], a3 = a[3], a4 = a[4];
    uint64_t a0_2 = a0 * 2ULL, a1_2 = a1 * 2ULL;
    uint64_t a1_38 = a1 * 38ULL, a2_38 = a2 * 38ULL, a3_38 = a3 * 38ULL, a4_19 = a4 * 19ULL;
    prpl_u128 t0 = prpl_u128_add(prpl_u128_mul(a0, a0),
                                 prpl_u128_add(prpl_u128_mul(a1_38, a4), prpl_u128_mul(a2_38, a3)));
    prpl_u128 t1 =
        prpl_u128_add(prpl_u128_mul(a0_2, a1),
                      prpl_u128_add(prpl_u128_mul(a2_38, a4), prpl_u128_mul(a3 * 19ULL, a3)));
    prpl_u128 t2 = prpl_u128_add(prpl_u128_mul(a0_2, a2),
                                 prpl_u128_add(prpl_u128_mul(a1, a1), prpl_u128_mul(a3_38, a4)));
    prpl_u128 t3 = prpl_u128_add(prpl_u128_mul(a0_2, a3),
                                 prpl_u128_add(prpl_u128_mul(a1_2, a2), prpl_u128_mul(a4_19, a4)));
    prpl_u128 t4 = prpl_u128_add(prpl_u128_mul(a0_2, a4),
                                 prpl_u128_add(prpl_u128_mul(a1_2, a3), prpl_u128_mul(a2, a2)));
    prpl_fe_reduce(o, t0, t1, t2, t3, t4);
}

static void prpl_fe_sq_n(prpl_fe o, const prpl_fe a, int n) {
    prpl_fe_sq(o, a);
    for (int i = 1; i < n; i++) {
        prpl_fe_sq(o, o);
    }
}

static void prpl_fe_pow2523(prpl_fe o, const prpl_fe z) {
    prpl_fe t0, t1, t2;
    prpl_fe_sq(t0, z);
    prpl_fe_sq_n(t1, t0, 2);
    prpl_fe_mul(t1, z, t1);
    prpl_fe_mul(t0, t0, t1);
    prpl_fe_sq(t0, t0);
    prpl_fe_mul(t0, t1, t0);
    prpl_fe_sq_n(t1, t0, 5);
    prpl_fe_mul(t0, t1, t0);
    prpl_fe_sq_n(t1, t0, 10);
    prpl_fe_mul(t1, t1, t0);
    prpl_fe_sq_n(t2, t1, 20);
    prpl_fe_mul(t1, t2, t1);
    prpl_fe_sq_n(t1, t1, 10);
    prpl_fe_mul(t0, t1, t0);
    prpl_fe_sq_n(t1, t0, 50);
    prpl_fe_mul(t1, t1, t0);
    prpl_fe_sq_n(t2, t1, 100);
    prpl_fe_mul(t1, t2, t1);
    prpl_fe_sq_n(t1, t1, 50);
    prpl_fe_mul(t0, t1, t0);
    prpl_fe_sq_n(t0, t0, 2);
    prpl_fe_mul(o, t0, z);
}

static void prpl_fe_inv(prpl_fe o, const prpl_fe z) {
    prpl_fe t0, t1, t2, t3;
    prpl_fe_sq(t0, z);
    prpl_fe_sq_n(t1, t0, 2);
    prpl_fe_mul(t1, z, t1);
    prpl_fe_mul(t0, t0, t1);
    prpl_fe_sq(t2, t0);
    prpl_fe_mul(t1, t1, t2);
    prpl_fe_sq_n(t2, t1, 5);
    prpl_fe_mul(t1, t2, t1);
    prpl_fe_sq_n(t2, t1, 10);
    prpl_fe_mul(t2, t2, t1);
    prpl_fe_sq_n(t3, t2, 20);
    prpl_fe_mul(t2, t3, t2);
    prpl_fe_sq_n(t2, t2, 10);
    prpl_fe_mul(t1, t2, t1);
    prpl_fe_sq_n(t2, t1, 50);
    prpl_fe_mul(t2, t2, t1);
    prpl_fe_sq_n(t3, t2, 100);
    prpl_fe_mul(t2, t3, t2);
    prpl_fe_sq_n(t2, t2, 50);
    prpl_fe_mul(t1, t2, t1);
    prpl_fe_sq_n(t1, t1, 5);
    prpl_fe_mul(o, t1, t0);
}

static inline uint64_t prpl_fe_load64(const uint8_t *p) {
    return (uint64_t)p[0] | ((uint64_t)p[1] << 8) | ((uint64_t)p[2] << 16) |
           ((uint64_t)p[3] << 24) | ((uint64_t)p[4] << 32) | ((uint64_t)p[5] << 40) |
           ((uint64_t)p[6] << 48) | ((uint64_t)p[7] << 56);
}

static inline void prpl_fe_store64(uint8_t *p, uint64_t v) {
    for (int i = 0; i < 8; i++) {
        p[i] = (uint8_t)((v >> (8u * (unsigned)i)) & 0xffu);
    }
}

static void prpl_fe_unpack(prpl_fe o, const uint8_t n[32]) {
    uint64_t w0 = prpl_fe_load64(n);
    uint64_t w1 = prpl_fe_load64(n + 8);
    uint64_t w2 = prpl_fe_load64(n + 16);
    uint64_t w3 = prpl_fe_load64(n + 24);
    o[0] = w0 & PRPL_FE_MASK;
    o[1] = ((w0 >> 51) | (w1 << 13)) & PRPL_FE_MASK;
    o[2] = ((w1 >> 38) | (w2 << 26)) & PRPL_FE_MASK;
    o[3] = ((w2 >> 25) | (w3 << 39)) & PRPL_FE_MASK;
    o[4] = (w3 >> 12) & PRPL_FE_MASK;
}

static void prpl_fe_pack(uint8_t o[32], const prpl_fe n) {
    prpl_fe t;
    memcpy(t, n, sizeof(prpl_fe));
    for (int pass = 0; pass < 2; pass++) {
        uint64_t c = t[0] >> 51;
        t[0] &= PRPL_FE_MASK;
        t[1] += c;
        c = t[1] >> 51;
        t[1] &= PRPL_FE_MASK;
        t[2] += c;
        c = t[2] >> 51;
        t[2] &= PRPL_FE_MASK;
        t[3] += c;
        c = t[3] >> 51;
        t[3] &= PRPL_FE_MASK;
        t[4] += c;
        c = t[4] >> 51;
        t[4] &= PRPL_FE_MASK;
        t[0] += c * 19ULL;
    }
    uint64_t q = (t[0] + 19ULL) >> 51;
    q = (t[1] + q) >> 51;
    q = (t[2] + q) >> 51;
    q = (t[3] + q) >> 51;
    q = (t[4] + q) >> 51;
    t[0] += 19ULL * q;
    uint64_t c = t[0] >> 51;
    t[0] &= PRPL_FE_MASK;
    t[1] += c;
    c = t[1] >> 51;
    t[1] &= PRPL_FE_MASK;
    t[2] += c;
    c = t[2] >> 51;
    t[2] &= PRPL_FE_MASK;
    t[3] += c;
    c = t[3] >> 51;
    t[3] &= PRPL_FE_MASK;
    t[4] = (t[4] + c) & PRPL_FE_MASK;
    prpl_fe_store64(o, t[0] | (t[1] << 51));
    prpl_fe_store64(o + 8, (t[1] >> 13) | (t[2] << 38));
    prpl_fe_store64(o + 16, (t[2] >> 26) | (t[3] << 25));
    prpl_fe_store64(o + 24, (t[3] >> 39) | (t[4] << 12));
}

static bool prpl_x25519_scalarmult(uint8_t out[32], const uint8_t scalar[32],
                                   const uint8_t point[32]) {
    static const prpl_fe c121666 = {121666ULL, 0ULL, 0ULL, 0ULL, 0ULL};
    uint8_t z[32];
    memcpy(z, scalar, 32u);
    z[0] &= 248u;
    z[31] = (uint8_t)((z[31] & 127u) | 64u);
    prpl_fe x, a, b, c, d, e, f, da, cb;
    prpl_fe_unpack(x, point);
    memcpy(a, PRPL_FE_1, sizeof(prpl_fe));
    memset(b, 0, sizeof(prpl_fe));
    memcpy(c, x, sizeof(prpl_fe));
    memcpy(d, PRPL_FE_1, sizeof(prpl_fe));
    for (int i = 254; i >= 0; i--) {
        int r = (z[i >> 3] >> (i & 7)) & 1;
        prpl_fe_sel(a, c, r);
        prpl_fe_sel(b, d, r);
        prpl_fe_add(e, a, b);
        prpl_fe_sub(a, a, b);
        prpl_fe_add(f, c, d);
        prpl_fe_sub(c, c, d);
        prpl_fe_mul(da, c, e);
        prpl_fe_mul(cb, a, f);
        prpl_fe_add(c, da, cb);
        prpl_fe_sub(d, da, cb);
        prpl_fe_sq(c, c);
        prpl_fe_sq(d, d);
        prpl_fe_mul(d, d, x);
        prpl_fe_sq(e, e);
        prpl_fe_sq(a, a);
        prpl_fe_mul(b, e, a);
        prpl_fe_sub(e, e, a);
        prpl_fe_mul(f, e, c121666);
        prpl_fe_add(f, f, a);
        prpl_fe_mul(f, f, e);
        memcpy(a, b, sizeof(prpl_fe));
        memcpy(b, f, sizeof(prpl_fe));
        prpl_fe_sel(a, c, r);
        prpl_fe_sel(b, d, r);
    }
    prpl_fe_inv(b, b);
    prpl_fe_mul(a, a, b);
    prpl_fe_pack(out, a);
    uint8_t acc = 0;
    for (int i = 0; i < 32; i++) {
        acc |= out[i];
    }
    return acc != 0u;
}

static void prpl_ed_dbl(prpl_fe p[4]) {
    prpl_fe a, b, c, e, f, g, h, t;
    prpl_fe_sq(a, p[0]);
    prpl_fe_sq(b, p[1]);
    prpl_fe_sq(c, p[2]);
    prpl_fe_add(c, c, c);
    prpl_fe_add(t, p[0], p[1]);
    prpl_fe_sq(e, t);
    prpl_fe_add(h, a, b);
    prpl_fe_sub(e, e, h);
    prpl_fe_sub(g, b, a);
    prpl_fe_add(t, a, c);
    prpl_fe_sub(f, t, b);
    prpl_fe_mul(p[0], e, f);
    prpl_fe_mul(p[1], g, h);
    prpl_fe_mul(p[2], f, g);
    prpl_fe_mul(p[3], e, h);
}

static void prpl_ed_add(prpl_fe p[4], const prpl_fe q[4]) {
    prpl_fe a, b, c, d, t, e, f, g, h;
    prpl_fe_sub(a, p[1], p[0]);
    prpl_fe_sub(t, q[1], q[0]);
    prpl_fe_mul(a, a, t);
    prpl_fe_add(b, p[0], p[1]);
    prpl_fe_add(t, q[0], q[1]);
    prpl_fe_mul(b, b, t);
    prpl_fe_mul(c, p[3], q[3]);
    prpl_fe_mul(c, c, PRPL_FE_D2);
    prpl_fe_mul(d, p[2], q[2]);
    prpl_fe_add(d, d, d);
    prpl_fe_sub(e, b, a);
    prpl_fe_sub(f, d, c);
    prpl_fe_add(g, d, c);
    prpl_fe_add(h, b, a);
    prpl_fe_mul(p[0], e, f);
    prpl_fe_mul(p[1], h, g);
    prpl_fe_mul(p[2], g, f);
    prpl_fe_mul(p[3], e, h);
}

/* Add/sub precomputed affine point q = (y+x, y-x, 2*d*x*y) into extended point p. */
static void prpl_ed_madd(prpl_fe p[4], const prpl_fe q[3], bool sub) {
    prpl_fe a, b, c, d, e, f, g, h, psub, padd;
    prpl_fe_sub(psub, p[1], p[0]);
    prpl_fe_add(padd, p[1], p[0]);
    if (sub) {
        prpl_fe_mul(a, psub, q[0]);
        prpl_fe_mul(b, padd, q[1]);
    } else {
        prpl_fe_mul(a, psub, q[1]);
        prpl_fe_mul(b, padd, q[0]);
    }
    prpl_fe_mul(c, p[3], q[2]);
    prpl_fe_add(d, p[2], p[2]);
    prpl_fe_sub(e, b, a);
    if (sub) {
        prpl_fe_add(f, d, c);
        prpl_fe_sub(g, d, c);
    } else {
        prpl_fe_sub(f, d, c);
        prpl_fe_add(g, d, c);
    }
    prpl_fe_add(h, b, a);
    prpl_fe_mul(p[0], e, f);
    prpl_fe_mul(p[1], h, g);
    prpl_fe_mul(p[2], g, f);
    prpl_fe_mul(p[3], e, h);
}

/* Add/sub cached point q = (Y+X, Y-X, Z, 2*d*T) into extended point p. */
static void prpl_ed_cadd(prpl_fe p[4], const prpl_fe q[4], bool sub) {
    prpl_fe a, b, c, d, e, f, g, h, psub, padd;
    prpl_fe_sub(psub, p[1], p[0]);
    prpl_fe_add(padd, p[1], p[0]);
    if (sub) {
        prpl_fe_mul(a, psub, q[0]);
        prpl_fe_mul(b, padd, q[1]);
    } else {
        prpl_fe_mul(a, psub, q[1]);
        prpl_fe_mul(b, padd, q[0]);
    }
    prpl_fe_mul(c, p[3], q[3]);
    prpl_fe_mul(d, p[2], q[2]);
    prpl_fe_add(d, d, d);
    prpl_fe_sub(e, b, a);
    if (sub) {
        prpl_fe_add(f, d, c);
        prpl_fe_sub(g, d, c);
    } else {
        prpl_fe_sub(f, d, c);
        prpl_fe_add(g, d, c);
    }
    prpl_fe_add(h, b, a);
    prpl_fe_mul(p[0], e, f);
    prpl_fe_mul(p[1], h, g);
    prpl_fe_mul(p[2], g, f);
    prpl_fe_mul(p[3], e, h);
}

static void prpl_ed_to_cached(prpl_fe out[4], const prpl_fe p[4]) {
    prpl_fe_add(out[0], p[1], p[0]);
    prpl_fe_sub(out[1], p[1], p[0]);
    memcpy(out[2], p[2], sizeof(prpl_fe));
    prpl_fe_mul(out[3], p[3], PRPL_FE_D2);
}

static void prpl_ed_cswap(prpl_fe p[4], prpl_fe q[4], int b) {
    for (int i = 0; i < 4; i++) {
        prpl_fe_sel(p[i], q[i], b);
    }
}

static void prpl_ed_scalarmult(prpl_fe p[4], const prpl_fe q[4], const uint8_t s[32]) {
    prpl_fe r[4];
    memcpy(r, q, sizeof(r));
    memcpy(p[0], PRPL_FE_0, sizeof(prpl_fe));
    memcpy(p[1], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(p[2], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(p[3], PRPL_FE_0, sizeof(prpl_fe));
    for (int i = 255; i >= 0; i--) {
        int b = (s[i / 8] >> (i & 7)) & 1;
        prpl_ed_cswap(p, r, b);
        prpl_ed_add(r, p);
        prpl_ed_dbl(p);
        prpl_ed_cswap(p, r, b);
    }
}

static void prpl_ed_scalarbase(prpl_fe p[4], const uint8_t s[32]) {
    prpl_fe q[4];
    memcpy(q[0], PRPL_FE_X, sizeof(prpl_fe));
    memcpy(q[1], PRPL_FE_Y, sizeof(prpl_fe));
    memcpy(q[2], PRPL_FE_1, sizeof(prpl_fe));
    prpl_fe_mul(q[3], PRPL_FE_X, PRPL_FE_Y);
    prpl_ed_scalarmult(p, q, s);
}

static void prpl_ed_slide_carry(int8_t r[256], int start) {
    for (int k = start; k < 256; k++) {
        if (!r[k]) {
            r[k] = 1;
            return;
        }
        r[k] = 0;
    }
}

static void prpl_ed_slide(int8_t r[256], const uint8_t a[32]) {
    for (int i = 0; i < 256; i++) {
        r[i] = (int8_t)(1 & (a[i >> 3] >> (i & 7)));
    }
    for (int i = 0; i < 256; i++) {
        if (!r[i]) {
            continue;
        }
        for (int b = 1; b <= 6 && i + b < 256; b++) {
            if (!r[i + b]) {
                continue;
            }
            int v = r[i] + (r[i + b] << b);
            int d = r[i] - (r[i + b] << b);
            if (v <= 15) {
                r[i] = (int8_t)v;
                r[i + b] = 0;
            } else if (d >= -15) {
                r[i] = (int8_t)d;
                prpl_ed_slide_carry(r, i + b);
            } else {
                break;
            }
        }
    }
}

/* Variable-time Straus double scalar multiplication R = a*A + b*B (public verify inputs only). */
static void prpl_ed_double_scalarmult_vartime(prpl_fe r[4], const uint8_t a[32], const prpl_fe A[4],
                                              const uint8_t b[32]) {
    int8_t aslide[256], bslide[256];
    prpl_ed_slide(aslide, a);
    prpl_ed_slide(bslide, b);
    prpl_fe Ai[8][4], A2[4], cur[4];
    memcpy(cur, A, sizeof(cur));
    prpl_ed_to_cached(Ai[0], cur);
    memcpy(A2, A, sizeof(A2));
    prpl_ed_dbl(A2);
    for (int j = 1; j < 8; j++) {
        prpl_ed_add(cur, A2);
        prpl_ed_to_cached(Ai[j], cur);
    }
    memcpy(r[0], PRPL_FE_0, sizeof(prpl_fe));
    memcpy(r[1], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(r[2], PRPL_FE_1, sizeof(prpl_fe));
    memcpy(r[3], PRPL_FE_0, sizeof(prpl_fe));
    int i = 255;
    while (i >= 0 && !aslide[i] && !bslide[i]) {
        i--;
    }
    for (; i >= 0; i--) {
        prpl_ed_dbl(r);
        if (aslide[i] > 0) {
            prpl_ed_cadd(r, Ai[aslide[i] / 2], false);
        } else if (aslide[i] < 0) {
            prpl_ed_cadd(r, Ai[(-aslide[i]) / 2], true);
        }
        if (bslide[i] > 0) {
            prpl_ed_madd(r, PRPL_ED_B_ODD[bslide[i] / 2], false);
        } else if (bslide[i] < 0) {
            prpl_ed_madd(r, PRPL_ED_B_ODD[(-bslide[i]) / 2], true);
        }
    }
}

static void prpl_ed_pack(uint8_t r[32], const prpl_fe p[4]) {
    prpl_fe tx, ty, zi;
    uint8_t xb[32];
    prpl_fe_inv(zi, p[2]);
    prpl_fe_mul(tx, p[0], zi);
    prpl_fe_mul(ty, p[1], zi);
    prpl_fe_pack(r, ty);
    prpl_fe_pack(xb, tx);
    r[31] ^= (uint8_t)((xb[0] & 1u) << 7);
}

static bool prpl_ed_unpack(prpl_fe r[4], const uint8_t p[32]) {
    prpl_fe t, chk, num, den, den2, den4, den6;
    uint8_t xb[32];
    memcpy(r[2], PRPL_FE_1, sizeof(prpl_fe));
    prpl_fe_unpack(r[1], p);
    prpl_fe_sq(num, r[1]);
    prpl_fe_mul(den, num, PRPL_FE_D);
    prpl_fe_sub(num, num, r[2]);
    prpl_fe_add(den, r[2], den);
    prpl_fe_sq(den2, den);
    prpl_fe_sq(den4, den2);
    prpl_fe_mul(den6, den4, den2);
    prpl_fe_mul(t, den6, num);
    prpl_fe_mul(t, t, den);
    prpl_fe_pow2523(t, t);
    prpl_fe_mul(t, t, num);
    prpl_fe_mul(t, t, den);
    prpl_fe_mul(t, t, den);
    prpl_fe_mul(r[0], t, den);
    prpl_fe_sq(chk, r[0]);
    prpl_fe_mul(chk, chk, den);
    uint8_t c1[32], c2[32];
    prpl_fe_pack(c1, chk);
    prpl_fe_pack(c2, num);
    if (!pv_crypto_ct_bytes_eq(c1, c2, 32u)) {
        prpl_fe_mul(r[0], r[0], PRPL_FE_I);
    }
    prpl_fe_sq(chk, r[0]);
    prpl_fe_mul(chk, chk, den);
    prpl_fe_pack(c1, chk);
    if (!pv_crypto_ct_bytes_eq(c1, c2, 32u)) {
        return false;
    }
    prpl_fe_pack(xb, r[0]);
    uint8_t sign = (uint8_t)(p[31] >> 7);
    uint8_t nz = 0;
    for (int i = 0; i < 32; i++) {
        nz |= xb[i];
    }
    if (nz == 0u && sign != 0u) {
        return false;
    }
    if ((xb[0] & 1u) != sign) {
        prpl_fe_neg(r[0], r[0]);
    }
    prpl_fe_mul(r[3], r[0], r[1]);
    return true;
}

static const uint8_t PRPL_ED_L[32] = {
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0,    0x10};

static bool prpl_ed_scalar_canonical(const uint8_t s[32]) {
    for (int i = 31; i >= 0; i--) {
        if (s[i] < PRPL_ED_L[i]) {
            return true;
        }
        if (s[i] > PRPL_ED_L[i]) {
            return false;
        }
    }
    return false;
}

static void prpl_ed_mod_l(uint8_t r[32], int64_t x[64]) {
    for (int i = 63; i >= 32; i--) {
        int64_t carry = 0;
        for (int j = i - 32; j < i - 12; j++) {
            x[j] += carry - 16 * x[i] * (int64_t)PRPL_ED_L[j - (i - 32)];
            carry = (x[j] + 128) >> 8;
            x[j] -= (int64_t)((uint64_t)carry << 8);
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    int64_t carry = 0;
    for (int j = 0; j < 32; j++) {
        x[j] += carry - (x[31] >> 4) * (int64_t)PRPL_ED_L[j];
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for (int j = 0; j < 32; j++) {
        x[j] -= carry * (int64_t)PRPL_ED_L[j];
    }
    for (int i = 0; i < 32; i++) {
        x[i + 1] += x[i] >> 8;
        r[i] = (uint8_t)(x[i] & 255);
    }
}

static void prpl_ed_reduce(uint8_t r[32], const uint8_t h[64]) {
    int64_t x[64];
    for (int i = 0; i < 64; i++) {
        x[i] = (int64_t)h[i];
    }
    prpl_ed_mod_l(r, x);
}

static void prpl_crypto_sha512_raw(const uint8_t *data, size_t len, uint8_t out[64]);

static void prpl_ed25519_pubkey(const uint8_t seed[32], uint8_t pk[32]) {
    uint8_t d[64];
    prpl_crypto_sha512_raw(seed, 32u, d);
    d[0] &= 248u;
    d[31] = (uint8_t)((d[31] & 127u) | 64u);
    prpl_fe p[4];
    prpl_ed_scalarbase(p, d);
    prpl_ed_pack(pk, p);
}

static void prpl_ed25519_sign_raw(const uint8_t seed[32], const uint8_t *msg, size_t mlen,
                                  uint8_t sig[64]) {
    uint8_t d[64], pk[32], r_hash[64], r_red[32], k_hash[64], k_red[32];
    prpl_crypto_sha512_raw(seed, 32u, d);
    d[0] &= 248u;
    d[31] = (uint8_t)((d[31] & 127u) | 64u);
    prpl_fe p[4];
    prpl_ed_scalarbase(p, d);
    prpl_ed_pack(pk, p);
    uint8_t sbuf[512];
    uint8_t *buf = (64u + mlen <= sizeof(sbuf)) ? sbuf : (uint8_t *)malloc(64u + mlen);
    if (!buf) {
        memset(sig, 0, 64u);
        return;
    }
    memcpy(buf, d + 32u, 32u);
    if (mlen > 0u) {
        memcpy(buf + 32u, msg, mlen);
    }
    prpl_crypto_sha512_raw(buf, 32u + mlen, r_hash);
    prpl_ed_reduce(r_red, r_hash);
    prpl_ed_scalarbase(p, r_red);
    prpl_ed_pack(sig, p);
    memcpy(buf, sig, 32u);
    memcpy(buf + 32u, pk, 32u);
    if (mlen > 0u) {
        memcpy(buf + 64u, msg, mlen);
    }
    prpl_crypto_sha512_raw(buf, 64u + mlen, k_hash);
    if (buf != sbuf) {
        free(buf);
    }
    prpl_ed_reduce(k_red, k_hash);
    int64_t x[64] = {0};
    for (int i = 0; i < 32; i++) {
        x[i] = (int64_t)r_red[i];
    }
    for (int i = 0; i < 32; i++) {
        for (int j = 0; j < 32; j++) {
            x[i + j] += (int64_t)k_red[i] * (int64_t)d[j];
        }
    }
    prpl_ed_mod_l(sig + 32u, x);
}

static bool prpl_ed25519_verify_raw(const uint8_t pk[32], const uint8_t *msg, size_t mlen,
                                    const uint8_t sig[64]) {
    if (!prpl_ed_scalar_canonical(sig + 32u)) {
        return false;
    }
    prpl_fe a[4], r[4];
    if (!prpl_ed_unpack(a, pk)) {
        return false;
    }
    uint8_t sbuf[512];
    uint8_t *buf = (64u + mlen <= sizeof(sbuf)) ? sbuf : (uint8_t *)malloc(64u + mlen);
    if (!buf) {
        return false;
    }
    memcpy(buf, sig, 32u);
    memcpy(buf + 32u, pk, 32u);
    if (mlen > 0u) {
        memcpy(buf + 64u, msg, mlen);
    }
    uint8_t h[64], h_red[32], check[32];
    prpl_crypto_sha512_raw(buf, 64u + mlen, h);
    if (buf != sbuf) {
        free(buf);
    }
    prpl_ed_reduce(h_red, h);
    prpl_fe_neg(a[0], a[0]);
    prpl_fe_neg(a[3], a[3]);
    prpl_ed_double_scalarmult_vartime(r, h_red, a, sig + 32u);
    prpl_ed_pack(check, r);
    return pv_crypto_ct_bytes_eq(check, sig, 32u);
}
#endif
