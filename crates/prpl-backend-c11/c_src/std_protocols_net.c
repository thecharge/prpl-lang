/* Pure ISO C11 wireless & network protocols (Task 19.7):
 * std/ble, std/wifi, std/mqtt, std/coap, std/quic, std/grpc. */
#if !defined(PRPL_EMBEDDED_NO_STD)

static prpl_val_t pv_text_copy_n(const uint8_t *p, size_t n) {
    char *s = (char *)prpl_rt_alloc(n + 1u);
    if (n > 0u && p) {
        memcpy(s, p, n);
    }
    s[n] = '\0';
    return pv_text_n(s, n);
}

static prpl_val_t pv_ble_encode_adv(const char *name, const char *uuid_hex, int64_t flags) {
    if (flags < 0 || flags > 255) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *uuid = NULL;
    size_t ulen = 0u;
    if (!pv_proto_hex_alloc(uuid_hex, &uuid, &ulen)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    if (ulen != 0u && ulen != 2u && ulen != 16u) {
        free(uuid);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t nlen = name ? strlen(name) : 0u;
    if (nlen > 250u) {
        free(uuid);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t out[512];
    size_t pos = 0u;
    out[pos++] = 2u;
    out[pos++] = 0x01u;
    out[pos++] = (uint8_t)flags;
    if (ulen > 0u) {
        out[pos++] = (uint8_t)(ulen + 1u);
        out[pos++] = (ulen == 2u) ? 0x03u : 0x07u;
        memcpy(out + pos, uuid, ulen);
        pos += ulen;
    }
    if (nlen > 0u) {
        out[pos++] = (uint8_t)(nlen + 1u);
        out[pos++] = 0x09u;
        memcpy(out + pos, name, nlen);
        pos += nlen;
    }
    free(uuid);
    return pv_crypto_to_hex(out, pos);
}

static prpl_val_t pv_ble_decode_adv(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len == 0u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t name_v = pv_text("");
    prpl_val_t uuid_v = pv_text("");
    int64_t flags = 0;
    int64_t ad_count = 0;
    size_t i = 0u;
    while (i < len) {
        size_t alen = buf[i++];
        if (alen == 0u || i + alen > len) {
            free(buf);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint8_t atype = buf[i];
        const uint8_t *val = buf + i + 1u;
        size_t vlen = alen - 1u;
        if (atype == 0x01u && vlen > 0u) {
            flags = (int64_t)val[0];
        } else if (atype == 0x03u || atype == 0x07u) {
            uuid_v = pv_crypto_to_hex(val, vlen);
        } else if (atype == 0x08u || atype == 0x09u) {
            name_v = pv_text_copy_n(val, vlen);
        }
        i += alen;
        ad_count++;
    }
    free(buf);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "name", name_v);
    pv_rec_set_mut(rec.as.rec, "service_uuid_hex", uuid_v);
    pv_rec_set_mut(rec.as.rec, "flags", pv_int(flags));
    pv_rec_set_mut(rec.as.rec, "ad_count", pv_int(ad_count));
    return rec;
}

static prpl_val_t prpl_proto_tcp_send_hex(int64_t conn, const char *hex);
static prpl_val_t prpl_proto_tcp_recv_hex(int64_t conn, int64_t max_bytes);
static prpl_val_t prpl_proto_grpc_send_frame(int64_t conn, const char *payload_hex, bool comp);
static prpl_val_t prpl_proto_grpc_recv_frame(int64_t conn);
static prpl_val_t prpl_proto_udp_send_hex(int64_t sock, const char *addr, const char *hex);
static prpl_val_t prpl_proto_udp_recv_hex(int64_t sock, int64_t max_bytes, const char *field_name);

static prpl_val_t pv_std_ble(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_adv") == 0) {
        return pv_ble_encode_adv(argc > 0 ? pv_to_str(argv[0]) : "",
                                 argc > 1 ? pv_to_str(argv[1]) : "", pv_proto_i64(argc, argv, 2));
    }
    if (strcmp(method, "decode_adv") == 0) {
        return pv_ble_decode_adv(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "send_adv") == 0 && argc >= 3) {
        return prpl_proto_udp_send_hex(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]),
                                       pv_to_str(argv[2]));
    }
    if (strcmp(method, "recv_adv") == 0 && argc >= 1) {
        int64_t cap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536;
        return prpl_proto_udp_recv_hex(pv_proto_i64(argc, argv, 0), cap, "frame_hex");
    }
    return pv_null();
}

