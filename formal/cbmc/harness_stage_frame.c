/* CBMC harness: @stage TCP RPC frame header bounds and flag validation. */
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>

#define STAGE_REQ_MAGIC 0x50525343u
#define STAGE_MAX_WIRE (8u * 1024u * 1024u)

typedef struct {
    uint32_t magic;
    uint32_t flags;
    uint32_t payload_len;
} stage_hdr_t;

static bool validate_hdr(stage_hdr_t h) {
    if (h.magic != STAGE_REQ_MAGIC)
        return false;
    if (h.flags != 1u && h.flags != 2u)
        return false;
    if (h.payload_len > STAGE_MAX_WIRE)
        return false;
    return true;
}

int main(void) {
    stage_hdr_t ok = {STAGE_REQ_MAGIC, 2u, 1024u};
    assert(validate_hdr(ok));
    stage_hdr_t bad_flags = {STAGE_REQ_MAGIC, 99u, 16u};
    assert(!validate_hdr(bad_flags));
    stage_hdr_t bad_len = {STAGE_REQ_MAGIC, 1u, STAGE_MAX_WIRE + 1u};
    assert(!validate_hdr(bad_len));
    stage_hdr_t bad_magic = {0u, 1u, 0u};
    assert(!validate_hdr(bad_magic));
    return 0;
}
