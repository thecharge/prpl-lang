/* The table is sorted by scalar value. Empty mappings preserve the source bytes. */
typedef struct {
    uint32_t scalar;
    unsigned char context;
    char lower[13];
    char upper[13];
} prpl_case_entry;
