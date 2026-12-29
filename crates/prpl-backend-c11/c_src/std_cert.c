/* Pure ISO C11 X.509 v3 Certificate & PKCS#10 CSR runtime (std/cert, Task 18.8).
 * Zero external dependencies — works natively on static Linux musl, macOS, Windows, WASM, no_std.
 */
#if !defined(PRPL_EMBEDDED_NO_STD)

typedef struct {
    uint8_t *buf;
    size_t len;
    size_t cap;
} prpl_der_buf;

static void prpl_db_push(prpl_der_buf *b, const uint8_t *src, size_t n) {
    if (b->len + n > b->cap) {
        size_t nc = b->cap ? b->cap * 2u : 256u;
        while (nc < b->len + n) {
            nc *= 2u;
        }
        uint8_t *nb = (uint8_t *)realloc(b->buf, nc);
        if (!nb) {
            return;
        }
        b->buf = nb;
        b->cap = nc;
    }
    if (n > 0u) {
        memcpy(b->buf + b->len, src, n);
        b->len += n;
    }
}

static void prpl_db_byte(prpl_der_buf *b, uint8_t v) { prpl_db_push(b, &v, 1u); }

static void prpl_db_tlv(prpl_der_buf *out, uint8_t tag, const uint8_t *body, size_t len) {
    prpl_db_byte(out, tag);
    if (len < 128u) {
        prpl_db_byte(out, (uint8_t)len);
    } else if (len < 256u) {
        prpl_db_byte(out, 0x81u);
        prpl_db_byte(out, (uint8_t)len);
    } else {
        prpl_db_byte(out, 0x82u);
        prpl_db_byte(out, (uint8_t)(len >> 8));
        prpl_db_byte(out, (uint8_t)(len & 0xffu));
    }
    prpl_db_push(out, body, len);
}

typedef struct {
    uint8_t tag;
    const uint8_t *val;
    size_t len;
    const uint8_t *raw;
    size_t raw_len;
} prpl_der_elem;

static bool prpl_der_read(const uint8_t **p, const uint8_t *end, prpl_der_elem *out) {
    if (*p + 2 > end) {
        return false;
    }
    const uint8_t *start = *p;
    out->tag = *(*p)++;
    uint8_t l0 = *(*p)++;
    size_t len = 0;
    if ((l0 & 0x80u) == 0u) {
        len = l0;
    } else {
        size_t nb = l0 & 0x7fu;
        if (nb == 0u || nb > 4u || *p + nb > end) {
            return false;
        }
        for (size_t i = 0; i < nb; i++) {
            len = (len << 8) | *(*p)++;
        }
    }
    if (*p + len > end) {
        return false;
    }
    out->val = *p;
    out->len = len;
    *p += len;
    out->raw = start;
    out->raw_len = (size_t)(*p - start);
    return true;
}

static bool prpl_pem_decode(const char *pem, uint8_t **out_buf, size_t *out_len) {
    const char *b = strstr(pem, "-----BEGIN ");
    if (!b) {
        return false;
    }
    b = strchr(b, '\n');
    if (!b) {
        return false;
    }
    b++;
    const char *e = strstr(b, "-----END ");
    if (!e) {
        return false;
    }
    size_t max_b64 = (size_t)(e - b);
    char *clean = (char *)malloc(max_b64 + 1u);
    if (!clean) {
        return false;
    }
    size_t clen = 0;
    for (const char *p = b; p < e; p++) {
        if (*p != '\r' && *p != '\n' && *p != ' ' && *p != '\t') {
            clean[clen++] = *p;
        }
    }
    clean[clen] = '\0';
    uint8_t *der = (uint8_t *)malloc((clen * 3u) / 4u + 4u);
    if (!der) {
        free(clean);
        return false;
    }
    size_t dlen = 0;
    uint32_t acc = 0;
    int bits = 0;
    for (size_t i = 0; i < clen; i++) {
        if (clean[i] == '=') {
            break;
        }
        int v = pv_enc_b64_val((unsigned char)clean[i], false);
        if (v < 0) {
            free(clean);
            free(der);
            return false;
        }
        acc = (acc << 6) | (uint32_t)v;
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            der[dlen++] = (uint8_t)((acc >> bits) & 0xffu);
        }
    }
    free(clean);
    *out_buf = der;
    *out_len = dlen;
    return dlen > 0u;
}

