/* Pure-MIT ISO C11 FIPS 205 SLH-DSA-SHAKE-128f/256f, NIST SP 800-208 LMS-SHA256/192,
 * and PRPL std/pqc runtime bindings. */
#if !defined(PRPL_EMBEDDED_NO_STD)

typedef struct {
    size_t n;
    size_t wots_len;
    uint32_t d;
    uint32_t hp;
    size_t fors_k;
    size_t fors_a;
    size_t m_len;
    size_t md_len;
    uint64_t tree_mask;
    size_t sig_len;
} prpl_slh_params_t;

static const prpl_slh_params_t PRPL_SLH128F = {
    16u, 35u, 22u, 3u, 33u, 6u, 34u, 25u, (1ULL << 63) - 1ULL, PRPL_SLH_SIG_LEN};
static const prpl_slh_params_t PRPL_SLH256F = {32u, 67u, 17u, 4u,         35u,
                                               9u,  49u, 40u, UINT64_MAX, PRPL_SLH256F_SIG_LEN};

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

static void slh_h_p(size_t n, const uint8_t *pks, const uint8_t adrs[32], const uint8_t *inp,
                    size_t ilen, uint8_t *out) {
    prpl_slice_t p[3] = {{pks, n}, {adrs, 32}, {inp, ilen}};
    prpl_keccak_sponge(136, 0x1f, p, 3, out, n);
}

static void slh_chain_p(size_t n, const uint8_t *x, uint32_t start, uint32_t steps,
                        const uint8_t *pks, uint8_t adrs[32], uint8_t *out) {
    memcpy(out, x, n);
    for (uint32_t i = start; i < start + steps; i++) {
        slh_be32(adrs + 28, i);
        slh_h_p(n, pks, adrs, out, n, out);
    }
}

static void slh_wots_digits_p(size_t n, const uint8_t *msg, uint8_t *d) {
    uint32_t cs = 0;
    for (size_t i = 0; i < n; i++) {
        d[2 * i] = msg[i] >> 4;
        d[2 * i + 1] = msg[i] & 0x0fu;
        cs += 30u - d[2 * i] - d[2 * i + 1];
    }
    d[2 * n] = (uint8_t)((cs >> 8) & 0x0fu);
    d[2 * n + 1] = (uint8_t)((cs >> 4) & 0x0fu);
    d[2 * n + 2] = (uint8_t)(cs & 0x0fu);
}

static void slh_fors_indices_p(prpl_slh_params_t p, const uint8_t *md, uint32_t *out) {
    size_t bit_in = 0, bits = 0;
    uint32_t total = 0, mask = (1u << p.fors_a) - 1u;
    for (size_t i = 0; i < p.fors_k; i++) {
        while (bits < p.fors_a) {
            total = (total << 8) | md[bit_in++];
            bits += 8;
        }
        bits -= p.fors_a;
        out[i] = (total >> bits) & mask;
    }
}

static void slh_fors_sign_tree_p(prpl_slh_params_t p, const uint8_t *sks, const uint8_t *pks,
                                 uint64_t tree, uint32_t kp, uint32_t tree_idx, uint32_t leaf_idx,
                                 uint8_t *sig_out, uint8_t *root_out) {
    uint32_t t_leaves = 1u << p.fors_a;
    uint8_t adrs[32], sk_val[32], cat[64];
    uint8_t *lvl = (uint8_t *)malloc((size_t)t_leaves * p.n);
    if (!lvl) {
        return;
    }
    uint32_t base = tree_idx * t_leaves;
    for (uint32_t i = 0; i < t_leaves; i++) {
        uint32_t idx = base + i;
        slh_adrs(adrs, 0, tree, 6, kp, 0, idx);
        slh_h_p(p.n, pks, adrs, sks, p.n, sk_val);
        if (i == leaf_idx) {
            memcpy(sig_out, sk_val, p.n);
        }
        slh_adrs(adrs, 0, tree, 3, kp, 0, idx);
        slh_h_p(p.n, pks, adrs, sk_val, p.n, lvl + (size_t)i * p.n);
    }
    prpl_pqc_zeroize(sk_val, sizeof(sk_val));
    uint32_t cur_len = t_leaves, pos = leaf_idx, base_lvl = base;
    for (uint32_t h = 0; h < (uint32_t)p.fors_a; h++) {
        memcpy(sig_out + p.n * (size_t)(h + 1u), lvl + (size_t)(pos ^ 1u) * p.n, p.n);
        cur_len >>= 1;
        base_lvl >>= 1;
        for (uint32_t j = 0; j < cur_len; j++) {
            memcpy(cat, lvl + (size_t)(2u * j) * p.n, p.n);
            memcpy(cat + p.n, lvl + (size_t)(2u * j + 1u) * p.n, p.n);
            slh_adrs(adrs, 0, tree, 3, kp, h + 1u, base_lvl + j);
            slh_h_p(p.n, pks, adrs, cat, 2u * p.n, lvl + (size_t)j * p.n);
        }
        pos >>= 1;
    }
    memcpy(root_out, lvl, p.n);
    free(lvl);
}