static uint32_t pv_rotl32(uint32_t x, uint32_t n) { return (x << n) | (x >> (32u - n)); }

static void pv_sha1_compress(uint32_t state[5], const uint8_t block[64]) {
    uint32_t w[80];
    for (int i = 0; i < 16; i++) {
        w[i] = ((uint32_t)block[i * 4] << 24) | ((uint32_t)block[i * 4 + 1] << 16) |
               ((uint32_t)block[i * 4 + 2] << 8) | (uint32_t)block[i * 4 + 3];
    }
    for (int i = 16; i < 80; i++) {
        w[i] = pv_rotl32(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1u);
    }
    uint32_t a = state[0], b = state[1], c = state[2], d = state[3], e = state[4];
    for (int i = 0; i < 80; i++) {
        uint32_t f, k;
        if (i < 20) {
            f = (b & c) | ((~b) & d);
            k = 0x5A827999u;
        } else if (i < 40) {
            f = b ^ c ^ d;
            k = 0x6ED9EBA1u;
        } else if (i < 60) {
            f = (b & c) | (b & d) | (c & d);
            k = 0x8F1BBCDCu;
        } else {
            f = b ^ c ^ d;
            k = 0xCA62C1D6u;
        }
        uint32_t tmp = pv_rotl32(a, 5u) + f + e + k + w[i];
        e = d;
        d = c;
        c = pv_rotl32(b, 30u);
        b = a;
        a = tmp;
    }
    state[0] += a;
    state[1] += b;
    state[2] += c;
    state[3] += d;
    state[4] += e;
}

static void pv_sha1_raw(const uint8_t *data, size_t len, uint8_t out[20]) {
    uint32_t state[5] = {0x67452301u, 0xEFCDAB89u, 0x98BADCFEu, 0x10325476u, 0xC3D2E1F0u};
    size_t pos = 0u;
    while (pos + 64u <= len) {
        pv_sha1_compress(state, data + pos);
        pos += 64u;
    }
    uint8_t tail[128];
    memset(tail, 0, sizeof(tail));
    size_t rem = len - pos;
    if (rem > 0u) {
        memcpy(tail, data + pos, rem);
    }
    tail[rem] = 0x80u;
    size_t total = (rem < 56u) ? 64u : 128u;
    uint64_t bits = (uint64_t)len * 8u;
    for (int i = 0; i < 8; i++) {
        tail[total - 8u + (size_t)i] = (uint8_t)((bits >> (56 - i * 8)) & 0xFFu);
    }
    pv_sha1_compress(state, tail);
    if (total == 128u) {
        pv_sha1_compress(state, tail + 64u);
    }
    for (int i = 0; i < 5; i++) {
        out[i * 4] = (uint8_t)((state[i] >> 24) & 0xFFu);
        out[i * 4 + 1] = (uint8_t)((state[i] >> 16) & 0xFFu);
        out[i * 4 + 2] = (uint8_t)((state[i] >> 8) & 0xFFu);
        out[i * 4 + 3] = (uint8_t)(state[i] & 0xFFu);
    }
}

static void pv_hmac_sha1_raw(const uint8_t *key, size_t klen, const uint8_t *data, size_t dlen,
                             uint8_t out[20]) {
    uint8_t kpad[64];
    memset(kpad, 0, sizeof(kpad));
    if (klen > 64u) {
        pv_sha1_raw(key, klen, kpad);
    } else if (klen > 0u) {
        memcpy(kpad, key, klen);
    }
    uint8_t inner_buf[192];
    if (dlen > SIZE_MAX - 64u) {
        memset(out, 0, 20u);
        return;
    }
    uint8_t *ibuf = (64u + dlen <= sizeof(inner_buf)) ? inner_buf : (uint8_t *)malloc(64u + dlen);
    if (!ibuf) {
        memset(out, 0, 20u);
        return;
    }
    for (size_t i = 0u; i < 64u; i++) {
        ibuf[i] = (uint8_t)(kpad[i] ^ 0x36u);
    }
    if (dlen > 0u) {
        memcpy(ibuf + 64u, data, dlen);
    }
    uint8_t ihash[20];
    pv_sha1_raw(ibuf, 64u + dlen, ihash);
    if (ibuf != inner_buf) {
        free(ibuf);
    }
    uint8_t obuf[84];
    for (size_t i = 0u; i < 64u; i++) {
        obuf[i] = (uint8_t)(kpad[i] ^ 0x5Cu);
    }
    memcpy(obuf + 64u, ihash, 20u);
    pv_sha1_raw(obuf, 84u, out);
}

