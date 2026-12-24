#ifndef PRPL_BPE_ABI_V1
#define PRPL_BPE_ABI_V1
#ifdef PRPL_EXPORT
#define PRPL_BPE_API PRPL_EXPORT
#else
#define PRPL_BPE_API
#endif

/* A successful open returns a positive generation-tagged handle.
 * For N rows, starts and ends each contain N+1 offsets, starting at zero.
 * starts counts input bytes. ends counts output IDs. Initialize output pointers
 * to NULL, then call prpl_free once for every returned allocation. */
PRPL_BPE_API int64_t prpl_bpe_open_v1(const char *path, uint64_t *vocab);
PRPL_BPE_API uint32_t prpl_bpe_close_v1(int64_t handle);
PRPL_BPE_API uint32_t prpl_bpe_batch_v1(int64_t handle, const uint8_t *bytes, uint64_t size,
                                        const uint64_t *starts, uint64_t rows, int32_t **ids,
                                        uint64_t *ends);
PRPL_BPE_API uint32_t prpl_bpe_bytes_v1(int64_t handle, const int32_t *ids, uint64_t count,
                                        uint8_t **bytes, uint64_t *size);
/* Process at most 65536 pending UTF-8 bytes. Retain bytes after consumed until
 * the next call. A final call consumes all remaining bytes. Free the packed
 * (id, original byte start, original byte end) triples with prpl_free. */
PRPL_BPE_API uint32_t prpl_bpe_scan_v1(int64_t handle, const uint8_t *bytes, uint64_t size,
                                       uint32_t final_chunk, uint64_t *consumed, int32_t **triples,
                                       uint64_t *count);
#undef PRPL_BPE_API
#endif