static prpl_val_t prpl_pem_encode(const char *label, const uint8_t *der, size_t len) {
    prpl_val_t b64 = pv_enc_b64_bytes((const char *)der, len, prpl_enc_b64_std, true);
    prpl_sbuf_t sb = {0};
    sb_append(&sb, "-----BEGIN ");
    sb_append(&sb, label);
    sb_append(&sb, "-----\n");
    const char *s = b64.as.s ? b64.as.s : "";
    size_t slen = strlen(s);
    for (size_t i = 0; i < slen; i += 64u) {
        size_t chunk = (slen - i < 64u) ? (slen - i) : 64u;
        sb_append_n(&sb, s + i, chunk);
        sb_append(&sb, "\n");
    }
    sb_append(&sb, "-----END ");
    sb_append(&sb, label);
    sb_append(&sb, "-----\n");
    return pv_text(sb.data ? sb.data : "");
}

static int64_t prpl_civil_epoch(int64_t y, int64_t m, int64_t d, int64_t hh, int64_t mm,
                                int64_t ss) {
    y -= (m <= 2);
    int64_t era = (y >= 0 ? y : y - 399) / 400;
    int64_t yoe = y - era * 400;
    int64_t doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return (era * 146097 + doe - 719468) * 86400LL + hh * 3600LL + mm * 60LL + ss;
}

static bool prpl_asn1_time_epoch(const prpl_der_elem *el, int64_t *out) {
    if (el->len < 13u || el->val[el->len - 1u] != 'Z') {
        return false;
    }
    const char *s = (const char *)el->val;
    int64_t y = 0;
    const char *r = s;
    if (el->tag == 0x17u && el->len == 13u) {
        int yy = (s[0] - '0') * 10 + (s[1] - '0');
        y = (yy >= 50) ? (1900 + yy) : (2000 + yy);
        r = s + 2;
    } else if (el->tag == 0x18u && el->len == 15u) {
        y = (s[0] - '0') * 1000 + (s[1] - '0') * 100 + (s[2] - '0') * 10 + (s[3] - '0');
        r = s + 4;
    } else {
        return false;
    }
    int64_t mo = (r[0] - '0') * 10 + (r[1] - '0');
    int64_t dy = (r[2] - '0') * 10 + (r[3] - '0');
    int64_t hh = (r[4] - '0') * 10 + (r[5] - '0');
    int64_t mm = (r[6] - '0') * 10 + (r[7] - '0');
    int64_t ss = (r[8] - '0') * 10 + (r[9] - '0');
    *out = prpl_civil_epoch(y, mo, dy, hh, mm, ss);
    return true;
}

static void prpl_extract_cn(const uint8_t *name, size_t nlen, char *out, size_t cap) {
    out[0] = '\0';
    const uint8_t *p = name, *end = name + nlen;
    prpl_der_elem rdn, atv, oid, val;
    while (p < end && prpl_der_read(&p, end, &rdn)) {
        const uint8_t *rp = rdn.val, *rend = rdn.val + rdn.len;
        if (!prpl_der_read(&rp, rend, &atv)) {
            continue;
        }
        const uint8_t *ap = atv.val, *aend = atv.val + atv.len;
        if (prpl_der_read(&ap, aend, &oid) && prpl_der_read(&ap, aend, &val) && oid.tag == 0x06u &&
            oid.len == 3u && oid.val[0] == 0x55u && oid.val[1] == 0x04u && oid.val[2] == 0x03u) {
            size_t take = val.len < cap - 1u ? val.len : cap - 1u;
            memcpy(out, val.val, take);
            out[take] = '\0';
            return;
        }
    }
}

typedef struct {
    char subject_cn[256];
    char issuer_cn[256];
    int64_t not_before;
    int64_t not_after;
    bool is_ca;
    char sans[16][128];
    size_t san_count;
    uint8_t pubkey[32];
    bool has_ed25519_pk;
    const uint8_t *tbs_raw;
    size_t tbs_raw_len;
    uint8_t sig[64];
    bool has_sig;
} prpl_x509_parsed;

static void prpl_parse_bc_ext(const uint8_t *vp, const uint8_t *vend, prpl_x509_parsed *out) {
    prpl_der_elem inner, ca;
    if (!prpl_der_read(&vp, vend, &inner) || inner.tag != 0x30u) {
        return;
    }
    const uint8_t *bp = inner.val, *bend = inner.val + inner.len;
    if (prpl_der_read(&bp, bend, &ca) && ca.tag == 0x01u && ca.len == 1u && ca.val[0] != 0u) {
        out->is_ca = true;
    }
}