static bool pv_wifi_ssid_ok(const char *ssid, size_t slen) {
    if (slen == 0u || slen > 32u) {
        return false;
    }
    for (size_t i = 0u; i < slen; i++) {
        if (ssid[i] == '\0') {
            return false;
        }
    }
    return true;
}

static prpl_val_t pv_wifi_wpa2_pmk(const char *pass, size_t plen, const char *ssid, size_t slen) {
    if (!pv_wifi_ssid_ok(ssid, slen) || plen < 8u || plen > 63u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t dk[32];
    uint8_t msg[36];
    memcpy(msg, ssid, slen);
    for (uint32_t blk = 1u; blk <= 2u; blk++) {
        msg[slen] = 0u;
        msg[slen + 1u] = 0u;
        msg[slen + 2u] = 0u;
        msg[slen + 3u] = (uint8_t)blk;
        uint8_t u[20], t[20];
        pv_hmac_sha1_raw((const uint8_t *)pass, plen, msg, slen + 4u, u);
        memcpy(t, u, 20u);
        for (int iter = 1; iter < 4096; iter++) {
            pv_hmac_sha1_raw((const uint8_t *)pass, plen, u, 20u, u);
            for (int j = 0; j < 20; j++) {
                t[j] ^= u[j];
            }
        }
        size_t off = (size_t)(blk - 1u) * 20u;
        size_t take = (32u - off < 20u) ? (32u - off) : 20u;
        memcpy(dk + off, t, take);
    }
    return pv_crypto_to_hex(dk, 32u);
}

static prpl_val_t pv_std_wifi(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    size_t len0 = (argc > 0 && argv[0].tag == PV_TEXT) ? pv_text_bytes(argv[0]) : strlen(a0);
    if (strcmp(method, "validate_ssid") == 0) {
        return pv_bool(pv_wifi_ssid_ok(a0, len0));
    }
    if (strcmp(method, "wpa2_pmk_hex") == 0) {
        const char *ssid = argc > 1 ? pv_to_str(argv[1]) : "";
        size_t slen = (argc > 1 && argv[1].tag == PV_TEXT) ? pv_text_bytes(argv[1]) : strlen(ssid);
        return pv_wifi_wpa2_pmk(a0, len0, ssid, slen);
    }
    if (strcmp(method, "send_frame") == 0 && argc >= 3) {
        return prpl_proto_udp_send_hex(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]),
                                       pv_to_str(argv[2]));
    }
    if (strcmp(method, "recv_frame") == 0 && argc >= 1) {
        int64_t cap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536;
        return prpl_proto_udp_recv_hex(pv_proto_i64(argc, argv, 0), cap, "frame_hex");
    }
    return pv_null();
}

static size_t pv_mqtt_enc_varint(uint8_t out[4], size_t n) {
    size_t idx = 0u;
    do {
        uint8_t b = (uint8_t)(n % 128u);
        n /= 128u;
        if (n > 0u) {
            b |= 0x80u;
        }
        out[idx++] = b;
    } while (n > 0u && idx < 4u);
    return idx;
}

static bool pv_mqtt_dec_varint(const uint8_t *buf, size_t len, size_t *pos, size_t *val) {
    size_t mult = 1u, acc = 0u;
    for (int i = 0; i < 4; i++) {
        if (*pos >= len) {
            return false;
        }
        uint8_t b = buf[(*pos)++];
        acc += (size_t)(b & 0x7Fu) * mult;
        if ((b & 0x80u) == 0u) {
            *val = acc;
            return true;
        }
        mult *= 128u;
    }
    return false;
}

