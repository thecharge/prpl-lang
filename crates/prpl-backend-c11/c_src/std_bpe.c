#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
static size_t prpl_bpe_gpt2_contraction(const uint8_t *bs, size_t pos, size_t n) {
    if (bs[pos] != '\'' || pos + 1u >= n)
        return 0u;
    uint8_t c1 = bs[pos + 1u];
    if (c1 == 's' || c1 == 't' || c1 == 'm' || c1 == 'd')
        return pos + 2u;
    if (pos + 2u < n) {
        uint8_t c2 = bs[pos + 2u];
        if ((c1 == 'r' && c2 == 'e') || (c1 == 'v' && c2 == 'e') || (c1 == 'l' && c2 == 'l'))
            return pos + 3u;
    }
    return 0u;
}

static bool prpl_bpe_segment(prpl_bpe_model *m, const uint8_t *bs, size_t n, int32_t *out,
                             size_t *written) {
    for (size_t pos = 0; pos < n;) {
        size_t end = m->gpt2_contractions ? prpl_bpe_gpt2_contraction(bs, pos, n) : 0u;
        if (m->whole)
            end = n;
        if (!end && m->gpt2_contractions)
            end = bpe_boundary(bs, n, pos);
        if (!end) {
            size_t body =
                (bs[pos] == 32u && pos + 1u < n && g_bpe_cls[bs[pos + 1u]] != 4u) ? pos + 1u : pos;
            end = body + 1u;
            const uint8_t *cont = g_bpe_cont[g_bpe_cls[bs[body]]];
            while (end < n && cont[bs[end]])
                end++;
        }
        size_t count = prpl_bpe_lookup_or_cache(m, bs + pos, end - pos, out + *written);
        if (!count)
            return false;
        *written += count;
        pos = end;
    }
    return true;
}

static bool prpl_bpe_literal_or_special(prpl_bpe_model *m, const uint8_t *bs, size_t n,
                                        bool literal, int32_t *out, size_t *written) {
    size_t start = 0;
    if (m->special >= 0 && !literal) {
        size_t width = sizeof(PRPL_BPE_END) - 1;
        for (size_t i = 0; i + width <= n;) {
            if (bs[i] != '<' || memcmp(bs + i, PRPL_BPE_END, width)) {
                i++;
                continue;
            }
            if (!prpl_bpe_segment(m, bs + start, i - start, out, written))
                return false;
            out[(*written)++] = m->special;
            start = i += width;
        }
    }
    return prpl_bpe_segment(m, bs + start, n - start, out, written);
}

static bool prpl_bpe_encode_span(prpl_bpe_model *m, const uint8_t *bs, size_t n, int32_t *out,
                                 size_t *written) {
    if (!n)
        return true;
    if (!m->nfc)
        return prpl_bpe_literal_or_special(m, bs, n, false, out, written);
    bpe_normalized mapped = {0};
    if (!bpe_normalize(bs, n, false, &mapped))
        return false;
    bool ok = prpl_bpe_segment(m, mapped.bytes, mapped.len, out, written);
    free(mapped.bytes);
    return ok;
}

static int32_t *bpe_allocate_ids(const prpl_bpe_model *m, size_t n) {
    if (!m)
        return NULL;
    size_t factor = m->nfc ? BPE_NFC_EXPANSION : 1;
    return n <= PTRDIFF_MAX / sizeof(int32_t) / factor ? malloc(n * factor * sizeof(int32_t))
                                                       : NULL;
}

static prpl_val_t prpl_bpe_ids_to_vlist(const int32_t *ids, size_t n) {
    prpl_val_t out = pv_list_new();
    if (n == 0u)
        return out;
    prpl_vlist_t *l = out.as.list;
    l->items = (prpl_val_t *)prpl_rt_alloc(n * sizeof(prpl_val_t));
    l->cap = (int64_t)n;
    l->len = (int64_t)n;
    for (size_t i = 0u; i < n; i++)
        l->items[i] = pv_int((int64_t)ids[i]);
    return out;
}

static bool prpl_bpe_encode_rows(prpl_bpe_model *m, const uint8_t *bytes, size_t n, const char *sep,
                                 int32_t *out, size_t *written) {
    size_t slen = sep ? strlen(sep) : 0;
    if (!slen)
        return prpl_bpe_encode_span(m, bytes, n, out, written);
    size_t start = 0;
    for (size_t i = 0; i < n;) {
        if (slen > n - i || memcmp(bytes + i, sep, slen)) {
            i++;
            continue;
        }
        if (!prpl_bpe_encode_span(m, bytes + start, i - start, out, written))
            return false;
        out[(*written)++] = -1;
        start = i += slen;
    }
    return prpl_bpe_encode_span(m, bytes + start, n - start, out, written);
}