static void prpl_parse_san_ext(const uint8_t *vp, const uint8_t *vend, prpl_x509_parsed *out) {
    prpl_der_elem inner, gn;
    if (!prpl_der_read(&vp, vend, &inner) || inner.tag != 0x30u) {
        return;
    }
    const uint8_t *sp = inner.val, *send = inner.val + inner.len;
    while (sp < send && prpl_der_read(&sp, send, &gn) && out->san_count < 16u) {
        if (gn.tag == 0x82u && gn.len > 0u) {
            size_t take = gn.len < 127u ? gn.len : 127u;
            memcpy(out->sans[out->san_count], gn.val, take);
            out->sans[out->san_count][take] = '\0';
            out->san_count++;
        }
    }
}

static void prpl_parse_one_ext(const prpl_der_elem *ext, prpl_x509_parsed *out) {
    const uint8_t *ep = ext->val, *eend = ext->val + ext->len;
    prpl_der_elem oid, val;
    if (!prpl_der_read(&ep, eend, &oid) || oid.tag != 0x06u || oid.len != 3u) {
        return;
    }
    if (!prpl_der_read(&ep, eend, &val)) {
        return;
    }
    if (val.tag == 0x01u && !prpl_der_read(&ep, eend, &val)) {
        return;
    }
    if (val.tag != 0x04u || oid.val[0] != 0x55u || oid.val[1] != 0x1du) {
        return;
    }
    if (oid.val[2] == 0x13u) {
        prpl_parse_bc_ext(val.val, val.val + val.len, out);
    } else if (oid.val[2] == 0x11u) {
        prpl_parse_san_ext(val.val, val.val + val.len, out);
    }
}

static void prpl_parse_exts(const uint8_t *ext_seq, size_t len, prpl_x509_parsed *out) {
    const uint8_t *p = ext_seq, *end = ext_seq + len;
    prpl_der_elem ext;
    while (p < end && prpl_der_read(&p, end, &ext)) {
        prpl_parse_one_ext(&ext, out);
    }
}

static void prpl_parse_spki(const prpl_der_elem *spki, prpl_x509_parsed *out) {
    const uint8_t *p = spki->val, *end = spki->val + spki->len;
    prpl_der_elem alg, pk;
    if (prpl_der_read(&p, end, &alg) && prpl_der_read(&p, end, &pk) && pk.tag == 0x03u &&
        pk.len == 33u && pk.val[0] == 0u) {
        memcpy(out->pubkey, pk.val + 1u, 32u);
        out->has_ed25519_pk = true;
    }
}

static bool prpl_x509_parse_validity(const prpl_der_elem *validity, prpl_x509_parsed *out) {
    const uint8_t *vp = validity->val, *vend = validity->val + validity->len;
    prpl_der_elem nb, na;
    return prpl_der_read(&vp, vend, &nb) && prpl_der_read(&vp, vend, &na) &&
           prpl_asn1_time_epoch(&nb, &out->not_before) &&
           prpl_asn1_time_epoch(&na, &out->not_after);
}

static void prpl_x509_scan_tbs_exts(const uint8_t *tp, const uint8_t *tend, prpl_x509_parsed *out) {
    prpl_der_elem el, eseq;
    while (tp < tend && prpl_der_read(&tp, tend, &el)) {
        if (el.tag == 0xa3u) {
            const uint8_t *ep = el.val, *eend = el.val + el.len;
            if (prpl_der_read(&ep, eend, &eseq) && eseq.tag == 0x30u) {
                prpl_parse_exts(eseq.val, eseq.len, out);
            }
        }
    }
}

static bool prpl_x509_parse_tbs(const prpl_der_elem *tbs, prpl_x509_parsed *out) {
    const uint8_t *tp = tbs->val, *tend = tbs->val + tbs->len;
    prpl_der_elem el, issuer, validity, subject, spki;
    if (!prpl_der_read(&tp, tend, &el)) {
        return false;
    }
    if (el.tag == 0xa0u && !prpl_der_read(&tp, tend, &el)) {
        return false;
    }
    if (!prpl_der_read(&tp, tend, &el) || !prpl_der_read(&tp, tend, &issuer) ||
        !prpl_der_read(&tp, tend, &validity) || !prpl_der_read(&tp, tend, &subject) ||
        !prpl_der_read(&tp, tend, &spki)) {
        return false;
    }
    prpl_extract_cn(issuer.val, issuer.len, out->issuer_cn, sizeof(out->issuer_cn));
    prpl_extract_cn(subject.val, subject.len, out->subject_cn, sizeof(out->subject_cn));
    if (!prpl_x509_parse_validity(&validity, out)) {
        return false;
    }
    prpl_parse_spki(&spki, out);
    prpl_x509_scan_tbs_exts(tp, tend, out);
    return true;
}

