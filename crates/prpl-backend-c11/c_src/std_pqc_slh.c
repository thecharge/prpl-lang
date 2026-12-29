/* Pure-MIT ISO C11 FIPS 205 SLH-DSA-SHAKE-128f + PRPL std/pqc bindings. */
/* ── FIPS 205: SLH-DSA-SHAKE-128f ────────────────────────────────────────── */

static void slh_be32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24);
    p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8);
    p[3] = (uint8_t)v;
}

static void slh_adrs(uint8_t a[32], uint32_t layer, uint64_t tree, uint32_t typ, uint32_t kp,
                     uint32_t ch, uint32_t h) {
    memset(a, 0, 32);
    slh_be32(a, layer);
    slh_be32(a + 8, (uint32_t)(tree >> 32));
    slh_be32(a + 12, (uint32_t)tree);
    slh_be32(a + 16, typ);
    slh_be32(a + 20, kp);
    slh_be32(a + 24, ch);
    slh_be32(a + 28, h);
}

static void slh_h(const uint8_t pks[16], const uint8_t adrs[32], const uint8_t *inp, size_t ilen,
                  uint8_t out[16]) {
    prpl_slice_t p[3] = {{pks, 16}, {adrs, 32}, {inp, ilen}};
    prpl_keccak_sponge(136, 0x1f, p, 3, out, 16);
}

static void slh_chain(const uint8_t x[16], uint32_t start, uint32_t steps, const uint8_t pks[16],
                      uint8_t adrs[32], uint8_t out[16]) {
    memcpy(out, x, 16);
    for (uint32_t i = start; i < start + steps; i++) {
        slh_be32(adrs + 28, i);
        slh_h(pks, adrs, out, 16, out);
    }
}

static void slh_wots_digits(const uint8_t msg[16], uint8_t d[35]) {
    uint32_t cs = 0;
    for (int i = 0; i < 16; i++) {
        d[2 * i] = msg[i] >> 4;
        d[2 * i + 1] = msg[i] & 0x0fu;
        cs += 30u - d[2 * i] - d[2 * i + 1];
    }
    d[32] = (uint8_t)((cs >> 8) & 0x0fu);
    d[33] = (uint8_t)((cs >> 4) & 0x0fu);
    d[34] = (uint8_t)(cs & 0x0fu);
}

static void slh_fors_indices(const uint8_t md[25], uint32_t out[33]) {
    size_t bit_in = 0;
    uint32_t total = 0;
    size_t bits = 0;
    for (size_t i = 0; i < 33; i++) {
        while (bits < 6) {
            total = (total << 8) | md[bit_in++];
            bits += 8;
        }
        bits -= 6;
        out[i] = (total >> bits) & 63u;
    }
}

static void slh_fors_sign_tree(const uint8_t sks[16], const uint8_t pks[16], uint64_t tree,
                               uint32_t kp, uint32_t tree_idx, uint32_t leaf_idx, uint8_t *sig_out,
                               uint8_t root_out[16]) {
    uint8_t adrs[32], sk_val[16], lvl[64][16], cat[32];
    uint32_t base = tree_idx * 64u;
    for (uint32_t i = 0; i < 64; i++) {
        uint32_t idx = base + i;
        slh_adrs(adrs, 0, tree, 6, kp, 0, idx);
        slh_h(pks, adrs, sks, 16, sk_val);
        if (i == leaf_idx) {
            memcpy(sig_out, sk_val, 16);
        }
        slh_adrs(adrs, 0, tree, 3, kp, 0, idx);
        slh_h(pks, adrs, sk_val, 16, lvl[i]);
    }
    uint32_t cur_len = 64u, pos = leaf_idx, base_lvl = base;
    for (uint32_t h = 0; h < 6; h++) {
        memcpy(sig_out + 16u * (h + 1u), lvl[pos ^ 1u], 16);
        cur_len >>= 1;
        base_lvl >>= 1;
        for (uint32_t j = 0; j < cur_len; j++) {
            memcpy(cat, lvl[2 * j], 16);
            memcpy(cat + 16, lvl[2 * j + 1], 16);
            slh_adrs(adrs, 0, tree, 3, kp, h + 1u, base_lvl + j);
            slh_h(pks, adrs, cat, 32, lvl[j]);
        }
        pos >>= 1;
    }
    memcpy(root_out, lvl[0], 16);
}

