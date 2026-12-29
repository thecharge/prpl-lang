/* Pure ISO C11 device & storage protocols (Task 19.6): std/hid, std/usb, std/sdio, std/ram. */
#if !defined(PRPL_EMBEDDED_NO_STD)

static int64_t pv_proto_i64(int argc, const prpl_val_t *argv, int idx) {
    if (idx >= argc) {
        return 0;
    }
    if (argv[idx].tag == PV_INT) {
        return argv[idx].as.i;
    }
    if (argv[idx].tag == PV_FLOAT) {
        return (int64_t)argv[idx].as.f;
    }
    return 0;
}

static bool pv_proto_hex_alloc(const char *hex, uint8_t **out_buf, size_t *out_len) {
    *out_buf = NULL;
    *out_len = 0u;
    if (!hex || hex[0] == '\0') {
        return true;
    }
    size_t hlen = strlen(hex);
    if ((hlen & 1u) != 0u) {
        return false;
    }
    size_t cap = hlen / 2u;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (!buf) {
        return false;
    }
    size_t got = 0u;
    if (!pv_crypto_from_hex(hex, buf, cap, &got)) {
        free(buf);
        return false;
    }
    *out_buf = buf;
    *out_len = got;
    return true;
}

static uint8_t pv_hid_xor(const uint8_t *buf, size_t len) {
    uint8_t acc = 0u;
    for (size_t i = 0u; i < len; i++) {
        acc ^= buf[i];
    }
    return acc;
}