static prpl_val_t pv_mqtt_encode_connect(const char *cid, int64_t ka) {
    size_t clen = cid ? strlen(cid) : 0u;
    if (ka < 0 || ka > 65535 || clen > 65535u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t body_len = 12u + clen;
    uint8_t vhdr[4];
    size_t vlen = pv_mqtt_enc_varint(vhdr, body_len);
    uint8_t *out = (uint8_t *)malloc(1u + vlen + body_len);
    if (!out) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t p = 0u;
    out[p++] = 0x10u;
    memcpy(out + p, vhdr, vlen);
    p += vlen;
    static const uint8_t hdr8[8] = {0x00, 0x04, 'M', 'Q', 'T', 'T', 0x04, 0x02};
    memcpy(out + p, hdr8, 8u);
    p += 8u;
    out[p++] = (uint8_t)((ka >> 8) & 0xFF);
    out[p++] = (uint8_t)(ka & 0xFF);
    out[p++] = (uint8_t)((clen >> 8) & 0xFFu);
    out[p++] = (uint8_t)(clen & 0xFFu);
    if (clen > 0u) {
        memcpy(out + p, cid, clen);
        p += clen;
    }
    prpl_val_t res = pv_crypto_to_hex(out, p);
    free(out);
    return res;
}

static prpl_val_t pv_mqtt_encode_publish(const char *topic, const char *payload, int64_t qos) {
    size_t tlen = topic ? strlen(topic) : 0u;
    size_t plen = payload ? strlen(payload) : 0u;
    if (qos < 0 || qos > 2 || tlen == 0u || tlen > 65535u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t body_len = 2u + tlen + (qos > 0 ? 2u : 0u) + plen;
    uint8_t vhdr[4];
    size_t vlen = pv_mqtt_enc_varint(vhdr, body_len);
    uint8_t *out = (uint8_t *)malloc(1u + vlen + body_len);
    if (!out) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t p = 0u;
    out[p++] = (uint8_t)(0x30u | ((uint8_t)qos << 1));
    memcpy(out + p, vhdr, vlen);
    p += vlen;
    out[p++] = (uint8_t)((tlen >> 8) & 0xFFu);
    out[p++] = (uint8_t)(tlen & 0xFFu);
    memcpy(out + p, topic, tlen);
    p += tlen;
    if (qos > 0) {
        out[p++] = 0x00u;
        out[p++] = 0x01u;
    }
    if (plen > 0u) {
        memcpy(out + p, payload, plen);
        p += plen;
    }
    prpl_val_t res = pv_crypto_to_hex(out, p);
    free(out);
    return res;
}

static prpl_val_t pv_mqtt_decode_publish(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len < 4u || (buf[0] & 0xF0u) != 0x30u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    int64_t qos = (int64_t)((buf[0] >> 1) & 0x03u);
    size_t pos = 1u, rem = 0u;
    if (qos > 2 || !pv_mqtt_dec_varint(buf, len, &pos, &rem) || pos + rem != len ||
        pos + 2u > len) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t tlen = ((size_t)buf[pos] << 8) | (size_t)buf[pos + 1u];
    pos += 2u;
    if (pos + tlen + (qos > 0 ? 2u : 0u) > len) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t topic_v = pv_text_copy_n(buf + pos, tlen);
    pos += tlen;
    int64_t pid = 0;
    if (qos > 0) {
        pid = ((int64_t)buf[pos] << 8) | (int64_t)buf[pos + 1u];
        pos += 2u;
    }
    prpl_val_t pay_v = pv_text_copy_n(buf + pos, len - pos);
    free(buf);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "topic", topic_v);
    pv_rec_set_mut(rec.as.rec, "payload", pay_v);
    pv_rec_set_mut(rec.as.rec, "qos", pv_int(qos));
    pv_rec_set_mut(rec.as.rec, "packet_id", pv_int(pid));
    return rec;
}

static prpl_val_t pv_std_mqtt(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_connect") == 0) {
        return pv_mqtt_encode_connect(argc > 0 ? pv_to_str(argv[0]) : "",
                                      pv_proto_i64(argc, argv, 1));
    }
    if (strcmp(method, "encode_publish") == 0) {
        return pv_mqtt_encode_publish(argc > 0 ? pv_to_str(argv[0]) : "",
                                      argc > 1 ? pv_to_str(argv[1]) : "",
                                      pv_proto_i64(argc, argv, 2));
    }
    if (strcmp(method, "decode_publish") == 0) {
        return pv_mqtt_decode_publish(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "send_frame") == 0 && argc >= 2) {
        return prpl_proto_tcp_send_hex(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]));
    }
    if (strcmp(method, "recv_frame") == 0 && argc >= 1) {
        int64_t cap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536;
        return prpl_proto_tcp_recv_hex(pv_proto_i64(argc, argv, 0), cap);
    }
    return pv_null();
}

