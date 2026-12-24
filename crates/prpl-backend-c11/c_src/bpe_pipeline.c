#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#define PRPL_BPE_END "<|endoftext|>"

static bool bpe_eq(prpl_val_t item, const char *field, const char *expected) {
    if (item.tag != PV_REC)
        return false;
    prpl_val_t value = pv_rec_get_field(item, field);
    return value.tag == PV_TEXT && !strcmp(value.as.s, expected);
}

static bool bpe_flag(prpl_val_t item, const char *field, bool expected) {
    if (item.tag != PV_REC)
        return false;
    prpl_val_t value = pv_rec_get_field(item, field);
    return value.tag == PV_BOOL && value.as.b == expected;
}

static bool bpe_stage_error(const char *path, int i) {
    snprintf(prpl_bpe_error, sizeof(prpl_bpe_error), "%s[%d]", path, i);
    return false;
}

static bool bpe_sequence(prpl_val_t pt) {
    prpl_val_t list = pv_rec_get_field(pt, "pretokenizers");
    if (list.tag != PV_LIST || !list.as.list)
        return prpl_bpe_bad(PRPL_MSG_BPE_STAGES);
    int64_t n = list.as.list->len;
    prpl_val_t first = n > 0 ? pv_at(list.as.list, 0) : pv_null();
    if (!bpe_eq(first, "type", "Split") || !bpe_eq(first, "behavior", "Isolated") ||
        !bpe_flag(first, "invert", false) ||
        !bpe_eq(pv_rec_get_field(first, "pattern"), "Regex",
                " ?[A-Za-z_][A-Za-z0-9_]*| ?[0-9]+| ?[^ \\t\\n\\r\\f\\vA-Za-z0-9_]+|[ "
                "\\t\\n\\r\\f\\v]+"))
        return bpe_stage_error(PRPL_MSG_BPE_STAGES, 0);
    prpl_val_t last = n > 1 ? pv_at(list.as.list, 1) : pv_null();
    if (!bpe_eq(last, "type", "ByteLevel") || !bpe_flag(last, "add_prefix_space", false) ||
        !bpe_flag(last, "use_regex", false))
        return bpe_stage_error(PRPL_MSG_BPE_STAGES, 1);
    return n == 2 || bpe_stage_error(PRPL_MSG_BPE_STAGES, 2);
}

static bool bpe_special(prpl_bpe_model *m, prpl_val_t list) {
    m->special = -1;
    if (list.tag == PV_NULL)
        return true;
    if (list.tag != PV_LIST || !list.as.list)
        return prpl_bpe_bad(PRPL_MSG_BPE_SPECIAL);
    if (!list.as.list->len)
        return true;
    prpl_val_t t = pv_at(list.as.list, 0);
    if (!m->gpt2_contractions || !bpe_eq(t, "content", PRPL_BPE_END) ||
        !bpe_flag(t, "special", true) || !bpe_flag(t, "single_word", false) ||
        !bpe_flag(t, "lstrip", false) || !bpe_flag(t, "rstrip", false))
        return bpe_stage_error(PRPL_MSG_BPE_SPECIAL, 0);
    prpl_val_t id = pv_rec_get_field(t, "id");
    m->special = prpl_bpe_token(m, PRPL_BPE_END, sizeof(PRPL_BPE_END) - 1);
    if (id.tag != PV_INT || m->special < 0 || id.as.i != m->special)
        return bpe_stage_error(PRPL_MSG_BPE_SPECIAL, 0);
    return list.as.list->len == 1 || bpe_stage_error(PRPL_MSG_BPE_SPECIAL, 1);
}

static bool bpe_pre(prpl_bpe_model *m, prpl_val_t pt) {
    if (pt.tag == PV_NULL)
        return true;
    if (bpe_eq(pt, "type", "Sequence"))
        return bpe_sequence(pt);
    if (!bpe_eq(pt, "type", "ByteLevel") || !bpe_flag(pt, "add_prefix_space", false))
        return prpl_bpe_bad(PRPL_MSG_BPE_PRE);
    prpl_val_t regex = pv_rec_get_field(pt, "use_regex");
    if (regex.tag != PV_NULL && regex.tag != PV_BOOL)
        return prpl_bpe_bad(PRPL_MSG_BPE_PRE);
    m->whole = regex.tag == PV_BOOL && !regex.as.b;
    m->gpt2_contractions = !m->whole;
    return true;
}

static bool prpl_bpe_pipeline(prpl_bpe_model *m, prpl_val_t doc) {
    if (pv_rec_get_field(doc, "padding").tag != PV_NULL)
        return prpl_bpe_bad(PRPL_MSG_BPE_PADDING);
    if (pv_rec_get_field(doc, "truncation").tag != PV_NULL)
        return prpl_bpe_bad(PRPL_MSG_BPE_TRUNCATE);
    prpl_val_t decoder = pv_rec_get_field(doc, "decoder");
    if (decoder.tag != PV_NULL && !bpe_eq(decoder, "type", "ByteLevel"))
        return prpl_bpe_bad(PRPL_MSG_BPE_DECODER);
    if (!bpe_pre(m, pv_rec_get_field(doc, "pre_tokenizer")))
        return false;
    prpl_val_t norm = pv_rec_get_field(doc, "normalizer");
    if (norm.tag != PV_NULL) {
        if (!m->whole || !bpe_eq(norm, "type", "NFC"))
            return prpl_bpe_bad(PRPL_MSG_BPE_NORMALIZER);
        m->nfc = 1;
    }
    prpl_val_t pp = pv_rec_get_field(doc, "post_processor");
    if (pp.tag != PV_NULL && (!m->gpt2_contractions || !bpe_eq(pp, "type", "ByteLevel") ||
                              !bpe_flag(pp, "trim_offsets", false)))
        return prpl_bpe_bad(PRPL_MSG_BPE_POST);
    return bpe_special(m, pv_rec_get_field(doc, "added_tokens"));
}
#endif
