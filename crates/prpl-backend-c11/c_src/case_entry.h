/* Compact Unicode case ranges, multi-scalar exceptions, and contextual classes (R29). */
typedef struct {
    uint32_t first;
    int32_t delta;
    uint16_t count;
    uint16_t step;
} prpl_case_range;

typedef struct {
    uint32_t scalar;
    char mapped[12];
} prpl_case_exc;

typedef struct {
    uint32_t first;
    uint16_t count;
    uint8_t cls;
} prpl_ctx_range;