static bool pv_coap_enc_nib(size_t v, uint8_t *nib, uint8_t ext[2], size_t *elen) {
    if (v < 13u) {
        *nib = (uint8_t)v;
        return true;
    }
    if (v < 269u) {
        *nib = 13u;
        ext[(*elen)++] = (uint8_t)(v - 13u);
        return true;
    }
    if (v < 65805u) {
        *nib = 14u;
        size_t d = v - 269u;
        ext[(*elen)++] = (uint8_t)((d >> 8) & 0xFFu);
        ext[(*elen)++] = (uint8_t)(d & 0xFFu);
        return true;
    }
    return false;
}

static bool pv_coap_dec_nib(uint8_t nib, const uint8_t *buf, size_t len, size_t *pos, size_t *out) {
    if (nib < 13u) {
        *out = nib;
        return true;
    }
    if (nib == 13u && *pos < len) {
        *out = (size_t)buf[(*pos)++] + 13u;
        return true;
    }
    if (nib == 14u && *pos + 2u <= len) {
        *out = (((size_t)buf[*pos] << 8) | (size_t)buf[*pos + 1u]) + 269u;
        *pos += 2u;
        return true;
    }
    return false;
}

static bool pv_coap_append_paths(uint8_t *out, size_t *pos, const char *path) {
    size_t prev_opt = 0u;
    const char *cur = path;
    while (*cur) {
        while (*cur == '/') {
            cur++;
        }
        const char *seg = cur;
        while (*cur && *cur != '/') {
            cur++;
        }
        size_t slen = (size_t)(cur - seg);
        if (slen == 0u) {
            break;
        }
        uint8_t dn = 0u, ln = 0u, ext[4];
        size_t elen = 0u;
        if (!pv_coap_enc_nib(11u - prev_opt, &dn, ext, &elen) ||
            !pv_coap_enc_nib(slen, &ln, ext, &elen)) {
            return false;
        }
        prev_opt = 11u;
        out[(*pos)++] = (uint8_t)((dn << 4) | ln);
        memcpy(out + *pos, ext, elen);
        *pos += elen;
        memcpy(out + *pos, seg, slen);
        *pos += slen;
    }
    return true;
}