static void slh_fors_sign(const uint8_t md[25], const uint8_t sks[16], const uint8_t pks[16],
                          uint64_t tree, uint32_t kp, uint8_t *sig_out, uint8_t pk_fors[16]) {
    uint32_t indices[33];
    uint8_t roots[33 * 16], adrs[32];
    slh_fors_indices(md, indices);
    for (uint32_t i = 0; i < 33; i++) {
        slh_fors_sign_tree(sks, pks, tree, kp, i, indices[i], sig_out + i * 7u * 16u,
                           roots + i * 16u);
    }
    slh_adrs(adrs, 0, tree, 4, kp, 0, 0);
    slh_h(pks, adrs, roots, sizeof(roots), pk_fors);
}

static void slh_fors_pk_from_sig(const uint8_t *sig_fors, const uint8_t md[25],
                                 const uint8_t pks[16], uint64_t tree, uint32_t kp,
                                 uint8_t pk_fors[16]) {
    uint32_t indices[33];
    uint8_t roots[33 * 16], adrs[32], node[16], cat[32];
    slh_fors_indices(md, indices);
    size_t off = 0;
    for (uint32_t i = 0; i < 33; i++) {
        uint32_t leaf_idx = indices[i];
        uint32_t idx = i * 64u + leaf_idx;
        slh_adrs(adrs, 0, tree, 3, kp, 0, idx);
        slh_h(pks, adrs, sig_fors + off, 16, node);
        off += 16;
        for (uint32_t h = 1; h <= 6; h++) {
            if (((leaf_idx >> (h - 1u)) & 1u) == 0u) {
                memcpy(cat, node, 16);
                memcpy(cat + 16, sig_fors + off, 16);
            } else {
                memcpy(cat, sig_fors + off, 16);
                memcpy(cat + 16, node, 16);
            }
            off += 16;
            idx >>= 1;
            slh_adrs(adrs, 0, tree, 3, kp, h, idx);
            slh_h(pks, adrs, cat, 32, node);
        }
        memcpy(roots + i * 16u, node, 16);
    }
    slh_adrs(adrs, 0, tree, 4, kp, 0, 0);
    slh_h(pks, adrs, roots, sizeof(roots), pk_fors);
}

static void slh_xmss_root(const uint8_t sks[16], const uint8_t pks[16], uint32_t layer,
                          uint64_t tree, uint8_t root[16], uint8_t leaves[8][16]) {
    uint8_t adrs[32], sk_i[16], wbuf[35 * 16];
    for (uint32_t kp = 0; kp < 8; kp++) {
        for (uint32_t i = 0; i < 35; i++) {
            slh_adrs(adrs, layer, tree, 5, kp, i, 0);
            slh_h(pks, adrs, sks, 16, sk_i);
            slh_adrs(adrs, layer, tree, 0, kp, i, 0);
            slh_chain(sk_i, 0, 15, pks, adrs, wbuf + 16 * i);
        }
        slh_adrs(adrs, layer, tree, 1, kp, 0, 0);
        slh_h(pks, adrs, wbuf, sizeof(wbuf), leaves[kp]);
    }
    uint8_t lvl[8][16], nxt[8][16], cat[32];
    memcpy(lvl, leaves, sizeof(lvl));
    for (uint32_t h = 1, cnt = 4; h <= 3; h++, cnt >>= 1) {
        for (uint32_t i = 0; i < cnt; i++) {
            memcpy(cat, lvl[2 * i], 16);
            memcpy(cat + 16, lvl[2 * i + 1], 16);
            slh_adrs(adrs, layer, tree, 2, 0, h, i);
            slh_h(pks, adrs, cat, 32, nxt[i]);
        }
        memcpy(lvl, nxt, cnt * 16);
    }
    memcpy(root, lvl[0], 16);
}

static void prpl_slh_dsa_128f_keygen(const uint8_t sks[16], const uint8_t skp[16],
                                     const uint8_t pks[16], uint8_t pk[32], uint8_t sk[64]) {
    uint8_t root[16], leaves[8][16];
    slh_xmss_root(sks, pks, 21, 0, root, leaves);
    memcpy(pk, pks, 16);
    memcpy(pk + 16, root, 16);
    memcpy(sk, sks, 16);
    memcpy(sk + 16, skp, 16);
    memcpy(sk + 32, pks, 16);
    memcpy(sk + 48, root, 16);
}