static prpl_val_t pv_hid_encode_report(int64_t rid, const char *payload_hex) {
    if (rid < 0 || rid > 255) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *pay = NULL;
    size_t plen = 0u;
    if (!pv_proto_hex_alloc(payload_hex, &pay, &plen)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *frame = (uint8_t *)malloc(plen + 2u);
    if (!frame) {
        free(pay);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    frame[0] = (uint8_t)rid;
    if (plen > 0u && pay) {
        memcpy(frame + 1u, pay, plen);
    }
    frame[plen + 1u] = pv_hid_xor(frame, plen + 1u);
    prpl_val_t res = pv_crypto_to_hex(frame, plen + 2u);
    free(frame);
    free(pay);
    return res;
}

static prpl_val_t pv_hid_decode_report(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len < 2u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t want = pv_hid_xor(buf, len - 1u);
    uint8_t got = buf[len - 1u];
    if (got != want) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "report_id", pv_int((int64_t)buf[0]));
    pv_rec_set_mut(rec.as.rec, "payload_hex", pv_crypto_to_hex(buf + 1u, len - 2u));
    pv_rec_set_mut(rec.as.rec, "checksum", pv_int((int64_t)got));
    pv_rec_set_mut(rec.as.rec, "valid", pv_bool(true));
    free(buf);
    return rec;
}

static int64_t pv_read_le_uint(const uint8_t *p, size_t n) {
    int64_t v = 0;
    for (size_t i = 0u; i < n; i++) {
        v |= ((int64_t)p[i]) << (i * 8u);
    }
    return v;
}

typedef struct {
    int64_t usage_page;
    int64_t usage;
    int64_t report_size;
    int64_t report_count;
    int64_t item_count;
    bool seen_up;
    bool seen_u;
} pv_hid_desc_t;

static void pv_hid_apply_item(pv_hid_desc_t *d, uint8_t hdr, int64_t val) {
    uint8_t b_type = (uint8_t)((hdr >> 2) & 0x03u);
    uint8_t b_tag = (uint8_t)((hdr >> 4) & 0x0Fu);
    if (b_type == 1u && b_tag == 0u && !d->seen_up) {
        d->usage_page = val;
        d->seen_up = true;
    } else if (b_type == 2u && b_tag == 0u && !d->seen_u) {
        d->usage = val;
        d->seen_u = true;
    } else if (b_type == 1u && b_tag == 7u) {
        d->report_size = val;
    } else if (b_type == 1u && b_tag == 9u) {
        d->report_count = val;
    }
}

static prpl_val_t pv_hid_parse_descriptor(const char *desc_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(desc_hex, &buf, &len) || len == 0u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    pv_hid_desc_t d = {0, 0, 0, 0, 0, false, false};
    size_t i = 0u;
    while (i < len) {
        uint8_t hdr = buf[i++];
        if (hdr == 0xFEu) {
            if (i + 1u >= len) {
                free(buf);
                return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
            }
            size_t dlen = buf[i];
            i += 2u;
            if (i + dlen > len) {
                free(buf);
                return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
            }
            i += dlen;
            d.item_count++;
            continue;
        }
        size_t sz = (hdr & 0x03u) == 3u ? 4u : (size_t)(hdr & 0x03u);
        if (i + sz > len) {
            free(buf);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        pv_hid_apply_item(&d, hdr, pv_read_le_uint(buf + i, sz));
        i += sz;
        d.item_count++;
    }
    free(buf);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "usage_page", pv_int(d.usage_page));
    pv_rec_set_mut(rec.as.rec, "usage", pv_int(d.usage));
    pv_rec_set_mut(rec.as.rec, "report_size", pv_int(d.report_size));
    pv_rec_set_mut(rec.as.rec, "report_count", pv_int(d.report_count));
    pv_rec_set_mut(rec.as.rec, "item_count", pv_int(d.item_count));
    return rec;
}

static prpl_val_t pv_std_hid(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_report") == 0) {
        return pv_hid_encode_report(pv_proto_i64(argc, argv, 0),
                                    argc > 1 ? pv_to_str(argv[1]) : "");
    }
    if (strcmp(method, "decode_report") == 0) {
        return pv_hid_decode_report(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "parse_descriptor") == 0) {
        return pv_hid_parse_descriptor(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "checksum") == 0) {
        uint8_t *buf = NULL;
        size_t len = 0u;
        if (!pv_proto_hex_alloc(argc > 0 ? pv_to_str(argv[0]) : "", &buf, &len)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        int64_t cs = (int64_t)pv_hid_xor(buf, len);
        free(buf);
        return pv_int(cs);
    }
    return pv_null();
}

static prpl_val_t pv_usb_encode_setup(int argc, const prpl_val_t *argv) {
    int64_t rt = pv_proto_i64(argc, argv, 0);
    int64_t req = pv_proto_i64(argc, argv, 1);
    int64_t val = pv_proto_i64(argc, argv, 2);
    int64_t idx = pv_proto_i64(argc, argv, 3);
    int64_t len = pv_proto_i64(argc, argv, 4);
    if (rt < 0 || rt > 255 || req < 0 || req > 255 || val < 0 || val > 65535 || idx < 0 ||
        idx > 65535 || len < 0 || len > 65535) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t pkt[8];
    pkt[0] = (uint8_t)rt;
    pkt[1] = (uint8_t)req;
    pkt[2] = (uint8_t)(val & 0xFF);
    pkt[3] = (uint8_t)((val >> 8) & 0xFF);
    pkt[4] = (uint8_t)(idx & 0xFF);
    pkt[5] = (uint8_t)((idx >> 8) & 0xFF);
    pkt[6] = (uint8_t)(len & 0xFF);
    pkt[7] = (uint8_t)((len >> 8) & 0xFF);
    return pv_crypto_to_hex(pkt, 8u);
}

static prpl_val_t pv_usb_decode_setup(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len != 8u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "bm_request_type", pv_int((int64_t)buf[0]));
    pv_rec_set_mut(rec.as.rec, "b_request", pv_int((int64_t)buf[1]));
    pv_rec_set_mut(rec.as.rec, "w_value", pv_int((int64_t)buf[2] | ((int64_t)buf[3] << 8)));
    pv_rec_set_mut(rec.as.rec, "w_index", pv_int((int64_t)buf[4] | ((int64_t)buf[5] << 8)));
    pv_rec_set_mut(rec.as.rec, "w_length", pv_int((int64_t)buf[6] | ((int64_t)buf[7] << 8)));
    free(buf);
    return rec;
}

