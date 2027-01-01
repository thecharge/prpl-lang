static prpl_val_t pv_text_copy_n(const uint8_t *p, size_t n) {
    char *s = (char *)prpl_rt_alloc(n + 1u);
    if (n > 0u && p) {
        memcpy(s, p, n);
    }
    s[n] = '\0';
    return pv_text_n(s, n);
}