static void prpl_slh_dsa_128f_sign(const uint8_t sk[64], const uint8_t *msg, size_t mlen,
                                   uint8_t *sig) {
    const uint8_t *sks = sk, *skp = sk + 16, *pks = sk + 32, *pkr = sk + 48;
    uint8_t dig[34], cur[16], adrs[32], sk_i[16], dig_w[35], root[16], leaves[8][16], lvl[8][16],
        nxt[8][16], cat[32];
    prpl_slice_t rp[3] = {{skp, 16}, {pks, 16}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, rp, 3, sig, 16);
    prpl_slice_t dp[4] = {{sig, 16}, {pks, 16}, {pkr, 16}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, dp, 4, dig, 34);
    uint64_t tree = 0;
    for (int i = 0; i < 8; i++) {
        tree = (tree << 8) | dig[25 + i];
    }
    tree &= (1ULL << 63) - 1ULL;
    uint32_t leaf = dig[33] & 7u;
    size_t off = 16;
    slh_fors_sign(dig, sks, pks, tree, leaf, sig + off, cur);
    off += 33u * 7u * 16u;
    for (uint32_t layer = 0; layer < 22; layer++) {
        slh_wots_digits(cur, dig_w);
        for (uint32_t i = 0; i < 35; i++) {
            slh_adrs(adrs, layer, tree, 5, leaf, i, 0);
            slh_h(pks, adrs, sks, 16, sk_i);
            slh_adrs(adrs, layer, tree, 0, leaf, i, 0);
            slh_chain(sk_i, 0, dig_w[i], pks, adrs, sig + off);
            off += 16;
        }
        slh_xmss_root(sks, pks, layer, tree, root, leaves);
        memcpy(lvl, leaves, sizeof(lvl));
        uint32_t idx = leaf;
        for (uint32_t h = 0, cnt = 4; h < 3; h++, cnt >>= 1) {
            memcpy(sig + off, lvl[idx ^ 1u], 16);
            off += 16;
            for (uint32_t j = 0; j < cnt; j++) {
                memcpy(cat, lvl[2 * j], 16);
                memcpy(cat + 16, lvl[2 * j + 1], 16);
                slh_adrs(adrs, layer, tree, 2, 0, h + 1, j);
                slh_h(pks, adrs, cat, 32, nxt[j]);
            }
            memcpy(lvl, nxt, cnt * 16);
            idx >>= 1;
        }
        memcpy(cur, root, 16);
        leaf = (uint32_t)(tree & 7u);
        tree >>= 3;
    }
}

static bool prpl_slh_dsa_128f_verify(const uint8_t pk[32], const uint8_t *msg, size_t mlen,
                                     const uint8_t *sig, size_t slen) {
    if (slen != PRPL_SLH_SIG_LEN) {
        return false;
    }
    const uint8_t *pks = pk, *pkr = pk + 16;
    uint8_t dig[34], cur[16], adrs[32], dig_w[35], wbuf[35 * 16], node[16], cat[32];
    prpl_slice_t dp[4] = {{sig, 16}, {pks, 16}, {pkr, 16}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, dp, 4, dig, 34);
    uint64_t tree = 0;
    for (int i = 0; i < 8; i++) {
        tree = (tree << 8) | dig[25 + i];
    }
    tree &= (1ULL << 63) - 1ULL;
    uint32_t leaf = dig[33] & 7u;
    size_t off = 16;
    slh_fors_pk_from_sig(sig + off, dig, pks, tree, leaf, cur);
    off += 33u * 7u * 16u;
    for (uint32_t layer = 0; layer < 22; layer++) {
        slh_wots_digits(cur, dig_w);
        for (uint32_t i = 0; i < 35; i++) {
            slh_adrs(adrs, layer, tree, 0, leaf, i, 0);
            slh_chain(sig + off, dig_w[i], 15u - dig_w[i], pks, adrs, wbuf + 16 * i);
            off += 16;
        }
        slh_adrs(adrs, layer, tree, 1, leaf, 0, 0);
        slh_h(pks, adrs, wbuf, sizeof(wbuf), node);
        uint32_t idx = leaf;
        for (uint32_t h = 1; h <= 3; h++) {
            if ((idx & 1u) == 0u) {
                memcpy(cat, node, 16);
                memcpy(cat + 16, sig + off, 16);
            } else {
                memcpy(cat, sig + off, 16);
                memcpy(cat + 16, node, 16);
            }
            off += 16;
            idx >>= 1;
            slh_adrs(adrs, layer, tree, 2, 0, h, idx);
            slh_h(pks, adrs, cat, 32, node);
        }
        memcpy(cur, node, 16);
        leaf = (uint32_t)(tree & 7u);
        tree >>= 3;
    }
    return prpl_pqc_ct_eq(cur, pkr, 16);
}

