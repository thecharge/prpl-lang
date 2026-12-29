/* Pure ISO C11 zero-copy binary RPC framing & W3C Trace Context (Task 19.9, std/rpc).
 * Wire format:
 * [magic:4 ("PRPC")][flags:1][req_id:8 BE][method_len:2 BE][tp_len:2 BE][payload_len:4 BE]
 * [method][traceparent][payload][crc32:4 BE] */
#if !defined(PRPL_EMBEDDED_NO_STD)

static bool pv_rpc_is_hex_ch(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static bool pv_rpc_nonzero_hex(const char *s, size_t n) {
    bool nz = false;
    for (size_t i = 0u; i < n; i++) {
        if (!pv_rpc_is_hex_ch(s[i])) {
            return false;
        }
        if (s[i] != '0') {
            nz = true;
        }
    }
    return nz;
}

static bool pv_rpc_validate_tp(const char *tp) {
    if (!tp || strlen(tp) != 55u) {
        return false;
    }
    if (tp[0] != '0' || tp[1] != '0' || tp[2] != '-' || tp[35] != '-' || tp[52] != '-') {
        return false;
    }
    return pv_rpc_nonzero_hex(tp + 3u, 32u) && pv_rpc_nonzero_hex(tp + 36u, 16u) &&
           pv_rpc_is_hex_ch(tp[53]) && pv_rpc_is_hex_ch(tp[54]);
}

static prpl_val_t pv_rpc_new_tp(const char *tid, const char *sid) {
    if (!tid || !sid || strlen(tid) != 32u || strlen(sid) != 16u || !pv_rpc_nonzero_hex(tid, 32u) ||
        !pv_rpc_nonzero_hex(sid, 16u)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    char *out = (char *)prpl_rt_alloc(56u);
    out[0] = '0';
    out[1] = '0';
    out[2] = '-';
    for (size_t i = 0u; i < 32u; i++) {
        out[3u + i] = (char)tolower((unsigned char)tid[i]);
    }
    out[35] = '-';
    for (size_t i = 0u; i < 16u; i++) {
        out[36u + i] = (char)tolower((unsigned char)sid[i]);
    }
    out[52] = '-';
    out[53] = '0';
    out[54] = '1';
    out[55] = '\0';
    return pv_text_n(out, 55u);
}

static void pv_put_be64(uint8_t *p, uint64_t v) {
    for (size_t i = 0u; i < 8u; i++) {
        p[i] = (uint8_t)((v >> (56u - i * 8u)) & 0xFFu);
    }
}

static void pv_put_be32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24);
    p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8);
    p[3] = (uint8_t)v;
}

static uint32_t pv_get_be32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | (uint32_t)p[3];
}

static prpl_val_t pv_rpc_encode_frame(int64_t req_id, const char *method, const char *tp,
                                      const char *payload_hex) {
    size_t mlen = method ? strlen(method) : 0u;
    size_t tlen = tp ? strlen(tp) : 0u;
    if (req_id < 0 || mlen == 0u || mlen > 65535u || tlen > 65535u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    if (tlen > 0u && !pv_rpc_validate_tp(tp)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *pay = NULL;
    size_t plen = 0u;
    if (!pv_proto_hex_alloc(payload_hex, &pay, &plen)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t body_len = 21u + mlen + tlen + plen;
    uint8_t *out = (uint8_t *)malloc(body_len + 4u);
    if (!out) {
        free(pay);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    out[0] = 'P';
    out[1] = 'R';
    out[2] = 'P';
    out[3] = 'C';
    out[4] = 0x00u;
    pv_put_be64(out + 5u, (uint64_t)req_id);
    out[13] = (uint8_t)(mlen >> 8);
    out[14] = (uint8_t)(mlen & 0xFFu);
    out[15] = (uint8_t)(tlen >> 8);
    out[16] = (uint8_t)(tlen & 0xFFu);
    pv_put_be32(out + 17u, (uint32_t)plen);
    memcpy(out + 21u, method, mlen);
    if (tlen > 0u) {
        memcpy(out + 21u + mlen, tp, tlen);
    }
    if (plen > 0u && pay) {
        memcpy(out + 21u + mlen + tlen, pay, plen);
    }
    uint32_t crc = prpl_crc32_ieee(out, body_len);
    pv_put_be32(out + body_len, crc);
    prpl_val_t res = pv_crypto_to_hex(out, body_len + 4u);
    free(out);
    free(pay);
    return res;
}

static prpl_val_t pv_rpc_decode_frame(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len < 25u || memcmp(buf, "PRPC", 4u) != 0) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint64_t req_u64 = 0u;
    for (size_t i = 0u; i < 8u; i++) {
        req_u64 = (req_u64 << 8) | (uint64_t)buf[5u + i];
    }
    size_t mlen = ((size_t)buf[13] << 8) | (size_t)buf[14];
    size_t tlen = ((size_t)buf[15] << 8) | (size_t)buf[16];
    size_t plen = (size_t)pv_get_be32(buf + 17u);
    if (req_u64 > (uint64_t)INT64_MAX || 21u + mlen + tlen + plen + 4u != len) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t body_end = len - 4u;
    uint32_t got_crc = pv_get_be32(buf + body_end);
    if (prpl_crc32_ieee(buf, body_end) != got_crc) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t tp_v = pv_text_copy_n(buf + 21u + mlen, tlen);
    if (tlen > 0u && !pv_rpc_validate_tp(pv_to_str(tp_v))) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "req_id", pv_int((int64_t)req_u64));
    pv_rec_set_mut(rec.as.rec, "flags", pv_int((int64_t)buf[4]));
    pv_rec_set_mut(rec.as.rec, "method", pv_text_copy_n(buf + 21u, mlen));
    pv_rec_set_mut(rec.as.rec, "traceparent", tp_v);
    pv_rec_set_mut(rec.as.rec, "payload_hex", pv_crypto_to_hex(buf + 21u + mlen + tlen, plen));
    pv_rec_set_mut(rec.as.rec, "crc32", pv_int((int64_t)got_crc));
    free(buf);
    return rec;
}

static prpl_val_t pv_std_rpc(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_frame") == 0) {
        return pv_rpc_encode_frame(pv_proto_i64(argc, argv, 0), argc > 1 ? pv_to_str(argv[1]) : "",
                                   argc > 2 ? pv_to_str(argv[2]) : "",
                                   argc > 3 ? pv_to_str(argv[3]) : "");
    }
    if (strcmp(method, "decode_frame") == 0) {
        return pv_rpc_decode_frame(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "new_traceparent") == 0) {
        return pv_rpc_new_tp(argc > 0 ? pv_to_str(argv[0]) : "",
                             argc > 1 ? pv_to_str(argv[1]) : "");
    }
    if (strcmp(method, "validate_traceparent") == 0) {
        return pv_bool(pv_rpc_validate_tp(argc > 0 ? pv_to_str(argv[0]) : ""));
    }
    return pv_null();
}
#endif