static bool prpl_x509_parse_der(const uint8_t *der, size_t len, prpl_x509_parsed *out) {
    memset(out, 0, sizeof(*out));
    const uint8_t *p = der, *end = der + len;
    prpl_der_elem root, tbs, sigalg, sigbit;
    if (!prpl_der_read(&p, end, &root) || root.tag != 0x30u) {
        return false;
    }
    const uint8_t *rp = root.val, *rend = root.val + root.len;
    if (!prpl_der_read(&rp, rend, &tbs) || !prpl_der_read(&rp, rend, &sigalg) ||
        !prpl_der_read(&rp, rend, &sigbit) || tbs.tag != 0x30u) {
        return false;
    }
    out->tbs_raw = tbs.raw;
    out->tbs_raw_len = tbs.raw_len;
    if (sigbit.tag == 0x03u && sigbit.len == 65u && sigbit.val[0] == 0u) {
        memcpy(out->sig, sigbit.val + 1u, 64u);
        out->has_sig = true;
    }
    return prpl_x509_parse_tbs(&tbs, out);
}

static int prpl_cert_casecmp(const char *a, const char *b) {
    while (*a && *b) {
        unsigned char ca = (unsigned char)*a++;
        unsigned char cb = (unsigned char)*b++;
        if (ca >= 'A' && ca <= 'Z') {
            ca = (unsigned char)(ca + 32u);
        }
        if (cb >= 'A' && cb <= 'Z') {
            cb = (unsigned char)(cb + 32u);
        }
        if (ca != cb) {
            return (int)ca - (int)cb;
        }
    }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}

static bool prpl_host_match_one(const char *pat, const char *host) {
    if (prpl_cert_casecmp(pat, host) == 0) {
        return true;
    }
    if (pat[0] == '*' && pat[1] == '.') {
        const char *dot = strchr(host, '.');
        return dot && dot > host && prpl_cert_casecmp(dot + 1, pat + 2) == 0;
    }
    return false;
}

static bool prpl_x509_verify_host(const prpl_x509_parsed *c, const char *host) {
    if (!host || !*host) {
        return false;
    }
    if (c->san_count > 0u) {
        for (size_t i = 0; i < c->san_count; i++) {
            if (prpl_host_match_one(c->sans[i], host)) {
                return true;
            }
        }
        return false;
    }
    return c->subject_cn[0] != '\0' && prpl_host_match_one(c->subject_cn, host);
}

static void prpl_der_name_cn(prpl_der_buf *out, const char *cn) {
    static const uint8_t oid_cn[5] = {0x06, 0x03, 0x55, 0x04, 0x03};
    prpl_der_buf atv = {0}, rdn = {0};
    prpl_db_push(&atv, oid_cn, sizeof(oid_cn));
    prpl_db_tlv(&atv, 0x0cu, (const uint8_t *)cn, strlen(cn));
    prpl_der_buf seq = {0};
    prpl_db_tlv(&seq, 0x30u, atv.buf, atv.len);
    prpl_db_tlv(&rdn, 0x31u, seq.buf, seq.len);
    prpl_db_tlv(out, 0x30u, rdn.buf, rdn.len);
    free(atv.buf);
    free(seq.buf);
    free(rdn.buf);
}

static void prpl_der_ed_alg(prpl_der_buf *out) {
    static const uint8_t alg[7] = {0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70};
    prpl_db_push(out, alg, sizeof(alg));
}

static void prpl_der_ed_spki(prpl_der_buf *out, const uint8_t pk[32]) {
    prpl_der_buf body = {0};
    uint8_t bit[33];
    bit[0] = 0u;
    memcpy(bit + 1u, pk, 32u);
    prpl_der_ed_alg(&body);
    prpl_db_tlv(&body, 0x03u, bit, 33u);
    prpl_db_tlv(out, 0x30u, body.buf, body.len);
    free(body.buf);
}

static void prpl_der_utc_time(prpl_der_buf *out, int64_t epoch) {
    int64_t days = epoch >= 0 ? epoch / 86400 : (epoch - 86399) / 86400;
    int64_t rem = epoch - days * 86400;
    int hour = (int)(rem / 3600);
    int min = (int)((rem % 3600) / 60);
    int sec = (int)(rem % 60);
    int64_t z = days + 719468;
    int64_t era = (z >= 0 ? z : z - 146096) / 146097;
    uint64_t doe = (uint64_t)(z - era * 146097);
    uint64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t y = (int64_t)yoe + era * 400;
    uint64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    uint64_t mp = (5 * doy + 2) / 153;
    int day = (int)(doy - (153 * mp + 2) / 5 + 1);
    int mon = (int)(mp < 10 ? mp + 3 : mp - 9);
    y += (mon <= 2);
    char s[64];
    snprintf(s, sizeof(s), "%04lld%02d%02d%02d%02d%02dZ", (long long)y, mon, day, hour, min, sec);
    prpl_db_tlv(out, 0x18u, (const uint8_t *)s, 15u);
}