static void slh_fors_sign_p(prpl_slh_params_t p, const uint8_t *md, const uint8_t *sks,
                            const uint8_t *pks, uint64_t tree, uint32_t kp, uint8_t *sig_out,
                            uint8_t *pk_fors) {
    uint32_t indices[35];
    uint8_t roots[35 * 32], adrs[32];
    slh_fors_indices_p(p, md, indices);
    size_t step = (1u + p.fors_a) * p.n;
    for (uint32_t i = 0; i < (uint32_t)p.fors_k; i++) {
        slh_fors_sign_tree_p(p, sks, pks, tree, kp, i, indices[i], sig_out + (size_t)i * step,
                             roots + (size_t)i * p.n);
    }
    slh_adrs(adrs, 0, tree, 4, kp, 0, 0);
    slh_h_p(p.n, pks, adrs, roots, p.fors_k * p.n, pk_fors);
}

static void slh_fors_pk_from_sig_p(prpl_slh_params_t p, const uint8_t *sig_fors, const uint8_t *md,
                                   const uint8_t *pks, uint64_t tree, uint32_t kp,
                                   uint8_t *pk_fors) {
    uint32_t indices[35], t_leaves = 1u << p.fors_a;
    uint8_t roots[35 * 32], adrs[32], node[32], cat[64];
    slh_fors_indices_p(p, md, indices);
    size_t off = 0;
    for (uint32_t i = 0; i < (uint32_t)p.fors_k; i++) {
        uint32_t leaf_idx = indices[i], idx = i * t_leaves + leaf_idx;
        slh_adrs(adrs, 0, tree, 3, kp, 0, idx);
        slh_h_p(p.n, pks, adrs, sig_fors + off, p.n, node);
        off += p.n;
        for (uint32_t h = 1; h <= (uint32_t)p.fors_a; h++) {
            if (((leaf_idx >> (h - 1u)) & 1u) == 0u) {
                memcpy(cat, node, p.n);
                memcpy(cat + p.n, sig_fors + off, p.n);
            } else {
                memcpy(cat, sig_fors + off, p.n);
                memcpy(cat + p.n, node, p.n);
            }
            off += p.n;
            idx >>= 1;
            slh_adrs(adrs, 0, tree, 3, kp, h, idx);
            slh_h_p(p.n, pks, adrs, cat, 2u * p.n, node);
        }
        memcpy(roots + (size_t)i * p.n, node, p.n);
    }
    slh_adrs(adrs, 0, tree, 4, kp, 0, 0);
    slh_h_p(p.n, pks, adrs, roots, p.fors_k * p.n, pk_fors);
}

static void slh_xmss_root_p(prpl_slh_params_t p, const uint8_t *sks, const uint8_t *pks,
                            uint32_t layer, uint64_t tree, uint8_t *root, uint8_t leaves[16][32]) {
    uint32_t n_leaves = 1u << p.hp;
    uint8_t adrs[32], sk_i[32], wbuf[67 * 32], lvl[16][32], nxt[16][32], cat[64];
    for (uint32_t kp = 0; kp < n_leaves; kp++) {
        for (uint32_t i = 0; i < (uint32_t)p.wots_len; i++) {
            slh_adrs(adrs, layer, tree, 5, kp, i, 0);
            slh_h_p(p.n, pks, adrs, sks, p.n, sk_i);
            slh_adrs(adrs, layer, tree, 0, kp, i, 0);
            slh_chain_p(p.n, sk_i, 0, 15, pks, adrs, wbuf + p.n * (size_t)i);
        }
        slh_adrs(adrs, layer, tree, 1, kp, 0, 0);
        slh_h_p(p.n, pks, adrs, wbuf, p.wots_len * p.n, leaves[kp]);
    }
    prpl_pqc_zeroize(sk_i, sizeof(sk_i));
    memcpy(lvl, leaves, sizeof(lvl));
    for (uint32_t h = 1, cnt = n_leaves >> 1; h <= p.hp; h++, cnt >>= 1) {
        for (uint32_t i = 0; i < cnt; i++) {
            memcpy(cat, lvl[2 * i], p.n);
            memcpy(cat + p.n, lvl[2 * i + 1], p.n);
            slh_adrs(adrs, layer, tree, 2, 0, h, i);
            slh_h_p(p.n, pks, adrs, cat, 2u * p.n, nxt[i]);
        }
        memcpy(lvl, nxt, cnt * sizeof(lvl[0]));
    }
    memcpy(root, lvl[0], p.n);
}

static void prpl_slh_keygen_p(prpl_slh_params_t p, const uint8_t *sks, const uint8_t *skp,
                              const uint8_t *pks, uint8_t *pk, uint8_t *sk) {
    uint8_t root[32], leaves[16][32];
    slh_xmss_root_p(p, sks, pks, p.d - 1u, 0, root, leaves);
    memcpy(pk, pks, p.n);
    memcpy(pk + p.n, root, p.n);
    memcpy(sk, sks, p.n);
    memcpy(sk + p.n, skp, p.n);
    memcpy(sk + 2u * p.n, pks, p.n);
    memcpy(sk + 3u * p.n, root, p.n);
}