static prpl_val_t pv_bpe_encode(int64_t handle, const char *input, const char *sep, bool literal) {
    size_t n = input ? strlen(input) : 0;
    if (!n || n > PTRDIFF_MAX / sizeof(int32_t))
        return pv_list_new();
    size_t written = 0;
    PRPL_BPE_LOCK();
    prpl_bpe_model *m = prpl_bpe_get_model(handle);
    int32_t *buf = bpe_allocate_ids(m, n);
    bool ok = buf && (literal && !m->nfc
                          ? prpl_bpe_segment(m, (const uint8_t *)input, n, buf, &written)
                          : prpl_bpe_encode_rows(m, (const uint8_t *)input, n, sep, buf, &written));
    PRPL_BPE_UNLOCK();
    prpl_val_t result = prpl_bpe_ids_to_vlist(buf, ok ? written : 0);
    free(buf);
    return result;
}

static bool prpl_bpe_decoded_size(const prpl_bpe_model *m, const prpl_vlist_t *ids, size_t *size) {
    for (int64_t i = 0; i < ids->len; i++) {
        prpl_val_t token = pv_at(ids, i);
        if (token.tag != PV_INT || token.as.i < 0 || token.as.i > m->max_id)
            return false;
        size_t len = strlen(m->id_to_tok[token.as.i]);
        if (len >= PTRDIFF_MAX - *size)
            return false;
        *size += len;
    }
    return true;
}

static size_t prpl_bpe_unpack_token(const char *token, uint8_t *out) {
    const uint8_t *p = (const uint8_t *)token;
    size_t used = 0;
    while (*p) {
        uint32_t cp = *p++;
        if (cp >= 128 && *p)
            cp = ((cp - 192u) << 6) | ((uint32_t)*p++ - 128u);
        out[used++] = cp < 512 ? g_bpe_cp2b[cp] : (uint8_t)'?';
    }
    return used;
}

static size_t prpl_bpe_unpack(const prpl_bpe_model *m, const prpl_vlist_t *ids, uint8_t *out) {
    size_t used = 0;
    for (int64_t i = 0; i < ids->len; i++)
        used += prpl_bpe_unpack_token(m->id_to_tok[pv_at(ids, i).as.i], out + used);
    return used;
}

static prpl_val_t pv_bpe_decode_with(int64_t handle, prpl_val_t values) {
    prpl_bpe_bad(PRPL_MSG_BPE_IDS);
    if (values.tag != PV_LIST || !values.as.list)
        return pv_text("");
    size_t size = 0;
    PRPL_BPE_LOCK();
    const prpl_bpe_model *m = prpl_bpe_get_model(handle);
    bool valid = m && m->active && prpl_bpe_decoded_size(m, values.as.list, &size);
    if (!m)
        prpl_bpe_bad(PRPL_MSG_BPE_HANDLES);
    uint8_t *raw = valid ? malloc(size + 1) : NULL;
    size_t n = raw ? prpl_bpe_unpack(m, values.as.list, raw) : 0;
    PRPL_BPE_UNLOCK();
    if (!raw)
        return pv_text("");
    if (!pv_utf8_valid_bytes(raw, n) || memchr(raw, 0, n)) {
        free(raw);
        prpl_bpe_bad(PRPL_MSG_BPE_TEXT);
        return pv_text("");
    }
    prpl_bpe_error[0] = 0;
    raw[n] = 0;
    char *text = prpl_rt_strdup((const char *)raw);
    free(raw);
    return pv_text(text);
}

static void bpe_align_range(const uint8_t *bs, size_t n, size_t *start, size_t *end) {
    while (*start && pv_utf8_cont(bs[*start]))
        (*start)--;
    while (*end < n && pv_utf8_cont(bs[*end]))
        (*end)++;
}

static int32_t *bpe_ranges(const prpl_bpe_model *m, const int32_t *ids, size_t count,
                           const bpe_point *source, size_t bytes, const uint8_t *bs) {
    if (count > PTRDIFF_MAX / sizeof(int32_t) / 2 || bytes > INT32_MAX)
        return NULL;
    int32_t *out = malloc(count * 2 * sizeof(*out));
    if (!out)
        return NULL;
    size_t pos = 0;
    for (size_t i = 0; i < count; i++) {
        size_t width = 0;
        const uint8_t *tok = (const uint8_t *)m->id_to_tok[ids[i]];
        for (; *tok; tok++)
            width += (*tok & 0xc0) != 0x80;
        if (width > bytes - pos) {
            free(out);
            return NULL;
        }
        size_t start = pos, end = pos + width;
        if (source) {
            start = SIZE_MAX;
            end = 0;
            for (size_t j = pos; j < pos + width; j++) {
                if (source[j].start < start)
                    start = source[j].start;
                if (source[j].end > end)
                    end = source[j].end;
            }
        }
        if (!source)
            bpe_align_range(bs, bytes, &start, &end);
        out[i * 2] = (int32_t)start;
        out[i * 2 + 1] = (int32_t)end;
        pos += width;
    }
    return out;
}