static prpl_val_t prpl_encode_ed_pkcs8(const uint8_t seed[32]) {
    prpl_der_buf inner = {0}, body = {0}, root = {0};
    static const uint8_t ver0[3] = {0x02, 0x01, 0x00};
    prpl_db_tlv(&inner, 0x04u, seed, 32u);
    prpl_db_push(&body, ver0, 3u);
    prpl_der_ed_alg(&body);
    prpl_db_tlv(&body, 0x04u, inner.buf, inner.len);
    prpl_db_tlv(&root, 0x30u, body.buf, body.len);
    prpl_val_t pem = prpl_pem_encode("PRIVATE KEY", root.buf, root.len);
    free(inner.buf);
    free(body.buf);
    free(root.buf);
    return pem;
}

static bool prpl_decode_ed_pkcs8(const char *pem, uint8_t seed[32]) {
    uint8_t *der = NULL;
    size_t dlen = 0;
    if (!prpl_pem_decode(pem, &der, &dlen)) {
        return false;
    }
    const uint8_t *p = der, *end = der + dlen;
    prpl_der_elem root, ver, alg, oct, inner;
    bool ok = prpl_der_read(&p, end, &root) && root.tag == 0x30u;
    if (ok) {
        const uint8_t *rp = root.val, *rend = root.val + root.len;
        ok = prpl_der_read(&rp, rend, &ver) && prpl_der_read(&rp, rend, &alg) &&
             prpl_der_read(&rp, rend, &oct) && oct.tag == 0x04u;
        if (ok) {
            const uint8_t *op = oct.val, *oend = oct.val + oct.len;
            ok = prpl_der_read(&op, oend, &inner) && inner.tag == 0x04u && inner.len == 32u;
            if (ok) {
                memcpy(seed, inner.val, 32u);
            }
        }
    }
    free(der);
    return ok;
}

static void prpl_append_cert_exts(prpl_der_buf *tbs, bool is_ca, prpl_val_t sans_val) {
    prpl_der_buf exts = {0};
    /* BasicConstraints */
    {
        static const uint8_t oid_bc[5] = {0x06, 0x03, 0x55, 0x1d, 0x13};
        static const uint8_t crit[3] = {0x01, 0x01, 0xff};
        prpl_der_buf bc_val = {0}, ext = {0};
        if (is_ca) {
            static const uint8_t ca_true[3] = {0x01, 0x01, 0xff};
            prpl_db_tlv(&bc_val, 0x30u, ca_true, 3u);
        } else {
            prpl_db_tlv(&bc_val, 0x30u, NULL, 0u);
        }
        prpl_db_push(&ext, oid_bc, 5u);
        prpl_db_push(&ext, crit, 3u);
        prpl_db_tlv(&ext, 0x04u, bc_val.buf, bc_val.len);
        prpl_db_tlv(&exts, 0x30u, ext.buf, ext.len);
        free(bc_val.buf);
        free(ext.buf);
    }
    if (sans_val.tag == PV_LIST && sans_val.as.list && sans_val.as.list->len > 0) {
        static const uint8_t oid_san[5] = {0x06, 0x03, 0x55, 0x1d, 0x11};
        prpl_der_buf names = {0}, nseq = {0}, ext = {0};
        pv_list_materialize_items(sans_val.as.list);
        for (int64_t i = 0; i < sans_val.as.list->len; i++) {
            const char *h = pv_to_str(sans_val.as.list->items[i]);
            if (h && *h) {
                prpl_db_tlv(&names, 0x82u, (const uint8_t *)h, strlen(h));
            }
        }
        prpl_db_tlv(&nseq, 0x30u, names.buf, names.len);
        prpl_db_push(&ext, oid_san, 5u);
        prpl_db_tlv(&ext, 0x04u, nseq.buf, nseq.len);
        prpl_db_tlv(&exts, 0x30u, ext.buf, ext.len);
        free(names.buf);
        free(nseq.buf);
        free(ext.buf);
    }
    prpl_der_buf eseq = {0};
    prpl_db_tlv(&eseq, 0x30u, exts.buf, exts.len);
    prpl_db_tlv(tbs, 0xa3u, eseq.buf, eseq.len);
    free(exts.buf);
    free(eseq.buf);
}