static void prpl_slh_sign_p(prpl_slh_params_t p, const uint8_t *sk, const uint8_t *msg, size_t mlen,
                            uint8_t *sig) {
    const uint8_t *sks = sk, *skp = sk + p.n, *pks = sk + 2u * p.n, *pkr = sk + 3u * p.n;
    uint8_t dig[49], cur[32], adrs[32], sk_i[32], dig_w[67], root[32], leaves[16][32], lvl[16][32],
        nxt[16][32], cat[64];
    prpl_slice_t rp[3] = {{skp, p.n}, {pks, p.n}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, rp, 3, sig, p.n);
    prpl_slice_t dp[4] = {{sig, p.n}, {pks, p.n}, {pkr, p.n}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, dp, 4, dig, p.m_len);
    uint64_t tree = 0;
    for (int i = 0; i < 8; i++) {
        tree = (tree << 8) | dig[p.md_len + (size_t)i];
    }
    tree &= p.tree_mask;
    uint32_t leaf_mask = (1u << p.hp) - 1u;
    uint32_t leaf = dig[p.md_len + 8u] & leaf_mask;
    size_t off = p.n;
    slh_fors_sign_p(p, dig, sks, pks, tree, leaf, sig + off, cur);
    off += p.fors_k * (1u + p.fors_a) * p.n;
    for (uint32_t layer = 0; layer < p.d; layer++) {
        slh_wots_digits_p(p.n, cur, dig_w);
        for (uint32_t i = 0; i < (uint32_t)p.wots_len; i++) {
            slh_adrs(adrs, layer, tree, 5, leaf, i, 0);
            slh_h_p(p.n, pks, adrs, sks, p.n, sk_i);
            slh_adrs(adrs, layer, tree, 0, leaf, i, 0);
            slh_chain_p(p.n, sk_i, 0, dig_w[i], pks, adrs, sig + off);
            off += p.n;
        }
        slh_xmss_root_p(p, sks, pks, layer, tree, root, leaves);
        memcpy(lvl, leaves, sizeof(lvl));
        uint32_t idx = leaf, cnt = (1u << p.hp) >> 1;
        for (uint32_t h = 0; h < p.hp; h++, cnt >>= 1) {
            memcpy(sig + off, lvl[idx ^ 1u], p.n);
            off += p.n;
            for (uint32_t j = 0; j < cnt; j++) {
                memcpy(cat, lvl[2 * j], p.n);
                memcpy(cat + p.n, lvl[2 * j + 1], p.n);
                slh_adrs(adrs, layer, tree, 2, 0, h + 1, j);
                slh_h_p(p.n, pks, adrs, cat, 2u * p.n, nxt[j]);
            }
            memcpy(lvl, nxt, cnt * sizeof(lvl[0]));
            idx >>= 1;
        }
        memcpy(cur, root, p.n);
        leaf = (uint32_t)(tree & leaf_mask);
        tree >>= p.hp;
    }
    prpl_pqc_zeroize(sk_i, sizeof(sk_i));
}

static bool prpl_slh_verify_p(prpl_slh_params_t p, const uint8_t *pk, const uint8_t *msg,
                              size_t mlen, const uint8_t *sig, size_t slen) {
    if (slen != p.sig_len) {
        return false;
    }
    const uint8_t *pks = pk, *pkr = pk + p.n;
    uint8_t dig[49], cur[32], adrs[32], dig_w[67], wbuf[67 * 32], node[32], cat[64];
    prpl_slice_t dp[4] = {{sig, p.n}, {pks, p.n}, {pkr, p.n}, {msg, mlen}};
    prpl_keccak_sponge(136, 0x1f, dp, 4, dig, p.m_len);
    uint64_t tree = 0;
    for (int i = 0; i < 8; i++) {
        tree = (tree << 8) | dig[p.md_len + (size_t)i];
    }
    tree &= p.tree_mask;
    uint32_t leaf_mask = (1u << p.hp) - 1u;
    uint32_t leaf = dig[p.md_len + 8u] & leaf_mask;
    size_t off = p.n;
    slh_fors_pk_from_sig_p(p, sig + off, dig, pks, tree, leaf, cur);
    off += p.fors_k * (1u + p.fors_a) * p.n;
    for (uint32_t layer = 0; layer < p.d; layer++) {
        slh_wots_digits_p(p.n, cur, dig_w);
        for (uint32_t i = 0; i < (uint32_t)p.wots_len; i++) {
            slh_adrs(adrs, layer, tree, 0, leaf, i, 0);
            slh_chain_p(p.n, sig + off, dig_w[i], 15u - dig_w[i], pks, adrs,
                        wbuf + p.n * (size_t)i);
            off += p.n;
        }
        slh_adrs(adrs, layer, tree, 1, leaf, 0, 0);
        slh_h_p(p.n, pks, adrs, wbuf, p.wots_len * p.n, node);
        uint32_t idx = leaf;
        for (uint32_t h = 1; h <= p.hp; h++) {
            if ((idx & 1u) == 0u) {
                memcpy(cat, node, p.n);
                memcpy(cat + p.n, sig + off, p.n);
            } else {
                memcpy(cat, sig + off, p.n);
                memcpy(cat + p.n, node, p.n);
            }
            off += p.n;
            idx >>= 1;
            slh_adrs(adrs, layer, tree, 2, 0, h, idx);
            slh_h_p(p.n, pks, adrs, cat, 2u * p.n, node);
        }
        memcpy(cur, node, p.n);
        leaf = (uint32_t)(tree & leaf_mask);
        tree >>= p.hp;
    }
    return prpl_pqc_ct_eq(cur, pkr, p.n);
}

static void prpl_slh_dsa_128f_keygen(const uint8_t sks[16], const uint8_t skp[16],
                                     const uint8_t pks[16], uint8_t pk[32], uint8_t sk[64]) {
    prpl_slh_keygen_p(PRPL_SLH128F, sks, skp, pks, pk, sk);
}
static void prpl_slh_dsa_128f_sign(const uint8_t sk[64], const uint8_t *msg, size_t mlen,
                                   uint8_t *sig) {
    prpl_slh_sign_p(PRPL_SLH128F, sk, msg, mlen, sig);
}
static bool prpl_slh_dsa_128f_verify(const uint8_t pk[32], const uint8_t *msg, size_t mlen,
                                     const uint8_t *sig, size_t slen) {
    return prpl_slh_verify_p(PRPL_SLH128F, pk, msg, mlen, sig, slen);
}