static prpl_val_t pv_bpe_offsets(int64_t handle, const char *input, bool original) {
    size_t n = strlen(input), count = 0;
    if (!n || n > INT32_MAX)
        return pv_list_new();
    const uint8_t *bs = (const uint8_t *)input;
    bpe_normalized mapped = {0};
    PRPL_BPE_LOCK();
    prpl_bpe_model *m = prpl_bpe_get_model(handle);
    bool ok = m && (!m->nfc || bpe_normalize(bs, n, original, &mapped));
    if (mapped.bytes) {
        bs = mapped.bytes;
        n = mapped.len;
    }
    int32_t *ids = ok && n <= PTRDIFF_MAX / sizeof(int32_t) ? malloc(n * sizeof(*ids)) : NULL;
    ok = ids && prpl_bpe_literal_or_special(m, bs, n, false, ids, &count);
    int32_t *pairs = ok ? bpe_ranges(m, ids, count, mapped.source, n, bs) : NULL;
    PRPL_BPE_UNLOCK();
    free(ids);
    free(mapped.bytes);
    free(mapped.source);
    prpl_val_t result = prpl_bpe_ids_to_vlist(pairs, pairs ? count * 2 : 0);
    free(pairs);
    return result;
}

static prpl_val_t bpe_mask(size_t n, size_t split) {
    prpl_val_t list = pv_list_new();
    for (size_t i = 0; i < n; i++)
        pv_list_push_mut(list.as.list, pv_int(i >= split));
    return list;
}

static prpl_val_t pv_bpe_pair(int64_t handle, const char *first, const char *second) {
    prpl_val_t result = pv_rec_new();
    size_t a = strlen(first), b = strlen(second), n = 0;
    if (a > PTRDIFF_MAX - b - 1)
        return result;
    PRPL_BPE_LOCK();
    prpl_bpe_model *m = prpl_bpe_get_model(handle);
    int32_t *ids = bpe_allocate_ids(m, a + b + 1);
    bool ok = ids && prpl_bpe_encode_span(m, (const uint8_t *)first, a, ids, &n);
    size_t split = n;
    ok = ok && prpl_bpe_encode_span(m, (const uint8_t *)second, b, ids, &n);
    PRPL_BPE_UNLOCK();
    if (ok) {
        pv_rec_set_mut(result.as.rec, "ids", prpl_bpe_ids_to_vlist(ids, n));
        pv_rec_set_mut(result.as.rec, "type_ids", bpe_mask(n, split));
        pv_rec_set_mut(result.as.rec, "attention_mask", bpe_mask(n, 0));
        pv_rec_set_mut(result.as.rec, "special_tokens_mask", bpe_mask(n, n));
    }
    free(ids);
    return result;
}

static prpl_val_t pv_std_bpe_with(const char *func, int argc, const prpl_val_t *argv) {
    int64_t h = (argc >= 1 && argv[0].tag == PV_INT) ? argv[0].as.i : 0;
    if (strcmp(func, "close") == 0)
        return pv_bool(prpl_bpe_close(h));
    if (strcmp(func, "encode_pair") == 0 && argc >= 3)
        return pv_bpe_pair(h, pv_to_str(argv[1]), pv_to_str(argv[2]));
    if (strcmp(func, "encode_with") == 0 && argc >= 2)
        return pv_bpe_encode(h, pv_to_str(argv[1]), NULL, false);
    if (strcmp(func, "encode_literal") == 0 && argc >= 2)
        return pv_bpe_encode(h, pv_to_str(argv[1]), NULL, true);
    if (strcmp(func, "offsets") == 0 && argc >= 3)
        return pv_bpe_offsets(h, pv_to_str(argv[1]), argv[2].tag == PV_BOOL && argv[2].as.b);
    if (strcmp(func, "decode_with") == 0 && argc >= 2)
        return pv_bpe_decode_with(h, argv[1]);
    return pv_null();
}

static prpl_val_t pv_std_bpe(const char *func, int argc, const prpl_val_t *argv) {
    if (strcmp(func, "load") == 0 && argc >= 1)
        return pv_int(prpl_bpe_load_slot(pv_to_str(argv[0]), false));
    if (strcmp(func, "load_handle") == 0 && argc >= 1)
        return pv_int(prpl_bpe_load_slot(pv_to_str(argv[0]), true));
    if (strcmp(func, "last_error") == 0)
        return pv_text(prpl_rt_strdup(prpl_bpe_error));
    if (strcmp(func, "vocab_size") == 0)
        return pv_bpe_vocab_size();
    if (strcmp(func, "encode") == 0 && argc >= 1)
        return pv_bpe_encode(0, pv_to_str(argv[0]), NULL, false);
    if (strcmp(func, "encode_flat") == 0 && argc >= 2)
        return pv_bpe_encode(0, pv_to_str(argv[0]), pv_to_str(argv[1]), false);
    if (strcmp(func, "decode") == 0 && argc >= 1)
        return pv_bpe_decode_with(0, argv[0]);
    return pv_std_bpe_with(func, argc, argv);
}
#else
static prpl_val_t pv_std_bpe(const char *func, int argc, const prpl_val_t *argv) {
    (void)func;
    (void)argc;
    (void)argv;
    return pv_null();
}
#endif
