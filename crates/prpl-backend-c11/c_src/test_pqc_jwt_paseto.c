/* Standalone ISO C11 unit + NIST KAT + Rust byte-for-byte parity test harness for
 * std_pqc.c & std_jwt_paseto.c (Task 19.8).
 * Compile: cc -std=c11 -Wall -Wextra -Werror -fsanitize=address,undefined \
 *          crates/prpl-backend-c11/c_src/test_pqc_jwt_paseto.c -o /tmp/test_pqc_jp &&
 * /tmp/test_pqc_jp */
#define PRPL_PQC_STANDALONE 1
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Minimal SHA-512 + ct_eq bridge for standalone inclusion of std_curve25519.c */
static bool pv_crypto_ct_bytes_eq(const uint8_t *a, const uint8_t *b, size_t n) {
    uint8_t d = 0;
    for (size_t i = 0; i < n; i++) {
        d |= (uint8_t)(a[i] ^ b[i]);
    }
    return d == 0;
}

static uint64_t t_rotr64(uint64_t x, unsigned n) { return (x >> n) | (x << (64u - n)); }

static const uint64_t T_SHA512_K[80] = {
    0x428a2f98d728ae22ULL, 0x7137449123ef65cdULL, 0xb5c0fbcfec4d3b2fULL, 0xe9b5dba58189dbbcULL,
    0x3956c25bf348b538ULL, 0x59f111f1b605d019ULL, 0x923f82a4af194f9bULL, 0xab1c5ed5da6d8118ULL,
    0xd807aa98a3030242ULL, 0x12835b0145706fbeULL, 0x243185be4ee4b28cULL, 0x550c7dc3d5ffb4e2ULL,
    0x72be5d74f27b896fULL, 0x80deb1fe3b1696b1ULL, 0x9bdc06a725c71235ULL, 0xc19bf174cf692694ULL,
    0xe49b69c19ef14ad2ULL, 0xefbe4786384f25e3ULL, 0x0fc19dc68b8cd5b5ULL, 0x240ca1cc77ac9c65ULL,
    0x2de92c6f592b0275ULL, 0x4a7484aa6ea6e483ULL, 0x5cb0a9dcbd41fbd4ULL, 0x76f988da831153b5ULL,
    0x983e5152ee66dfabULL, 0xa831c66d2db43210ULL, 0xb00327c898fb213fULL, 0xbf597fc7beef0ee4ULL,
    0xc6e00bf33da88fc2ULL, 0xd5a79147930aa725ULL, 0x06ca6351e003826fULL, 0x142929670a0e6e70ULL,
    0x27b70a8546d22ffcULL, 0x2e1b21385c26c926ULL, 0x4d2c6dfc5ac42aedULL, 0x53380d139d95b3dfULL,
    0x650a73548baf63deULL, 0x766a0abb3c77b2a8ULL, 0x81c2c92e47edaee6ULL, 0x92722c851482353bULL,
    0xa2bfe8a14cf10364ULL, 0xa81a664bbc423001ULL, 0xc24b8b70d0f89791ULL, 0xc76c51a30654be30ULL,
    0xd192e819d6ef5218ULL, 0xd69906245565a910ULL, 0xf40e35855771202aULL, 0x106aa07032bbd1b8ULL,
    0x19a4c116b8d2d0c8ULL, 0x1e376c085141ab53ULL, 0x2748774cdf8eeb99ULL, 0x34b0bcb5e19b48a8ULL,
    0x391c0cb3c5c95a63ULL, 0x4ed8aa4ae3418acbULL, 0x5b9cca4f7763e373ULL, 0x682e6ff3d6b2b8a3ULL,
    0x748f82ee5defb2fcULL, 0x78a5636f43172f60ULL, 0x84c87814a1f0ab72ULL, 0x8cc702081a6439ecULL,
    0x90befffa23631e28ULL, 0xa4506cebde82bde9ULL, 0xbef9a3f7b2c67915ULL, 0xc67178f2e372532bULL,
    0xca273eceea26619cULL, 0xd186b8c721c0c207ULL, 0xeada7dd6cde0eb1eULL, 0xf57d4f7fee6ed178ULL,
    0x06f067aa72176fbaULL, 0x0a637dc5a2c898a6ULL, 0x113f9804bef90daeULL, 0x1b710b35131c471bULL,
    0x28db77f523047d84ULL, 0x32caab7b40c72493ULL, 0x3c9ebe0a15c9bebcULL, 0x431d67c49c100d4cULL,
    0x4cc5d4becb3e42b6ULL, 0x597f299cfc657e2aULL, 0x5fcb6fab3ad6faecULL, 0x6c44198c4a475817ULL};