static prpl_val_t prpl_build_x509_pem(const char *subj_cn, const char *iss_cn,
                                      const uint8_t subj_pk[32], const uint8_t sign_sk[32],
                                      bool is_ca, prpl_val_t sans_val, int64_t days) {
    prpl_der_buf tbs_body = {0}, tbs = {0}, cert_body = {0}, cert = {0}, val = {0};
    static const uint8_t ver3[5] = {0xa0, 0x03, 0x02, 0x01, 0x02};
    uint8_t ser[9] = {0x02, 0x07, 0x01, 0, 0, 0, 0, 0, 0};
    prpl_fill_csprng(ser + 3, 6u);
    prpl_db_push(&tbs_body, ver3, 5u);
    prpl_db_push(&tbs_body, ser, 9u);
    prpl_der_ed_alg(&tbs_body);
    prpl_der_name_cn(&tbs_body, iss_cn);
#if defined(__wasm__)
    int64_t now = 0;
#else
    int64_t now = (int64_t)time(NULL);
#endif
    prpl_der_utc_time(&val, now - 60);
    prpl_der_utc_time(&val, now + days * 86400LL);
    prpl_db_tlv(&tbs_body, 0x30u, val.buf, val.len);
    prpl_der_name_cn(&tbs_body, subj_cn);
    prpl_der_ed_spki(&tbs_body, subj_pk);
    prpl_append_cert_exts(&tbs_body, is_ca, sans_val);
    prpl_db_tlv(&tbs, 0x30u, tbs_body.buf, tbs_body.len);
    uint8_t sig[64], sigbit[65];
    prpl_ed25519_sign_raw(sign_sk, tbs.buf, tbs.len, sig);
    sigbit[0] = 0u;
    memcpy(sigbit + 1u, sig, 64u);
    prpl_db_push(&cert_body, tbs.buf, tbs.len);
    prpl_der_ed_alg(&cert_body);
    prpl_db_tlv(&cert_body, 0x03u, sigbit, 65u);
    prpl_db_tlv(&cert, 0x30u, cert_body.buf, cert_body.len);
    prpl_val_t pem = prpl_pem_encode("CERTIFICATE", cert.buf, cert.len);
    free(tbs_body.buf);
    free(tbs.buf);
    free(cert_body.buf);
    free(cert.buf);
    free(val.buf);
    return pem;
}

static prpl_val_t pv_cert_parse_der_bytes(const uint8_t *der, size_t dlen) {
    prpl_x509_parsed c;
    bool ok = prpl_x509_parse_der(der, dlen, &c);
    if (!ok) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    uint8_t dig[32];
    pv_sha256_raw(der, dlen, dig);
    char subj[264], iss[264];
    snprintf(subj, sizeof(subj), "CN=%s", c.subject_cn);
    snprintf(iss, sizeof(iss), "CN=%s", c.issuer_cn);
    prpl_val_t sans = pv_list_new();
    for (size_t i = 0; i < c.san_count; i++) {
        pv_list_push_mut(sans.as.list, pv_text(prpl_rt_strdup(c.sans[i])));
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "subject", pv_text(prpl_rt_strdup(subj)));
    pv_rec_set_mut(rec.as.rec, "issuer", pv_text(prpl_rt_strdup(iss)));
    pv_rec_set_mut(rec.as.rec, "is_ca", pv_bool(c.is_ca));
    pv_rec_set_mut(rec.as.rec, "not_before", pv_int(c.not_before));
    pv_rec_set_mut(rec.as.rec, "not_after", pv_int(c.not_after));
    pv_rec_set_mut(rec.as.rec, "sans", sans);
    pv_rec_set_mut(rec.as.rec, "fingerprint_sha256", pv_crypto_to_hex(dig, 32u));
    return rec;
}

static prpl_val_t pv_cert_parse_record(const char *pem) {
    uint8_t *der = NULL;
    size_t dlen = 0;
    if (!prpl_pem_decode(pem, &der, &dlen)) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_val_t rec = pv_cert_parse_der_bytes(der, dlen);
    free(der);
    return rec;
}