/* ── NIST SP 800-208: Single-Tree LMS-SHA256/192 Verify ──────────────────── */

#if !defined(PRPL_PQC_STANDALONE)
static uint32_t lms_rd32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
}

static void lms_h24_buf(const uint8_t *buf, size_t len, uint8_t out[24]) {
    uint8_t full[32];
    pv_sha256_raw(buf, len, full);
    memcpy(out, full, 24u);
}

static uint8_t lms_coef_c(const uint8_t *s, size_t i, size_t w) {
    size_t per = 8u / w;
    size_t shift = 8u - w * ((i % per) + 1u);
    return (uint8_t)((s[i / per] >> shift) & ((1u << w) - 1u));
}

static bool lms_params_c(uint32_t lms_t, uint32_t ots_t, size_t *h, size_t *w, size_t *u, size_t *p,
                         size_t *ls) {
    if (lms_t < 0x0au || lms_t > 0x0eu) {
        return false;
    }
    *h = (size_t)((lms_t - 0x09u) * 5u);
    if (ots_t == 0x05u) {
        *w = 1u;
        *u = 192u;
        *p = 200u;
        *ls = 7u;
        return true;
    }
    if (ots_t == 0x06u) {
        *w = 2u;
        *u = 96u;
        *p = 101u;
        *ls = 6u;
        return true;
    }
    if (ots_t == 0x07u) {
        *w = 4u;
        *u = 48u;
        *p = 51u;
        *ls = 4u;
        return true;
    }
    if (ots_t == 0x08u) {
        *w = 8u;
        *u = 24u;
        *p = 26u;
        *ls = 0u;
        return true;
    }
    return false;
}

static void lms_climb_tree_c(const uint8_t *id, const uint8_t *path, size_t h, uint32_t node_num,
                             uint8_t node[24]) {
    uint8_t intr_in[70];
    memcpy(intr_in, id, 16u);
    intr_in[20] = 0x83u;
    intr_in[21] = 0x83u;
    for (size_t lvl = 0; lvl < h; lvl++) {
        uint32_t parent = node_num >> 1;
        slh_be32(intr_in + 16, parent);
        const uint8_t *l = (node_num & 1u) ? (path + lvl * 24u) : node;
        const uint8_t *r = (node_num & 1u) ? node : (path + lvl * 24u);
        memcpy(intr_in + 22, l, 24u);
        memcpy(intr_in + 46, r, 24u);
        lms_h24_buf(intr_in, 70u, node);
        node_num = parent;
    }
}

static bool prpl_lms_sha256_192_verify(const uint8_t *pk, size_t pklen, const uint8_t *msg,
                                       size_t mlen, const uint8_t *sig, size_t slen) {
    size_t h = 0, w = 0, u = 0, p = 0, ls = 0;
    if (pklen != 48u || slen < 36u ||
        !lms_params_c(lms_rd32(pk), lms_rd32(pk + 4), &h, &w, &u, &p, &ls)) {
        return false;
    }
    size_t sig_lms_off = 32u + p * 24u;
    uint32_t q = lms_rd32(sig);
    if (slen != sig_lms_off + 4u + h * 24u || lms_rd32(sig + 4) != lms_rd32(pk + 4) ||
        lms_rd32(sig + sig_lms_off) != lms_rd32(pk) || (uint64_t)q >= (1ULL << h)) {
        return false;
    }
    const uint8_t *id = pk + 8;
    uint8_t *qbuf = (uint8_t *)malloc(46u + mlen), *kcin = (uint8_t *)malloc(22u + p * 24u);
    if (!qbuf || !kcin) {
        free(qbuf);
        free(kcin);
        return false;
    }
    memcpy(qbuf, id, 16u);
    slh_be32(qbuf + 16, q);
    qbuf[20] = 0x81u;
    qbuf[21] = 0x81u;
    memcpy(qbuf + 22, sig + 8, 24u);
    if (mlen > 0u) {
        memcpy(qbuf + 46, msg, mlen);
    }
    uint8_t qfull[26];
    lms_h24_buf(qbuf, 46u + mlen, qfull);
    free(qbuf);
    uint16_t ck = 0u, max_d = (uint16_t)((1u << w) - 1u);
    for (size_t i = 0; i < u; i++) {
        ck = (uint16_t)(ck + (max_d - lms_coef_c(qfull, i, w)));
    }
    ck = (uint16_t)(ck << ls);
    qfull[24] = (uint8_t)(ck >> 8);
    qfull[25] = (uint8_t)(ck & 0xffu);
    memcpy(kcin, id, 16u);
    slh_be32(kcin + 16, q);
    kcin[20] = 0x80u;
    kcin[21] = 0x80u;
    uint8_t step_buf[47];
    memcpy(step_buf, id, 16u);
    slh_be32(step_buf + 16, q);
    for (size_t i = 0; i < p; i++) {
        uint8_t tmp[24];
        memcpy(tmp, sig + 32u + i * 24u, 24u);
        step_buf[20] = (uint8_t)(i >> 8);
        step_buf[21] = (uint8_t)(i & 0xffu);
        for (uint8_t j = lms_coef_c(qfull, i, w); j < (uint8_t)max_d; j++) {
            step_buf[22] = j;
            memcpy(step_buf + 23, tmp, 24u);
            lms_h24_buf(step_buf, 47u, tmp);
        }
        memcpy(kcin + 22u + i * 24u, tmp, 24u);
    }
    uint8_t kc[24], leaf_in[46], node[24];
    lms_h24_buf(kcin, 22u + p * 24u, kc);
    free(kcin);
    uint32_t node_num = (1u << h) + q;
    memcpy(leaf_in, id, 16u);
    slh_be32(leaf_in + 16, node_num);
    leaf_in[20] = 0x82u;
    leaf_in[21] = 0x82u;
    memcpy(leaf_in + 22, kc, 24u);
    lms_h24_buf(leaf_in, 46u, node);
    lms_climb_tree_c(id, sig + sig_lms_off + 4u, h, node_num, node);
    return prpl_pqc_ct_eq(node, pk + 24, 24u);
}

