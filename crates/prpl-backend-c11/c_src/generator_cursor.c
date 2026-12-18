// A suspended generator retains its input and its offset, never a borrowed C iterator.
typedef struct {
    prpl_val_t input;
    int64_t offset;
} prpl_generator_cursor;

static bool prpl_generator_next(prpl_generator_cursor *cursor, prpl_val_t *item) {
    prpl_val_t source = cursor->input;
    if (source.tag == PV_STREAM)
        return pv_stream_next(source.as.stream, item);
    if (source.tag == PV_LIST && source.as.list && cursor->offset < source.as.list->len) {
        *item = pv_at(source.as.list, cursor->offset++);
        return true;
    }
    if (source.tag != PV_TEXT || !source.as.s || !source.as.s[cursor->offset])
        return false;
    const char *start = source.as.s + cursor->offset++;
    while ((source.as.s[cursor->offset] & 0xc0) == 0x80)
        ++cursor->offset;
    size_t bytes = (size_t)(source.as.s + cursor->offset - start);
    char *text = prpl_rt_alloc(bytes + 1);
    memcpy(text, start, bytes);
    text[bytes] = 0;
    *item = pv_text(text);
    return true;
}