static void prpl_crypto_sha512_raw(const uint8_t *data, size_t len, uint8_t out[64]) {
    uint64_t h[8] = {0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL,
                     0xa54ff53a5f1d36f1ULL, 0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL,
                     0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL};
    size_t pad = ((len + 17u) + 127u) & ~127u;
    uint8_t *msg = (uint8_t *)calloc(pad, 1);
    assert(msg != NULL);
    if (len > 0) {
        memcpy(msg, data, len);
    }
    msg[len] = 0x80u;
    uint64_t bits = (uint64_t)len * 8ULL;
    for (int i = 0; i < 8; i++) {
        msg[pad - 1 - i] = (uint8_t)((bits >> (8u * i)) & 0xffu);
    }
    for (size_t off = 0; off < pad; off += 128) {
        uint64_t w[80], s[8];
        for (int i = 0; i < 16; i++) {
            w[i] = 0;
            for (int k = 0; k < 8; k++) {
                w[i] = (w[i] << 8) | msg[off + i * 8 + k];
            }
        }
        for (int i = 16; i < 80; i++) {
            uint64_t s0 = t_rotr64(w[i - 15], 1) ^ t_rotr64(w[i - 15], 8) ^ (w[i - 15] >> 7);
            uint64_t s1 = t_rotr64(w[i - 2], 19) ^ t_rotr64(w[i - 2], 61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }
        memcpy(s, h, sizeof(s));
        for (int i = 0; i < 80; i++) {
            uint64_t s1 = t_rotr64(s[4], 14) ^ t_rotr64(s[4], 18) ^ t_rotr64(s[4], 41);
            uint64_t ch = (s[4] & s[5]) ^ ((~s[4]) & s[6]);
            uint64_t t1 = s[7] + s1 + ch + T_SHA512_K[i] + w[i];
            uint64_t s0 = t_rotr64(s[0], 28) ^ t_rotr64(s[0], 34) ^ t_rotr64(s[0], 39);
            uint64_t maj = (s[0] & s[1]) ^ (s[0] & s[2]) ^ (s[1] & s[2]);
            uint64_t t2 = s0 + maj;
            s[7] = s[6];
            s[6] = s[5];
            s[5] = s[4];
            s[4] = s[3] + t1;
            s[3] = s[2];
            s[2] = s[1];
            s[1] = s[0];
            s[0] = t1 + t2;
        }
        for (int i = 0; i < 8; i++) {
            h[i] += s[i];
        }
    }
    free(msg);
    for (int i = 0; i < 8; i++) {
        for (int k = 0; k < 8; k++) {
            out[i * 8 + k] = (uint8_t)((h[i] >> (56u - 8u * k)) & 0xffu);
        }
    }
}

#include "std_curve25519.c"
#include "std_jwt_paseto.c"
#include "std_pqc.c"
#include "std_pqc_slh.c"

static void to_hex(const uint8_t *b, size_t n, char *out) {
    static const char H[] = "0123456789abcdef";
    for (size_t i = 0; i < n; i++) {
        out[2 * i] = H[b[i] >> 4];
        out[2 * i + 1] = H[b[i] & 15];
    }
    out[2 * n] = '\0';
}

static void assert_hex(const char *label, const uint8_t *b, size_t n, const char *expected) {
    char got[257];
    to_hex(b, n, got);
    if (strcmp(got, expected) != 0) {
        printf("FAIL %s:\n  got: %s\n  exp: %s\n", label, got, expected);
        exit(1);
    }
}

static void test_fips202(void) {
    uint8_t o32[32], o64[64];
    prpl_sha3_256((const uint8_t *)"", 0, o32);
    assert_hex("SHA3-256('')", o32, 32,
               "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a");
    prpl_sha3_256((const uint8_t *)"abc", 3, o32);
    assert_hex("SHA3-256('abc')", o32, 32,
               "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532");
    prpl_sha3_512((const uint8_t *)"", 0, o64);
    assert_hex("SHA3-512('')", o64, 64,
               "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e"
               "3e9402c3ac558f500199d95b6d3e301758586281dcd26");
    prpl_sha3_512((const uint8_t *)"abc", 3, o64);
    assert_hex("SHA3-512('abc')", o64, 64,
               "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7"
               "ec57647e3934057340b4cf408d5a56592f8274eec53f0");
    prpl_shake128((const uint8_t *)"", 0, o32, 32);
    assert_hex("SHAKE128('')", o32, 32,
               "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26");
    prpl_shake256((const uint8_t *)"", 0, o32, 32);
    assert_hex("SHAKE256('')", o32, 32,
               "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762f");
    printf("[PASS] FIPS 202 KATs\n");
}

static void test_mlkem768_and_parity(void) {
    uint8_t d[32], z[32], m[32], ek[1184], dk[2400], ct[1088], ss[32], dec[32], rej[32], h[32];
    memset(d, 0x11, 32);
    memset(z, 0x22, 32);
    memset(m, 0x33, 32);
    prpl_mlkem768_keygen(d, z, ek, dk);
    assert(prpl_mlkem768_encaps(ek, m, ct, ss));
    assert(prpl_mlkem768_decaps(dk, ct, dec));
    assert(memcmp(ss, dec, 32) == 0);
    prpl_sha3_256(ek, sizeof(ek), h);
    assert_hex("ML-KEM-768 ek parity", h, 32,
               "f1347d50af257fa3e577ed74dfa38736702fd6e2fee25db52ec64f471bd360e7");
    prpl_sha3_256(dk, sizeof(dk), h);
    assert_hex("ML-KEM-768 dk parity", h, 32,
               "0d64dbe2dc8cfaeac2cd5bc709e00aa00630acf658d1467766e00fa8a0d48ed4");
    prpl_sha3_256(ct, sizeof(ct), h);
    assert_hex("ML-KEM-768 ct parity", h, 32,
               "8de9c83dcfa6f9d0fd668972a395580e5ff3ada2a855edc9937bd970ab25008e");
    assert_hex("ML-KEM-768 ss parity", ss, 32,
               "dea5fdd2340a17c7507d1fe5c0609bcba4190e08007d5f7f98c8fecab10bc8fa");
    ct[0] ^= 1;
    assert(prpl_mlkem768_decaps(dk, ct, rej));
    assert(memcmp(rej, ss, 32) != 0);
    assert_hex("ML-KEM-768 implicit reject parity", rej, 32,
               "7b44396de30419db086c8d4a00a05e05e23503bd590fc069ac7e79ac5930fdd9");
    printf("[PASS] ML-KEM-768 roundtrip + FO implicit rejection + Rust parity\n");
}

static void test_mldsa65_slh_and_parity(void) {
    uint8_t seed[32], pk[1952], sk[4032], sig[3309], h[32];
    memset(seed, 0x44, 32);
    prpl_mldsa65_keygen(seed, pk, sk);
    assert(prpl_mldsa65_sign(sk, (const uint8_t *)"prpl-pqc-test", 13, sig));
    assert(prpl_mldsa65_verify(pk, (const uint8_t *)"prpl-pqc-test", 13, sig));
    assert(!prpl_mldsa65_verify(pk, (const uint8_t *)"tampered", 8, sig));
    prpl_sha3_256(pk, sizeof(pk), h);
    assert_hex("ML-DSA-65 pk parity", h, 32,
               "b7805243f5f1f5e0b09ed4366b14f99d6e375cba86c3db516b093cbda874f612");
    prpl_sha3_256(sk, sizeof(sk), h);
    assert_hex("ML-DSA-65 sk parity", h, 32,
               "ce8cc452a95115c0cc3a1abc2ca88e9066267667662d4d19f1a53bc3b2473581");
    prpl_sha3_256(sig, sizeof(sig), h);
    assert_hex("ML-DSA-65 sig parity", h, 32,
               "a29f84bd59871bd3aa46409c57ff7fd4e177b62389f706644bf7ba1f3e933805");
    sig[0] ^= 0x80u;
    assert(!prpl_mldsa65_verify(pk, (const uint8_t *)"prpl-pqc-test", 13, sig));

    uint8_t s1[16], s2[16], s3[16], spk[32], ssk[64];
    memset(s1, 0x55, 16);
    memset(s2, 0x66, 16);
    memset(s3, 0x77, 16);
    uint8_t *ssig = (uint8_t *)malloc(PRPL_SLH_SIG_LEN);
    assert(ssig != NULL);
    prpl_slh_dsa_128f_keygen(s1, s2, s3, spk, ssk);
    prpl_slh_dsa_128f_sign(ssk, (const uint8_t *)"prpl-slh-test", 13, ssig);
    assert(prpl_slh_dsa_128f_verify(spk, (const uint8_t *)"prpl-slh-test", 13, ssig,
                                    PRPL_SLH_SIG_LEN));
    assert(!prpl_slh_dsa_128f_verify(spk, (const uint8_t *)"tampered", 8, ssig, PRPL_SLH_SIG_LEN));
    assert_hex("SLH-DSA pk parity", spk, 32,
               "77777777777777777777777777777777743f121d47b65d32ddd452718af7af91");
    prpl_sha3_256(ssig, PRPL_SLH_SIG_LEN, h);
    assert_hex("SLH-DSA sig parity", h, 32,
               "f8132b9493cd44effde5cdfbd3134aea73cfa66891f02da597606740bee63a2b");
    ssig[20] ^= 1;
    assert(!prpl_slh_dsa_128f_verify(spk, (const uint8_t *)"prpl-slh-test", 13, ssig,
                                     PRPL_SLH_SIG_LEN));
    free(ssig);
    printf("[PASS] ML-DSA-65 + SLH-DSA-128f roundtrip + tamper + Rust parity\n");
}

static void test_jwt_jwks_paseto(void) {
    size_t slen = 0;
    uint8_t *seed = prpl_b64u_decode("nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A", 43, &slen);
    assert(seed && slen == 32);
    uint8_t pk[32], lpk[32];
    prpl_ed25519_pubkey(seed, pk);
    char *tok = prpl_jwt_eddsa_sign_hdr("{\"alg\":\"EdDSA\"}", "Example of Ed25519 signing", seed);
    assert(
        tok &&
        strcmp(tok,
               "eyJhbGciOiJFZERTQSJ9.RXhhbXBsZSBvZiBFZDI1NTE5IHNpZ25pbmc.hgyY0il_"
               "MGCjP0JzlnLWG1PPOt7-09PGcvMg3AIbQR6dWbhijcNR4ki4iylGjg5BhVsPt9g7sVvpAr_MuM0KAg") ==
            0);
    char *pay = prpl_jwt_eddsa_verify(tok, pk, 0);
    assert(pay && strcmp(pay, "Example of Ed25519 signing") == 0);
    free(tok);
    free(pay);

    char *jwt = prpl_jwt_eddsa_sign("{\"sub\":\"alice\",\"exp\":2000}", seed);
    char *jwks = prpl_jwks_export_ed25519("k1", pk);
    assert(prpl_jwks_lookup_ed25519(jwks, "k1", lpk) && memcmp(pk, lpk, 32) == 0);
    assert(!prpl_jwks_lookup_ed25519(jwks, "missing", lpk));
    char *vp = prpl_jwt_eddsa_verify(jwt, lpk, 1000);
    assert(vp && strcmp(vp, "{\"sub\":\"alice\",\"exp\":2000}") == 0);
    assert(prpl_jwt_eddsa_verify(jwt, lpk, 2000) == NULL);
    free(vp);
    free(jwt);
    free(jwks);
    free(seed);

    uint8_t ps[32], pk2[32], key[32], nonce[32];
    memset(ps, 0x11, 32);
    memset(key, 0x22, 32);
    memset(nonce, 0x33, 32);
    prpl_ed25519_pubkey(ps, pk2);
    char *ptok = prpl_paseto_v4_public_sign(ps, (const uint8_t *)"{\"sub\":\"bob\"}", 13,
                                            (const uint8_t *)"kid:1", 5, (const uint8_t *)"ctx", 3);
    assert(
        ptok &&
        strcmp(ptok,
               "v4.public.eyJzdWIiOiJib2IifRDAxBQoeVLkxDJx8-"
               "M66tTuPfqBjGjhklwA55Q0eZMIJx67qyVmYro9VXIjjRuXn1Q7QMPpSj3RTjmb9A6ERgk.a2lkOjE") ==
            0);
    uint8_t *out = NULL;
    size_t olen = 0;
    assert(prpl_paseto_v4_public_verify(pk2, ptok, (const uint8_t *)"ctx", 3, &out, &olen));
    assert(olen == 13 && memcmp(out, "{\"sub\":\"bob\"}", 13) == 0);
    free(out);
    assert(!prpl_paseto_v4_public_verify(pk2, ptok, (const uint8_t *)"wrong", 5, &out, &olen));
    free(ptok);

    char *ltok = prpl_paseto_v4_local_encrypt(key, nonce, (const uint8_t *)"secret-msg", 10,
                                              (const uint8_t *)"ftr", 3, (const uint8_t *)"imp", 3);
    assert(ltok &&
           strcmp(ltok,
                  "v4.local.MzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzPIAyT7vjV9pQz1Mf3enrlqYJCd3U-"
                  "_zc2gYub5ifyvAHSLe-X7U15Bhtk.ZnRy") == 0);
    assert(prpl_paseto_v4_local_decrypt(key, ltok, (const uint8_t *)"imp", 3, &out, &olen));
    assert(olen == 10 && memcmp(out, "secret-msg", 10) == 0);
    free(out);
    assert(!prpl_paseto_v4_local_decrypt(key, ltok, (const uint8_t *)"bad", 3, &out, &olen));
    ltok[15] ^= 1;
    assert(!prpl_paseto_v4_local_decrypt(key, ltok, (const uint8_t *)"imp", 3, &out, &olen));
    free(ltok);
    printf("[PASS] RFC 8037 EdDSA JWT + RFC 7517 JWKS + PASETO v4.public/v4.local + Rust parity\n");
}

int main(void) {
    (void)prpl_x25519_scalarmult;
    test_fips202();
    test_mlkem768_and_parity();
    test_mldsa65_slh_and_parity();
    test_jwt_jwks_paseto();
    printf("ALL C11 PQC + JWT/JWKS/PASETO TESTS PASSED!\n");
    return 0;
}