static bool prpl_p384_mlkem1024_combine(const uint8_t ss_pq[32], const uint8_t ss_p384[48],
                                        const uint8_t *ct_pq, size_t ct_pq_len,
                                        const uint8_t *ct_p384, size_t ct_p384_len,
                                        const uint8_t *pk_p384, size_t pk_p384_len,
                                        uint8_t out[32]) {
    static const uint8_t zeros[48] = {0};
    static const char dom[] = "PRPL-SP800-227-SecP384r1MLKEM1024";
    if (ct_pq_len != PRPL_MLKEM1024_CT_LEN || !(ct_p384_len == 49u || ct_p384_len == 97u) ||
        !(pk_p384_len == 49u || pk_p384_len == 97u) || prpl_pqc_ct_eq(ss_p384, zeros, 48u)) {
        return false;
    }
    prpl_slice_t parts[6] = {{(const uint8_t *)dom, sizeof(dom) - 1u},
                             {ss_pq, 32u},
                             {ss_p384, 48u},
                             {ct_pq, ct_pq_len},
                             {ct_p384, ct_p384_len},
                             {pk_p384, pk_p384_len}};
    prpl_keccak_sponge(136, 0x06, parts, 6, out, 32);
    return true;
}

static void prpl_x25519_mlkem768_keygen(const uint8_t d[32], const uint8_t z[32],
                                        const uint8_t x_sk[32], uint8_t ek[1216],
                                        uint8_t dk[2464]) {
    static const uint8_t basepoint[32] = {9};
    uint8_t pk_t[32];
    prpl_mlkem768_keygen(d, z, ek, dk);
    prpl_x25519_scalarmult(pk_t, x_sk, basepoint);
    memcpy(ek + PRPL_MLKEM768_EK_LEN, pk_t, 32u);
    memcpy(dk + PRPL_MLKEM768_DK_LEN, x_sk, 32u);
    memcpy(dk + PRPL_MLKEM768_DK_LEN + 32u, pk_t, 32u);
}

static bool prpl_x25519_mlkem768_encaps(const uint8_t ek[1216], const uint8_t m[32],
                                        const uint8_t eph_sk[32], uint8_t ct[1120],
                                        uint8_t ss[32]) {
    static const uint8_t basepoint[32] = {9}, zeros[32] = {0};
    static const char dom[] = "PRPL-SP800-227-X25519MLKEM768";
    uint8_t ss_pq[32], ss_t[32], ct_t[32];
    if (!prpl_mlkem768_encaps(ek, m, ct, ss_pq)) {
        return false;
    }
    prpl_x25519_scalarmult(ct_t, eph_sk, basepoint);
    prpl_x25519_scalarmult(ss_t, eph_sk, ek + PRPL_MLKEM768_EK_LEN);
    if (prpl_pqc_ct_eq(ss_t, zeros, 32u)) {
        prpl_pqc_zeroize(ss_pq, sizeof(ss_pq));
        return false;
    }
    memcpy(ct + PRPL_MLKEM768_CT_LEN, ct_t, 32u);
    prpl_slice_t parts[7] = {{(const uint8_t *)dom, sizeof(dom) - 1u},
                             {ss_pq, 32u},
                             {ss_t, 32u},
                             {ct, PRPL_MLKEM768_CT_LEN},
                             {ct_t, 32u},
                             {ek, PRPL_MLKEM768_EK_LEN},
                             {ek + PRPL_MLKEM768_EK_LEN, 32u}};
    prpl_keccak_sponge(136, 0x06, parts, 7, ss, 32);
    prpl_pqc_zeroize(ss_pq, sizeof(ss_pq));
    prpl_pqc_zeroize(ss_t, sizeof(ss_t));
    return true;
}

static bool prpl_x25519_mlkem768_decaps(const uint8_t dk[2464], const uint8_t ct[1120],
                                        uint8_t ss[32]) {
    static const uint8_t zeros[32] = {0};
    static const char dom[] = "PRPL-SP800-227-X25519MLKEM768";
    uint8_t ss_pq[32], ss_t[32];
    if (!prpl_mlkem768_decaps(dk, ct, ss_pq)) {
        return false;
    }
    prpl_x25519_scalarmult(ss_t, dk + PRPL_MLKEM768_DK_LEN, ct + PRPL_MLKEM768_CT_LEN);
    if (prpl_pqc_ct_eq(ss_t, zeros, 32u)) {
        prpl_pqc_zeroize(ss_pq, sizeof(ss_pq));
        return false;
    }
    prpl_slice_t parts[7] = {{(const uint8_t *)dom, sizeof(dom) - 1u},
                             {ss_pq, 32u},
                             {ss_t, 32u},
                             {ct, PRPL_MLKEM768_CT_LEN},
                             {ct + PRPL_MLKEM768_CT_LEN, 32u},
                             {dk + 1152u, PRPL_MLKEM768_EK_LEN},
                             {dk + PRPL_MLKEM768_DK_LEN + 32u, 32u}};
    prpl_keccak_sponge(136, 0x06, parts, 7, ss, 32);
    prpl_pqc_zeroize(ss_pq, sizeof(ss_pq));
    prpl_pqc_zeroize(ss_t, sizeof(ss_t));
    return true;
}