static prpl_val_t pv_coap_encode_packet(int argc, const prpl_val_t *argv) {
    int64_t mtype = pv_proto_i64(argc, argv, 0);
    int64_t code = pv_proto_i64(argc, argv, 1);
    int64_t mid = pv_proto_i64(argc, argv, 2);
    const char *path = argc > 3 ? pv_to_str(argv[3]) : "";
    const char *pay = argc > 4 ? pv_to_str(argv[4]) : "";
    if (mtype < 0 || mtype > 3 || code < 0 || code > 255 || mid < 0 || mid > 65535) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t path_len = strlen(path);
    size_t pay_len = strlen(pay);
    uint8_t *out = (uint8_t *)malloc(16u + path_len * 3u + pay_len);
    if (!out) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t pos = 0u;
    out[pos++] = (uint8_t)(0x40u | ((uint8_t)mtype << 4));
    out[pos++] = (uint8_t)code;
    out[pos++] = (uint8_t)((mid >> 8) & 0xFF);
    out[pos++] = (uint8_t)(mid & 0xFF);
    if (!pv_coap_append_paths(out, &pos, path)) {
        free(out);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    if (pay_len > 0u) {
        out[pos++] = 0xFFu;
        memcpy(out + pos, pay, pay_len);
        pos += pay_len;
    }
    prpl_val_t res = pv_crypto_to_hex(out, pos);
    free(out);
    return res;
}

static prpl_val_t pv_coap_decode_packet(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len < 4u || (buf[0] >> 6) != 1u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t tkl = buf[0] & 0x0Fu;
    if (tkl > 8u || 4u + tkl > len) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    char *path_buf = (char *)malloc(len + 1u);
    if (!path_buf) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t path_len = 0u;
    prpl_val_t pay_v = pv_text("");
    size_t pos = 4u + tkl, cur_opt = 0u;
    while (pos < len) {
        if (buf[pos] == 0xFFu) {
            pos++;
            pay_v = pv_text_copy_n(buf + pos, len - pos);
            break;
        }
        uint8_t hdr = buf[pos++];
        size_t delta = 0u, olen = 0u;
        if (!pv_coap_dec_nib((uint8_t)(hdr >> 4), buf, len, &pos, &delta) ||
            !pv_coap_dec_nib((uint8_t)(hdr & 0x0Fu), buf, len, &pos, &olen) || pos + olen > len) {
            free(path_buf);
            free(buf);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        cur_opt += delta;
        if (cur_opt == 11u) {
            if (path_len > 0u) {
                path_buf[path_len++] = '/';
            }
            memcpy(path_buf + path_len, buf + pos, olen);
            path_len += olen;
        }
        pos += olen;
    }
    prpl_val_t path_v = pv_text_copy_n((const uint8_t *)path_buf, path_len);
    free(path_buf);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "msg_type", pv_int((int64_t)((buf[0] >> 4) & 0x03u)));
    pv_rec_set_mut(rec.as.rec, "code", pv_int((int64_t)buf[1]));
    pv_rec_set_mut(rec.as.rec, "msg_id", pv_int(((int64_t)buf[2] << 8) | (int64_t)buf[3]));
    pv_rec_set_mut(rec.as.rec, "path", path_v);
    pv_rec_set_mut(rec.as.rec, "payload", pay_v);
    free(buf);
    return rec;
}

static prpl_val_t pv_std_coap(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_packet") == 0) {
        return pv_coap_encode_packet(argc, argv);
    }
    if (strcmp(method, "decode_packet") == 0) {
        return pv_coap_decode_packet(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "send_packet") == 0 && argc >= 3) {
        return prpl_proto_udp_send_hex(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]),
                                       pv_to_str(argv[2]));
    }
    if (strcmp(method, "recv_packet") == 0 && argc >= 1) {
        int64_t cap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536;
        return prpl_proto_udp_recv_hex(pv_proto_i64(argc, argv, 0), cap, "packet_hex");
    }
    return pv_null();
}

static prpl_val_t pv_quic_encode_varint(int64_t n) {
    if (n < 0 || (uint64_t)n > ((1ULL << 62) - 1ULL)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint64_t v = (uint64_t)n;
    uint8_t out[8];
    size_t len = 1u;
    if (v <= 63ULL) {
        out[0] = (uint8_t)v;
    } else if (v <= 16383ULL) {
        len = 2u;
        uint64_t w = v | 0x4000ULL;
        out[0] = (uint8_t)(w >> 8);
        out[1] = (uint8_t)w;
    } else if (v <= 1073741823ULL) {
        len = 4u;
        uint64_t w = v | 0x80000000ULL;
        for (size_t i = 0u; i < 4u; i++) {
            out[i] = (uint8_t)(w >> (24u - i * 8u));
        }
    } else {
        len = 8u;
        uint64_t w = v | 0xC000000000000000ULL;
        for (size_t i = 0u; i < 8u; i++) {
            out[i] = (uint8_t)(w >> (56u - i * 8u));
        }
    }
    return pv_crypto_to_hex(out, len);
}

static prpl_val_t pv_quic_decode_varint(const char *hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(hex, &buf, &len) || len == 0u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t need = (size_t)1u << (buf[0] >> 6);
    if (len < need) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint64_t val = (uint64_t)(buf[0] & 0x3Fu);
    for (size_t i = 1u; i < need; i++) {
        val = (val << 8) | (uint64_t)buf[i];
    }
    free(buf);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "value", pv_int((int64_t)val));
    pv_rec_set_mut(rec.as.rec, "bytes_read", pv_int((int64_t)need));
    return rec;
}