static prpl_val_t pv_cert_parse_der_hex(const char *hex) {
    size_t hlen = strlen(hex);
    if ((hlen & 1u) != 0u || hlen == 0u) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    size_t dlen = hlen / 2u;
    uint8_t *der = (uint8_t *)malloc(dlen);
    if (!der) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    for (size_t i = 0; i < dlen; i++) {
        int hi = pv_hex_nibble(hex[2u * i]);
        int lo = pv_hex_nibble(hex[2u * i + 1u]);
        if (hi < 0 || lo < 0) {
            free(der);
            return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
        }
        der[i] = (uint8_t)((hi << 4) | lo);
    }
    prpl_val_t rec = pv_cert_parse_der_bytes(der, dlen);
    free(der);
    return rec;
}

static prpl_val_t pv_cert_gen_self_signed(const char *cn, prpl_val_t sans_val, int64_t days) {
    uint8_t sk[32], pk[32];
    if (!*cn || days <= 0 || !prpl_fill_csprng(sk, 32u)) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_ed25519_pubkey(sk, pk);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "cert_pem",
                   prpl_build_x509_pem(cn, cn, pk, sk, true, sans_val, days));
    pv_rec_set_mut(rec.as.rec, "key_pem", prpl_encode_ed_pkcs8(sk));
    return rec;
}

static prpl_val_t pv_cert_create_csr(const char *cn) {
    uint8_t sk[32], pk[32];
    if (!*cn || !prpl_fill_csprng(sk, 32u)) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_ed25519_pubkey(sk, pk);
    prpl_der_buf info_body = {0}, info = {0}, csr_body = {0}, csr = {0};
    static const uint8_t ver0[3] = {0x02, 0x01, 0x00};
    static const uint8_t attrs[2] = {0xa0, 0x00};
    prpl_db_push(&info_body, ver0, 3u);
    prpl_der_name_cn(&info_body, cn);
    prpl_der_ed_spki(&info_body, pk);
    prpl_db_push(&info_body, attrs, 2u);
    prpl_db_tlv(&info, 0x30u, info_body.buf, info_body.len);
    uint8_t sig[64], sigbit[65];
    prpl_ed25519_sign_raw(sk, info.buf, info.len, sig);
    sigbit[0] = 0u;
    memcpy(sigbit + 1u, sig, 64u);
    prpl_db_push(&csr_body, info.buf, info.len);
    prpl_der_ed_alg(&csr_body);
    prpl_db_tlv(&csr_body, 0x03u, sigbit, 65u);
    prpl_db_tlv(&csr, 0x30u, csr_body.buf, csr_body.len);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "csr_pem", prpl_pem_encode("CERTIFICATE REQUEST", csr.buf, csr.len));
    pv_rec_set_mut(rec.as.rec, "key_pem", prpl_encode_ed_pkcs8(sk));
    free(info_body.buf);
    free(info.buf);
    free(csr_body.buf);
    free(csr.buf);
    return rec;
}

static bool prpl_verify_csr_der(const uint8_t *cder, size_t clen, char *subj_cn, size_t cap,
                                prpl_x509_parsed *req_pk) {
    const uint8_t *p = cder, *end = cder + clen;
    prpl_der_elem root, info, sigalg, sigbit, ver, subj, spki;
    if (!prpl_der_read(&p, end, &root) || root.tag != 0x30u) {
        return false;
    }
    const uint8_t *rp = root.val, *rend = root.val + root.len;
    if (!prpl_der_read(&rp, rend, &info) || !prpl_der_read(&rp, rend, &sigalg) ||
        !prpl_der_read(&rp, rend, &sigbit) || sigbit.len != 65u) {
        return false;
    }
    const uint8_t *ip = info.val, *iend = info.val + info.len;
    if (!prpl_der_read(&ip, iend, &ver) || !prpl_der_read(&ip, iend, &subj) ||
        !prpl_der_read(&ip, iend, &spki)) {
        return false;
    }
    prpl_extract_cn(subj.val, subj.len, subj_cn, cap);
    prpl_parse_spki(&spki, req_pk);
    return req_pk->has_ed25519_pk &&
           prpl_ed25519_verify_raw(req_pk->pubkey, info.raw, info.raw_len, sigbit.val + 1u);
}