static int pqc_hex_nib(char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return c - 'a' + 10;
    }
    if (c >= 'A' && c <= 'F') {
        return c - 'A' + 10;
    }
    return -1;
}

static bool pqc_hex_alloc(const char *hex, uint8_t **out, size_t *out_len) {
    if (!hex || !out || !out_len) {
        return false;
    }
    size_t slen = strlen(hex);
    if ((slen & 1u) != 0u) {
        return false;
    }
    size_t n = slen / 2u;
    uint8_t *buf = (uint8_t *)malloc(n > 0u ? n : 1u);
    if (!buf) {
        return false;
    }
    for (size_t i = 0; i < n; i++) {
        int hi = pqc_hex_nib(hex[2u * i]), lo = pqc_hex_nib(hex[2u * i + 1u]);
        if (hi < 0 || lo < 0) {
            free(buf);
            return false;
        }
        buf[i] = (uint8_t)((hi << 4) | lo);
    }
    *out = buf;
    *out_len = n;
    return true;
}

static prpl_val_t pv_pqc_hash_call(const char *method, const char *a0, int argc,
                                   const prpl_val_t *argv) {
    bool is_256 = strcmp(method, "sha3_256") == 0, is_512 = strcmp(method, "sha3_512") == 0;
    bool is_x128 = strcmp(method, "shake128") == 0, is_x256 = strcmp(method, "shake256") == 0;
    if (!is_256 && !is_512 && !is_x128 && !is_x256) {
        return pv_null();
    }
    uint8_t *raw = NULL;
    size_t rlen = 0u;
    if (!pqc_hex_alloc(a0, &raw, &rlen)) {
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
        uint8_t *o = (n >= 0 && n <= 65536) ? (uint8_t *)malloc(n > 0 ? (size_t)n : 1u) : NULL;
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

static prpl_val_t pv_pqc_kem_decaps_op(prpl_kem_params_t p, const char *a0, const char *a1) {
    uint8_t dk[PRPL_MLKEM1024_DK_LEN], ct[PRPL_MLKEM1024_CT_LEN], ss[32];
    bool ok = pv_hex_exact(a0, dk, p.dk_len) && pv_hex_exact(a1, ct, p.ct_len) &&
              prpl_mlkem_decaps_p(p, dk, ct, ss);
    prpl_val_t out =
        ok ? pv_crypto_to_hex(ss, 32u) : pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    prpl_pqc_zeroize(dk, sizeof(dk));
    prpl_pqc_zeroize(ss, sizeof(ss));
    return out;
}

static prpl_val_t pv_pqc_kem_call(const char *method, const char *a0, const char *a1) {
    bool is768 = strncmp(method, "mlkem768_", 9) == 0;
    bool is1024 = strncmp(method, "mlkem1024_", 10) == 0;
    if (!is768 && !is1024) {
        return pv_null();
    }
    prpl_kem_params_t p = is768 ? PRPL_KEM768 : PRPL_KEM1024;
    const char *op = is768 ? method + 9 : method + 10;
    if (strcmp(op, "decaps") == 0) {
        return pv_pqc_kem_decaps_op(p, a0, a1);
    }
    if (strcmp(op, "keygen") == 0) {
        uint8_t d[32], z[32], ek[PRPL_MLKEM1024_EK_LEN], dk[PRPL_MLKEM1024_DK_LEN];
        if (!pv_hex_exact(a0, d, 32u) || !pv_hex_exact(a1, z, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_mlkem_keygen_p(p, d, z, ek, dk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ek", pv_crypto_to_hex(ek, p.ek_len));
        pv_rec_set_mut(rec.as.rec, "dk", pv_crypto_to_hex(dk, p.dk_len));
        prpl_pqc_zeroize(dk, sizeof(dk));
        return rec;
    }
    if (strcmp(op, "encaps") == 0) {
        uint8_t ek[PRPL_MLKEM1024_EK_LEN], m[32], ct[PRPL_MLKEM1024_CT_LEN], ss[32];
        if (!pv_hex_exact(a0, ek, p.ek_len) || !pv_hex_exact(a1, m, 32u) ||
            !prpl_mlkem_encaps_p(p, ek, m, ct, ss)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ct", pv_crypto_to_hex(ct, p.ct_len));
        pv_rec_set_mut(rec.as.rec, "ss", pv_crypto_to_hex(ss, 32u));
        prpl_pqc_zeroize(ss, sizeof(ss));
        return rec;
    }
    return pv_null();
}

static prpl_val_t pv_pqc_p384_combine_op(int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "", *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "", *a3 = argc > 3 ? pv_to_str(argv[3]) : "";
    const char *a4 = argc > 4 ? pv_to_str(argv[4]) : "";
    uint8_t spq[32], sp384[48], out[32], *ctpq = NULL, *ctp384 = NULL, *pkp384 = NULL;
    size_t lpq = 0, lc3 = 0, lp3 = 0;
    bool ok = pv_hex_exact(a0, spq, 32u) && pv_hex_exact(a1, sp384, 48u) &&
              pqc_hex_alloc(a2, &ctpq, &lpq) && pqc_hex_alloc(a3, &ctp384, &lc3) &&
              pqc_hex_alloc(a4, &pkp384, &lp3) &&
              prpl_p384_mlkem1024_combine(spq, sp384, ctpq, lpq, ctp384, lc3, pkp384, lp3, out);
    free(ctpq);
    free(ctp384);
    free(pkp384);
    prpl_val_t res =
        ok ? pv_crypto_to_hex(out, 32u) : pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    prpl_pqc_zeroize(spq, sizeof(spq));
    prpl_pqc_zeroize(sp384, sizeof(sp384));
    prpl_pqc_zeroize(out, sizeof(out));
    return res;
}

static prpl_val_t pv_pqc_x25519_enc_dec(const char *method, const char *a0, const char *a1,
                                        const char *a2) {
    if (strcmp(method, "x25519_mlkem768_encaps") == 0) {
        uint8_t ek[PRPL_X25519_MLKEM768_EK_LEN], m[32], eph[32], ct[PRPL_X25519_MLKEM768_CT_LEN],
            ss[32];
        if (!pv_hex_exact(a0, ek, sizeof(ek)) || !pv_hex_exact(a1, m, 32u) ||
            !pv_hex_exact(a2, eph, 32u) || !prpl_x25519_mlkem768_encaps(ek, m, eph, ct, ss)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ct", pv_crypto_to_hex(ct, sizeof(ct)));
        pv_rec_set_mut(rec.as.rec, "ss", pv_crypto_to_hex(ss, 32u));
        prpl_pqc_zeroize(ss, sizeof(ss));
        return rec;
    }
    uint8_t dk[PRPL_X25519_MLKEM768_DK_LEN], ct[PRPL_X25519_MLKEM768_CT_LEN], ss[32];
    bool ok = pv_hex_exact(a0, dk, sizeof(dk)) && pv_hex_exact(a1, ct, sizeof(ct)) &&
              prpl_x25519_mlkem768_decaps(dk, ct, ss);
    prpl_val_t out =
        ok ? pv_crypto_to_hex(ss, 32u) : pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    prpl_pqc_zeroize(dk, sizeof(dk));
    prpl_pqc_zeroize(ss, sizeof(ss));
    return out;
}

static prpl_val_t pv_pqc_hybrid_call(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "p384_mlkem1024_combine") == 0) {
        return pv_pqc_p384_combine_op(argc, argv);
    }
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "", *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
    if (strcmp(method, "x25519_mlkem768_keygen") == 0) {
        uint8_t d[32], z[32], x[32], ek[PRPL_X25519_MLKEM768_EK_LEN],
            dk[PRPL_X25519_MLKEM768_DK_LEN];
        if (!pv_hex_exact(a0, d, 32u) || !pv_hex_exact(a1, z, 32u) || !pv_hex_exact(a2, x, 32u)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_x25519_mlkem768_keygen(d, z, x, ek, dk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "ek", pv_crypto_to_hex(ek, sizeof(ek)));
        pv_rec_set_mut(rec.as.rec, "dk", pv_crypto_to_hex(dk, sizeof(dk)));
        prpl_pqc_zeroize(dk, sizeof(dk));
        return rec;
    }
    if (strcmp(method, "x25519_mlkem768_encaps") == 0 ||
        strcmp(method, "x25519_mlkem768_decaps") == 0) {
        return pv_pqc_x25519_enc_dec(method, a0, a1, a2);
    }
    return pv_null();
}

static prpl_val_t pv_pqc_dsa_keygen_op(prpl_dsa_params_t dp, const char *a0) {
    uint8_t seed[32];
    if (!pv_hex_exact(a0, seed, 32u)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *pk = (uint8_t *)malloc(dp.pk_len), *sk = (uint8_t *)malloc(dp.sk_len);
    if (!pk || !sk) {
        free(pk);
        free(sk);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_mldsa_keygen_p(dp, seed, pk, sk);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "pk", pv_crypto_to_hex(pk, dp.pk_len));
    pv_rec_set_mut(rec.as.rec, "sk", pv_crypto_to_hex(sk, dp.sk_len));
    prpl_pqc_zeroize(sk, dp.sk_len);
    free(pk);
    free(sk);
    return rec;
}

static prpl_val_t pv_pqc_dsa_sign_op(prpl_dsa_params_t dp, const char *a0, const char *a1,
                                     const char *a2) {
    uint8_t *sk = (uint8_t *)malloc(dp.sk_len), *sig = (uint8_t *)malloc(dp.sig_len);
    bool ok = sk && sig && pv_hex_exact(a0, sk, dp.sk_len) &&
              prpl_mldsa_sign_p(dp, sk, (const uint8_t *)a1, strlen(a1), (const uint8_t *)a2,
                                strlen(a2), sig);
    prpl_val_t res = ok ? pv_crypto_to_hex(sig, dp.sig_len)
                        : pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    if (sk) {
        prpl_pqc_zeroize(sk, dp.sk_len);
    }
    free(sk);
    free(sig);
    return res;
}

static prpl_val_t pv_pqc_dsa_call(const char *method, int argc, const prpl_val_t *argv) {
    bool is65 = strncmp(method, "mldsa65_", 8) == 0, is87 = strncmp(method, "mldsa87_", 8) == 0;
    if (!is65 && !is87) {
        return pv_null();
    }
    prpl_dsa_params_t dp = is65 ? PRPL_DSA65 : PRPL_DSA87;
    const char *op = method + 8;
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "", *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "", *a3 = argc > 3 ? pv_to_str(argv[3]) : "";
    if (strcmp(op, "keygen") == 0) {
        return pv_pqc_dsa_keygen_op(dp, a0);
    }
    if (strcmp(op, "sign") == 0) {
        return pv_pqc_dsa_sign_op(dp, a0, a1, a2);
    }
    if (strcmp(op, "verify") == 0) {
        uint8_t *pk = NULL, *sig = NULL;
        size_t pklen = 0u, siglen = 0u;
        if (!pqc_hex_alloc(a0, &pk, &pklen) || !pqc_hex_alloc(a2, &sig, &siglen)) {
            free(pk);
            free(sig);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        bool ok = pklen == dp.pk_len && siglen == dp.sig_len &&
                  prpl_mldsa_verify_p(dp, pk, (const uint8_t *)a1, strlen(a1), (const uint8_t *)a3,
                                      strlen(a3), sig);
        free(pk);
        free(sig);
        return pv_bool(ok);
    }
    return pv_null();
}

static prpl_val_t pv_pqc_slh_ops(prpl_slh_params_t p, const char *op, const char *a0,
                                 const char *a1, const char *a2) {
    if (strcmp(op, "keygen") == 0) {
        uint8_t s1[32], s2[32], s3[32], pk[64], sk[128];
        if (!pv_hex_exact(a0, s1, p.n) || !pv_hex_exact(a1, s2, p.n) ||
            !pv_hex_exact(a2, s3, p.n)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_slh_keygen_p(p, s1, s2, s3, pk, sk);
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "pk", pv_crypto_to_hex(pk, 2u * p.n));
        pv_rec_set_mut(rec.as.rec, "sk", pv_crypto_to_hex(sk, 4u * p.n));
        prpl_pqc_zeroize(sk, sizeof(sk));
        return rec;
    }
    if (strcmp(op, "sign") == 0) {
        uint8_t sk[128], *sig = NULL;
        if (!pv_hex_exact(a0, sk, 4u * p.n) || (sig = (uint8_t *)malloc(p.sig_len)) == NULL) {
            prpl_pqc_zeroize(sk, sizeof(sk));
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_slh_sign_p(p, sk, (const uint8_t *)a1, strlen(a1), sig);
        prpl_val_t res = pv_crypto_to_hex(sig, p.sig_len);
        prpl_pqc_zeroize(sk, sizeof(sk));
        free(sig);
        return res;
    }
    uint8_t pk[64], *sig = NULL;
    size_t slen = 0u;
    if (!pv_hex_exact(a0, pk, 2u * p.n) || !pqc_hex_alloc(a2, &sig, &slen)) {
        free(sig);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    bool ok = prpl_slh_verify_p(p, pk, (const uint8_t *)a1, strlen(a1), sig, slen);
    free(sig);
    return pv_bool(ok);
}

static prpl_val_t pv_pqc_slh_call(const char *method, const char *a0, const char *a1,
                                  const char *a2) {
    if (strcmp(method, "lms_sha256_192_verify") == 0) {
        uint8_t *pk = NULL, *sig = NULL;
        size_t pklen = 0u, slen = 0u;
        if (!pqc_hex_alloc(a0, &pk, &pklen) || !pqc_hex_alloc(a2, &sig, &slen)) {
            free(pk);
            free(sig);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        bool ok = prpl_lms_sha256_192_verify(pk, pklen, (const uint8_t *)a1, strlen(a1), sig, slen);
        free(pk);
        free(sig);
        return pv_bool(ok);
    }
    bool is256 = strncmp(method, "slh_dsa_256f_", 13) == 0;
    bool is128 = !is256 && strncmp(method, "slh_dsa_", 8) == 0;
    if (!is128 && !is256) {
        return pv_null();
    }
    return pv_pqc_slh_ops(is256 ? PRPL_SLH256F : PRPL_SLH128F, is256 ? method + 13 : method + 8, a0,
                          a1, a2);
}

static bool pv_pqc_is_valid_hex(const char *raw) {
    while (*raw == ' ' || *raw == '\t' || *raw == '\r' || *raw == '\n') {
        raw++;
    }
    size_t n = strlen(raw);
    while (n > 0u && (raw[n - 1u] == ' ' || raw[n - 1u] == '\t' || raw[n - 1u] == '\r' ||
                      raw[n - 1u] == '\n')) {
        n--;
    }
    if ((n & 1u) != 0u) {
        return false;
    }
    for (size_t i = 0u; i < n; i++) {
        if (pv_hex_nibble(raw[i]) < 0) {
            return false;
        }
    }
    return true;
}

static prpl_val_t pv_std_pqc(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "", *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    const char *a2 = argc > 2 ? pv_to_str(argv[2]) : "";
    if (!pv_pqc_is_valid_hex(a0)) {
        return pv_err("ValidationError", PRPL_MSG_PROTO_INVALID_HEX);
    }
    prpl_val_t r = pv_pqc_hash_call(method, a0, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_pqc_kem_call(method, a0, a1);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_pqc_hybrid_call(method, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    r = pv_pqc_dsa_call(method, argc, argv);
    if (r.tag != PV_NULL) {
        return r;
    }
    return pv_pqc_slh_call(method, a0, a1, a2);
}
#endif
#endif