#if !defined(PRPL_PQC_STANDALONE)
static prpl_val_t pv_pqc_hash_call(const char *method, const char *a0, int argc,
                                   const prpl_val_t *argv) {
    bool is_256 = strcmp(method, "sha3_256") == 0;
    bool is_512 = strcmp(method, "sha3_512") == 0;
    bool is_x128 = strcmp(method, "shake128") == 0;
    bool is_x256 = strcmp(method, "shake256") == 0;
    if (!is_256 && !is_512 && !is_x128 && !is_x256) {
        return pv_null();
    }
    uint8_t *raw = NULL;
    size_t rlen = 0u;
    if (!pv_proto_hex_alloc(a0, &raw, &rlen)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t res = pv_null();
    if (is_256) {
        uint8_t o[32];
        prpl_sha3_256(raw, rlen, o);
        res = pv_crypto_to_hex(o, 32u);
    } else if (is_512) {
        uint8_t o[64];
        prpl_sha3_512(raw, rlen, o);
        res = pv_crypto_to_hex(o, 64u);
    } else {
        int64_t n = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : -1;
        if (n < 0 || n > 65536) {
            free(raw);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint8_t *o = (uint8_t *)malloc(n > 0 ? (size_t)n : 1u);
        if (!o) {
            free(raw);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        if (is_x128) {
            prpl_shake128(raw, rlen, o, (size_t)n);
        } else {
            prpl_shake256(raw, rlen, o, (size_t)n);
        }
        res = pv_crypto_to_hex(o, (size_t)n);
        free(o);
    }
    free(raw);
    return res;
}

static prpl_val_t pv_pqc_kem_call(const char *method, const char *a0, const char *a1) {
    if (strcmp(method, "mlkem768_keygen") == 0) {
        uint8_t d[32], z[32];
        if (!pv_hex_exact(a0, d, 32u) || !pv_hex_exact(a1, z, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint8_t ek[PRPL_MLKEM768_EK_LEN], dk[PRPL_MLKEM768_DK_LEN];
        prpl_mlkem768_keygen(d, z, ek, dk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ek", pv_crypto_to_hex(ek, PRPL_MLKEM768_EK_LEN));
        pv_rec_set_mut(rec.as.rec, "dk", pv_crypto_to_hex(dk, PRPL_MLKEM768_DK_LEN));
        return rec;
    }
    if (strcmp(method, "mlkem768_encaps") == 0) {
        uint8_t ek[PRPL_MLKEM768_EK_LEN], m[32], ct[PRPL_MLKEM768_CT_LEN], ss[32];
        if (!pv_hex_exact(a0, ek, PRPL_MLKEM768_EK_LEN) || !pv_hex_exact(a1, m, 32u) ||
            !prpl_mlkem768_encaps(ek, m, ct, ss)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ct", pv_crypto_to_hex(ct, PRPL_MLKEM768_CT_LEN));
        pv_rec_set_mut(rec.as.rec, "ss", pv_crypto_to_hex(ss, 32u));
        return rec;
    }
    if (strcmp(method, "mlkem768_decaps") == 0) {
        uint8_t dk[PRPL_MLKEM768_DK_LEN], ct[PRPL_MLKEM768_CT_LEN], ss[32];
        if (!pv_hex_exact(a0, dk, PRPL_MLKEM768_DK_LEN) ||
            !pv_hex_exact(a1, ct, PRPL_MLKEM768_CT_LEN) || !prpl_mlkem768_decaps(dk, ct, ss)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_crypto_to_hex(ss, 32u);
    }
    return pv_null();
}

static prpl_val_t pv_pqc_dsa_call(const char *method, const char *a0, const char *a1,
                                  const char *a2) {
    if (strcmp(method, "mldsa65_keygen") == 0) {
        uint8_t seed[32];
        if (!pv_hex_exact(a0, seed, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint8_t *pk = (uint8_t *)malloc(PRPL_MLDSA65_PK_LEN);
        uint8_t *sk = (uint8_t *)malloc(PRPL_MLDSA65_SK_LEN);
        if (!pk || !sk) {
            free(pk);
            free(sk);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_mldsa65_keygen(seed, pk, sk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "pk", pv_crypto_to_hex(pk, PRPL_MLDSA65_PK_LEN));
        pv_rec_set_mut(rec.as.rec, "sk", pv_crypto_to_hex(sk, PRPL_MLDSA65_SK_LEN));
        free(pk);
        free(sk);
        return rec;
    }
    if (strcmp(method, "mldsa65_sign") == 0) {
        uint8_t *sk = (uint8_t *)malloc(PRPL_MLDSA65_SK_LEN);
        uint8_t *sig = (uint8_t *)malloc(PRPL_MLDSA65_SIG_LEN);
        bool ok = sk && sig && pv_hex_exact(a0, sk, PRPL_MLDSA65_SK_LEN) &&
                  prpl_mldsa65_sign(sk, (const uint8_t *)a1, strlen(a1), sig);
        prpl_val_t res = ok ? pv_crypto_to_hex(sig, PRPL_MLDSA65_SIG_LEN)
                            : pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        free(sk);
        free(sig);
        return res;
    }
    if (strcmp(method, "mldsa65_verify") == 0) {
        uint8_t *pk = NULL, *sig = NULL;
        size_t pklen = 0u, siglen = 0u;
        if (!pv_proto_hex_alloc(a0, &pk, &pklen) || !pv_proto_hex_alloc(a2, &sig, &siglen)) {
            free(pk);
            free(sig);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        bool ok = pklen == PRPL_MLDSA65_PK_LEN && siglen == PRPL_MLDSA65_SIG_LEN &&
                  prpl_mldsa65_verify(pk, (const uint8_t *)a1, strlen(a1), sig);
        free(pk);
        free(sig);
        return pv_bool(ok);
    }
    return pv_null();
}

static prpl_val_t pv_pqc_slh_call(const char *method, const char *a0, const char *a1,
                                  const char *a2) {
    if (strcmp(method, "slh_dsa_keygen") == 0) {
        uint8_t s1[16], s2[16], s3[16], pk[32], sk[64];
        if (!pv_hex_exact(a0, s1, 16u) || !pv_hex_exact(a1, s2, 16u) ||
            !pv_hex_exact(a2, s3, 16u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_slh_dsa_128f_keygen(s1, s2, s3, pk, sk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "pk", pv_crypto_to_hex(pk, 32u));
        pv_rec_set_mut(rec.as.rec, "sk", pv_crypto_to_hex(sk, 64u));
        return rec;
    }
    if (strcmp(method, "slh_dsa_sign") == 0) {
        uint8_t sk[64];
        if (!pv_hex_exact(a0, sk, 64u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint8_t *sig = (uint8_t *)malloc(PRPL_SLH_SIG_LEN);
        if (!sig) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_slh_dsa_128f_sign(sk, (const uint8_t *)a1, strlen(a1), sig);
        prpl_val_t res = pv_crypto_to_hex(sig, PRPL_SLH_SIG_LEN);
        free(sig);
        return res;
    }
    if (strcmp(method, "slh_dsa_verify") == 0) {
        uint8_t pk[32];
        uint8_t *sig = NULL;
        size_t slen = 0u;
        if (!pv_hex_exact(a0, pk, 32u) || !pv_proto_hex_alloc(a2, &sig, &slen)) {
            free(sig);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        bool ok = prpl_slh_dsa_128f_verify(pk, (const uint8_t *)a1, strlen(a1), sig, slen);
        free(sig);
        return pv_bool(ok);
    }
    return pv_null();
}

static prpl_val_t pv_std_pqc(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
    prpl_val_t r = pv_pqc_hash_call(method, a0, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_pqc_kem_call(method, a0, a1);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_pqc_dsa_call(method, a0, a1, a2);
    if (r.tag != PV_NULL) {
        return r;
    }
    return pv_pqc_slh_call(method, a0, a1, a2);
}
#endif
#endif