static prpl_val_t pv_cert_sign_csr(const char *csr_pem, const char *ca_pem, const char *key_pem,
                                   int64_t days) {
    uint8_t *cder = NULL, *kder = NULL;
    size_t clen = 0, klen = 0;
    uint8_t ca_sk[32], ca_pk[32];
    if (days <= 0 || !prpl_pem_decode(csr_pem, &cder, &clen) ||
        !prpl_pem_decode(ca_pem, &kder, &klen) || !prpl_decode_ed_pkcs8(key_pem, ca_sk)) {
        free(cder);
        free(kder);
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    prpl_x509_parsed ca, req_pk = {0};
    char subj_cn[256] = {0};
    prpl_ed25519_pubkey(ca_sk, ca_pk);
    bool ok = prpl_x509_parse_der(kder, klen, &ca) && ca.is_ca && ca.has_ed25519_pk &&
              pv_crypto_ct_bytes_eq(ca.pubkey, ca_pk, 32u) &&
              prpl_verify_csr_der(cder, clen, subj_cn, sizeof(subj_cn), &req_pk);
    free(cder);
    free(kder);
    return ok ? prpl_build_x509_pem(subj_cn, ca.subject_cn, req_pk.pubkey, ca_sk, false, pv_null(),
                                    days)
              : pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
}

static bool prpl_cert_verify_chain_at(const char *leaf_pem, const char *ca_pem, int64_t now_secs) {
    uint8_t *lder = NULL, *cder = NULL;
    size_t llen = 0, clen = 0;
    if (!prpl_pem_decode(leaf_pem, &lder, &llen) || !prpl_pem_decode(ca_pem, &cder, &clen)) {
        free(lder);
        free(cder);
        return false;
    }
    prpl_x509_parsed leaf, ca;
    bool ok = prpl_x509_parse_der(lder, llen, &leaf) && prpl_x509_parse_der(cder, clen, &ca) &&
              ca.is_ca && leaf.has_sig && ca.has_ed25519_pk && now_secs >= leaf.not_before &&
              now_secs <= leaf.not_after && now_secs >= ca.not_before && now_secs <= ca.not_after &&
              strcmp(leaf.issuer_cn, ca.subject_cn) == 0 &&
              prpl_ed25519_verify_raw(ca.pubkey, leaf.tbs_raw, leaf.tbs_raw_len, leaf.sig);
    free(lder);
    free(cder);
    return ok;
}

static prpl_val_t pv_cert_query(const char *method, const char *pem, int argc,
                                const prpl_val_t *argv) {
    uint8_t *der = NULL;
    size_t dlen = 0;
    if (!prpl_pem_decode(pem, &der, &dlen)) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    if (strcmp(method, "fingerprint_sha256") == 0) {
        uint8_t dig[32];
        pv_sha256_raw(der, dlen, dig);
        free(der);
        return pv_crypto_to_hex(dig, 32u);
    }
    prpl_x509_parsed c;
    bool ok = prpl_x509_parse_der(der, dlen, &c);
    free(der);
    if (!ok) {
        return pv_err("ValidationError", PRPL_MSG_CRYPTO_AUTH_FAILED);
    }
    if (strcmp(method, "is_valid_at") == 0) {
        int64_t ts = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 0;
        return pv_bool(ts >= c.not_before && ts <= c.not_after);
    }
    return pv_bool(prpl_x509_verify_host(&c, argc > 1 ? pv_to_str(argv[1]) : ""));
}

static prpl_val_t pv_std_cert_issue(const char *method, const char *a0, const char *a1, int argc,
                                    const prpl_val_t *argv) {
    if (strcmp(method, "generate_self_signed") == 0) {
        return pv_cert_gen_self_signed(a0, argc > 1 ? argv[1] : pv_null(),
                                       (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : 0);
    }
    if (strcmp(method, "create_csr") == 0) {
        return pv_cert_create_csr(a0);
    }
    if (strcmp(method, "sign_csr") == 0) {
        return pv_cert_sign_csr(a0, a1, argc > 2 ? pv_to_str(argv[2]) : "",
                                (argc > 3 && argv[3].tag == PV_INT) ? argv[3].as.i : 0);
    }
    return pv_null();
}

static prpl_val_t pv_std_cert(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "parse_pem") == 0 || strcmp(method, "inspect_pem") == 0) {
        return pv_cert_parse_record(a0);
    }
    if (strcmp(method, "parse_der") == 0) {
        return pv_cert_parse_der_hex(a0);
    }
    if (strcmp(method, "fingerprint_sha256") == 0 || strcmp(method, "is_valid_at") == 0 ||
        strcmp(method, "verify_hostname") == 0) {
        return pv_cert_query(method, a0, argc, argv);
    }
    if (strcmp(method, "verify_chain") == 0) {
        int64_t now = (argc > 2 && argv[2].tag == PV_INT) ? argv[2].as.i : 0;
        return pv_bool(prpl_cert_verify_chain_at(a0, a1, now));
    }
    return pv_std_cert_issue(method, a0, a1, argc, argv);
}
#endif