static prpl_val_t pv_quic_encode_initial_header(int64_t version, const char *dcid_hex,
                                                const char *scid_hex) {
    if (version < 0 || version > 0xFFFFFFFFLL) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *dcid = NULL, *scid = NULL;
    size_t dlen = 0u, slen = 0u;
    if (!pv_proto_hex_alloc(dcid_hex, &dcid, &dlen) ||
        !pv_proto_hex_alloc(scid_hex, &scid, &slen) || dlen > 20u || slen > 20u) {
        free(dcid);
        free(scid);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t out[64];
    size_t p = 0u;
    uint32_t ver = (uint32_t)version;
    out[p++] = 0xC0u;
    out[p++] = (uint8_t)(ver >> 24);
    out[p++] = (uint8_t)(ver >> 16);
    out[p++] = (uint8_t)(ver >> 8);
    out[p++] = (uint8_t)ver;
    out[p++] = (uint8_t)dlen;
    if (dlen > 0u) {
        memcpy(out + p, dcid, dlen);
        p += dlen;
    }
    out[p++] = (uint8_t)slen;
    if (slen > 0u) {
        memcpy(out + p, scid, slen);
        p += slen;
    }
    free(dcid);
    free(scid);
    return pv_crypto_to_hex(out, p);
}

static prpl_val_t pv_std_quic(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_varint") == 0) {
        return pv_quic_encode_varint(pv_proto_i64(argc, argv, 0));
    }
    if (strcmp(method, "decode_varint") == 0) {
        return pv_quic_decode_varint(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "encode_initial_header") == 0) {
        return pv_quic_encode_initial_header(pv_proto_i64(argc, argv, 0),
                                             argc > 1 ? pv_to_str(argv[1]) : "",
                                             argc > 2 ? pv_to_str(argv[2]) : "");
    }
    if (strcmp(method, "send_datagram") == 0 && argc >= 3) {
        return prpl_proto_udp_send_hex(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]),
                                       pv_to_str(argv[2]));
    }
    if (strcmp(method, "recv_datagram") == 0 && argc >= 1) {
        int64_t cap = (argc > 1 && argv[1].tag == PV_INT) ? argv[1].as.i : 65536;
        return prpl_proto_udp_recv_hex(pv_proto_i64(argc, argv, 0), cap, "payload_hex");
    }
    return pv_null();
}

static prpl_val_t pv_grpc_encode_frame(const char *payload_hex, bool comp) {
    uint8_t *pay = NULL;
    size_t plen = 0u;
    if (!pv_proto_hex_alloc(payload_hex, &pay, &plen)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *out = (uint8_t *)malloc(5u + plen);
    if (!out) {
        free(pay);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    out[0] = comp ? 1u : 0u;
    out[1] = (uint8_t)((plen >> 24) & 0xFFu);
    out[2] = (uint8_t)((plen >> 16) & 0xFFu);
    out[3] = (uint8_t)((plen >> 8) & 0xFFu);
    out[4] = (uint8_t)(plen & 0xFFu);
    if (plen > 0u && pay) {
        memcpy(out + 5u, pay, plen);
    }
    prpl_val_t res = pv_crypto_to_hex(out, 5u + plen);
    free(out);
    free(pay);
    return res;
}

static prpl_val_t pv_grpc_decode_frame(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len < 5u || buf[0] > 1u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint32_t plen = ((uint32_t)buf[1] << 24) | ((uint32_t)buf[2] << 16) | ((uint32_t)buf[3] << 8) |
                    (uint32_t)buf[4];
    if (5u + (size_t)plen != len) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "compressed", pv_bool(buf[0] == 1u));
    pv_rec_set_mut(rec.as.rec, "length", pv_int((int64_t)plen));
    pv_rec_set_mut(rec.as.rec, "payload_hex", pv_crypto_to_hex(buf + 5u, (size_t)plen));
    free(buf);
    return rec;
}

static prpl_val_t pv_std_grpc(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_frame") == 0) {
        bool comp = (argc > 1 && argv[1].tag == PV_BOOL) ? argv[1].as.b : false;
        return pv_grpc_encode_frame(argc > 0 ? pv_to_str(argv[0]) : "", comp);
    }
    if (strcmp(method, "decode_frame") == 0) {
        return pv_grpc_decode_frame(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "send_frame") == 0 && argc >= 2) {
        bool comp = (argc > 2 && argv[2].tag == PV_BOOL) ? argv[2].as.b : false;
        return prpl_proto_grpc_send_frame(pv_proto_i64(argc, argv, 0), pv_to_str(argv[1]), comp);
    }
    if (strcmp(method, "recv_frame") == 0 && argc >= 1) {
        return prpl_proto_grpc_recv_frame(pv_proto_i64(argc, argv, 0));
    }
    return pv_null();
}
#endif