static prpl_val_t pv_usb_crc5(int64_t value) {
    if (value < 0 || value > 0x7FF) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t crc = 0x1Fu;
    uint16_t v = (uint16_t)value;
    for (int i = 0; i < 11; i++) {
        uint8_t bit = (uint8_t)((v & 1u) ^ (crc & 1u));
        crc >>= 1;
        if (bit) {
            crc ^= 0x14u;
        }
        v >>= 1;
    }
    return pv_int((int64_t)((uint8_t)(~crc) & 0x1Fu));
}

static prpl_val_t pv_usb_crc16(const char *payload_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(payload_hex, &buf, &len)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint16_t crc = 0xFFFFu;
    for (size_t i = 0u; i < len; i++) {
        crc ^= (uint16_t)buf[i];
        for (int b = 0; b < 8; b++) {
            crc = (crc & 1u) ? (uint16_t)((crc >> 1) ^ 0xA001u) : (uint16_t)(crc >> 1);
        }
    }
    free(buf);
    return pv_int((int64_t)(uint16_t)(~crc));
}

static prpl_val_t pv_std_usb(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_setup") == 0) {
        return pv_usb_encode_setup(argc, argv);
    }
    if (strcmp(method, "decode_setup") == 0) {
        return pv_usb_decode_setup(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "crc5") == 0) {
        return pv_usb_crc5(pv_proto_i64(argc, argv, 0));
    }
    if (strcmp(method, "crc16") == 0) {
        return pv_usb_crc16(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    return pv_null();
}

static uint8_t pv_sdio_crc7_raw(const uint8_t *buf, size_t len) {
    uint8_t crc = 0u;
    for (size_t i = 0u; i < len; i++) {
        uint8_t byte = buf[i];
        for (int shift = 7; shift >= 0; shift--) {
            uint8_t bit = (uint8_t)(((byte >> shift) ^ (crc >> 6)) & 1u);
            crc = (uint8_t)((crc << 1) & 0x7Fu);
            if (bit) {
                crc ^= 0x09u;
            }
        }
    }
    return (uint8_t)(crc & 0x7Fu);
}

static prpl_val_t pv_sdio_encode_cmd(int64_t cmd, int64_t arg) {
    if (cmd < 0 || cmd > 63 || arg < 0 || arg > 0xFFFFFFFFLL) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint32_t a = (uint32_t)arg;
    uint8_t frame[6];
    frame[0] = (uint8_t)(0x40u | (uint8_t)cmd);
    frame[1] = (uint8_t)((a >> 24) & 0xFFu);
    frame[2] = (uint8_t)((a >> 16) & 0xFFu);
    frame[3] = (uint8_t)((a >> 8) & 0xFFu);
    frame[4] = (uint8_t)(a & 0xFFu);
    frame[5] = (uint8_t)((pv_sdio_crc7_raw(frame, 5u) << 1) | 1u);
    return pv_crypto_to_hex(frame, 6u);
}

static prpl_val_t pv_sdio_decode_cmd(const char *frame_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(frame_hex, &buf, &len) || len != 6u || (buf[0] & 0xC0u) != 0x40u ||
        (buf[5] & 1u) != 1u) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t want = pv_sdio_crc7_raw(buf, 5u);
    uint8_t got = (uint8_t)(buf[5] >> 1);
    if (got != want) {
        free(buf);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint32_t arg = ((uint32_t)buf[1] << 24) | ((uint32_t)buf[2] << 16) | ((uint32_t)buf[3] << 8) |
                   (uint32_t)buf[4];
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "cmd_index", pv_int((int64_t)(buf[0] & 0x3Fu)));
    pv_rec_set_mut(rec.as.rec, "arg", pv_int((int64_t)arg));
    pv_rec_set_mut(rec.as.rec, "crc7", pv_int((int64_t)got));
    pv_rec_set_mut(rec.as.rec, "valid", pv_bool(true));
    free(buf);
    return rec;
}

static prpl_val_t pv_sdio_block_crc16(const char *block_hex) {
    uint8_t *buf = NULL;
    size_t len = 0u;
    if (!pv_proto_hex_alloc(block_hex, &buf, &len)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint16_t crc = 0u;
    for (size_t i = 0u; i < len; i++) {
        crc ^= (uint16_t)((uint16_t)buf[i] << 8);
        for (int b = 0; b < 8; b++) {
            crc = (crc & 0x8000u) ? (uint16_t)((crc << 1) ^ 0x1021u) : (uint16_t)(crc << 1);
        }
    }
    free(buf);
    return pv_int((int64_t)crc);
}

static prpl_val_t pv_std_sdio(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "encode_cmd") == 0) {
        return pv_sdio_encode_cmd(pv_proto_i64(argc, argv, 0), pv_proto_i64(argc, argv, 1));
    }
    if (strcmp(method, "decode_cmd") == 0) {
        return pv_sdio_decode_cmd(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    if (strcmp(method, "crc7") == 0) {
        uint8_t *buf = NULL;
        size_t len = 0u;
        if (!pv_proto_hex_alloc(argc > 0 ? pv_to_str(argv[0]) : "", &buf, &len)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        int64_t c = (int64_t)pv_sdio_crc7_raw(buf, len);
        free(buf);
        return pv_int(c);
    }
    if (strcmp(method, "block_crc16") == 0) {
        return pv_sdio_block_crc16(argc > 0 ? pv_to_str(argv[0]) : "");
    }
    return pv_null();
}

static bool pv_ram_align_checked(int64_t size, int64_t align, int64_t *out) {
    if (size < 0 || align <= 0 || (align & (align - 1)) != 0) {
        return false;
    }
    int64_t mask = align - 1;
    if (size > INT64_MAX - mask) {
        return false;
    }
    *out = (size + mask) & ~mask;
    return true;
}

static prpl_val_t pv_std_ram(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "align_up") == 0) {
        int64_t out = 0;
        if (!pv_ram_align_checked(pv_proto_i64(argc, argv, 0), pv_proto_i64(argc, argv, 1), &out)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        return pv_int(out);
    }
    if (strcmp(method, "pool_layout") == 0) {
        int64_t blk = pv_proto_i64(argc, argv, 0);
        int64_t cnt = pv_proto_i64(argc, argv, 1);
        int64_t align = pv_proto_i64(argc, argv, 2);
        int64_t stride = 0;
        if (blk <= 0 || cnt < 0 || !pv_ram_align_checked(blk, align, &stride)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        if (cnt > 0 && stride > INT64_MAX / cnt) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        prpl_val_t rec = pv_rec_new();
        pv_rec_set_mut(rec.as.rec, "stride", pv_int(stride));
        pv_rec_set_mut(rec.as.rec, "count", pv_int(cnt));
        pv_rec_set_mut(rec.as.rec, "total_bytes", pv_int(stride * cnt));
        pv_rec_set_mut(rec.as.rec, "align", pv_int(align));
        pv_rec_set_mut(rec.as.rec, "waste_per_block", pv_int(stride - blk));
        return rec;
    }
    if (strcmp(method, "dma_checksum") == 0) {
        uint8_t *buf = NULL;
        size_t len = 0u;
        if (!pv_proto_hex_alloc(argc > 0 ? pv_to_str(argv[0]) : "", &buf, &len)) {
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        uint32_t crc = prpl_crc32_ieee(buf, len);
        free(buf);
        return pv_int((int64_t)crc);
    }
    return pv_null();
}
#endif
