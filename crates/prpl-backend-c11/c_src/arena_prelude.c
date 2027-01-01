/* ===== PRPL Pure-MIT ISO C11 Value Runtime (ASan/LSan/UBSan/TSan Clean) ===== */
#define PRPL_VAL_RUNTIME_DEFINED 1
#if !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <setjmp.h>
#define PRPL_HAS_SETJMP 1
#define PRPL_TLS _Thread_local
#elif defined(PRPL_EMBEDDED_NO_STD) &&                                                             \
    ((defined(__riscv) && (__riscv_xlen == 32)) || defined(__thumb__) || defined(__x86_64__) ||    \
     defined(__aarch64__) || defined(__i386__))
#define PRPL_HAS_SETJMP 1
#define PRPL_TLS
#if defined(__riscv) && (__riscv_xlen == 32)
typedef uint32_t jmp_buf[14];
__attribute__((naked, returns_twice)) static int
prpl_emb_setjmp(__attribute__((unused)) jmp_buf jb) {
    __asm__ volatile("sw ra, 0(a0)\n"
                     "sw sp, 4(a0)\n"
                     "sw s0, 8(a0)\n"
                     "sw s1, 12(a0)\n"
#if !defined(__riscv_abi_rve)
                     "sw s2, 16(a0)\n"
                     "sw s3, 20(a0)\n"
                     "sw s4, 24(a0)\n"
                     "sw s5, 28(a0)\n"
                     "sw s6, 32(a0)\n"
                     "sw s7, 36(a0)\n"
                     "sw s8, 40(a0)\n"
                     "sw s9, 44(a0)\n"
                     "sw s10, 48(a0)\n"
                     "sw s11, 52(a0)\n"
#endif
                     "li a0, 0\n"
                     "ret\n");
}
__attribute__((naked, noreturn)) static void prpl_emb_longjmp(__attribute__((unused)) jmp_buf jb,
                                                              __attribute__((unused)) int val) {
    __asm__ volatile("lw ra, 0(a0)\n"
                     "lw sp, 4(a0)\n"
                     "lw s0, 8(a0)\n"
                     "lw s1, 12(a0)\n"
#if !defined(__riscv_abi_rve)
                     "lw s2, 16(a0)\n"
                     "lw s3, 20(a0)\n"
                     "lw s4, 24(a0)\n"
                     "lw s5, 28(a0)\n"
                     "lw s6, 32(a0)\n"
                     "lw s7, 36(a0)\n"
                     "lw s8, 40(a0)\n"
                     "lw s9, 44(a0)\n"
                     "lw s10, 48(a0)\n"
                     "lw s11, 52(a0)\n"
#endif
                     "seqz a2, a1\n"
                     "add a0, a1, a2\n"
                     "ret\n");
}
#elif defined(__thumb__)
typedef uint32_t jmp_buf[10];
__attribute__((naked, returns_twice)) static int
prpl_emb_setjmp(__attribute__((unused)) jmp_buf jb) {
    __asm__ volatile("stmia r0!, {r4, r5, r6, r7}\n"
                     "mov r1, r8\n"
                     "mov r2, r9\n"
                     "mov r3, r10\n"
                     "stmia r0!, {r1, r2, r3}\n"
                     "mov r1, r11\n"
                     "mov r2, sp\n"
                     "mov r3, lr\n"
                     "stmia r0!, {r1, r2, r3}\n"
                     "movs r0, #0\n"
                     "bx lr\n");
}
__attribute__((naked, noreturn)) static void prpl_emb_longjmp(__attribute__((unused)) jmp_buf jb,
                                                              __attribute__((unused)) int val) {
    __asm__ volatile("adds r0, #16\n"
                     "ldmia r0!, {r2, r3, r4}\n"
                     "mov r8, r2\n"
                     "mov r9, r3\n"
                     "mov r10, r4\n"
                     "ldmia r0!, {r2, r3, r4}\n"
                     "mov r11, r2\n"
                     "mov sp, r3\n"
                     "mov lr, r4\n"
                     "subs r0, #40\n"
                     "ldmia r0!, {r4, r5, r6, r7}\n"
                     "movs r0, r1\n"
                     "bne 1f\n"
                     "movs r0, #1\n"
                     "1:\n"
                     "bx lr\n");
}
#elif defined(__x86_64__)
typedef uint64_t jmp_buf[8];
__attribute__((naked, returns_twice)) static int
prpl_emb_setjmp(__attribute__((unused)) jmp_buf jb) {
    __asm__ volatile("movq %%rbx, 0(%%rdi)\n"
                     "movq %%rbp, 8(%%rdi)\n"
                     "movq %%r12, 16(%%rdi)\n"
                     "movq %%r13, 24(%%rdi)\n"
                     "movq %%r14, 32(%%rdi)\n"
                     "movq %%r15, 40(%%rdi)\n"
                     "leaq 8(%%rsp), %%rax\n"
                     "movq %%rax, 48(%%rdi)\n"
                     "movq (%%rsp), %%rax\n"
                     "movq %%rax, 56(%%rdi)\n"
                     "xorl %%eax, %%eax\n"
                     "retq\n" ::
                         :);
}
__attribute__((naked, noreturn)) static void prpl_emb_longjmp(__attribute__((unused)) jmp_buf jb,
                                                              __attribute__((unused)) int val) {
    __asm__ volatile("movl %%esi, %%eax\n"
                     "testl %%eax, %%eax\n"
                     "jnz 1f\n"
                     "incl %%eax\n"
                     "1:\n"
                     "movq 0(%%rdi), %%rbx\n"
                     "movq 8(%%rdi), %%rbp\n"
                     "movq 16(%%rdi), %%r12\n"
                     "movq 24(%%rdi), %%r13\n"
                     "movq 32(%%rdi), %%r14\n"
                     "movq 40(%%rdi), %%r15\n"
                     "movq 48(%%rdi), %%rsp\n"
                     "jmpq *56(%%rdi)\n" ::
                         :);
}
#elif defined(__aarch64__)
typedef uint64_t jmp_buf[14];
__attribute__((naked, returns_twice)) static int
prpl_emb_setjmp(__attribute__((unused)) jmp_buf jb) {
    __asm__ volatile("stp x19, x20, [x0, #0]\n"
                     "stp x21, x22, [x0, #16]\n"
                     "stp x23, x24, [x0, #32]\n"
                     "stp x25, x26, [x0, #48]\n"
                     "stp x27, x28, [x0, #64]\n"
                     "stp x29, x30, [x0, #80]\n"
                     "mov x2, sp\n"
                     "str x2, [x0, #96]\n"
                     "mov w0, #0\n"
                     "ret\n");
}
__attribute__((naked, noreturn)) static void prpl_emb_longjmp(__attribute__((unused)) jmp_buf jb,
                                                              __attribute__((unused)) int val) {
    __asm__ volatile("ldp x19, x20, [x0, #0]\n"
                     "ldp x21, x22, [x0, #16]\n"
                     "ldp x23, x24, [x0, #32]\n"
                     "ldp x25, x26, [x0, #48]\n"
                     "ldp x27, x28, [x0, #64]\n"
                     "ldp x29, x30, [x0, #80]\n"
                     "ldr x2, [x0, #96]\n"
                     "mov sp, x2\n"
                     "cmp w1, #0\n"
                     "csinc w0, w1, wzr, ne\n"
                     "ret\n");
}
#elif defined(__i386__)
typedef uint32_t jmp_buf[6];
__attribute__((naked, returns_twice)) static int
prpl_emb_setjmp(__attribute__((unused)) jmp_buf jb) {
    __asm__ volatile("movl 4(%%esp), %%eax\n"
                     "movl %%ebx, 0(%%eax)\n"
                     "movl %%esi, 4(%%eax)\n"
                     "movl %%edi, 8(%%eax)\n"
                     "movl %%ebp, 12(%%eax)\n"
                     "leal 4(%%esp), %%ecx\n"
                     "movl %%ecx, 16(%%eax)\n"
                     "movl (%%esp), %%ecx\n"
                     "movl %%ecx, 20(%%eax)\n"
                     "xorl %%eax, %%eax\n"
                     "ret\n" ::
                         :);
}
__attribute__((naked, noreturn)) static void prpl_emb_longjmp(__attribute__((unused)) jmp_buf jb,
                                                              __attribute__((unused)) int val) {
    __asm__ volatile("movl 4(%%esp), %%edx\n"
                     "movl 8(%%esp), %%eax\n"
                     "testl %%eax, %%eax\n"
                     "jnz 1f\n"
                     "incl %%eax\n"
                     "1:\n"
                     "movl 0(%%edx), %%ebx\n"
                     "movl 4(%%edx), %%esi\n"
                     "movl 8(%%edx), %%edi\n"
                     "movl 12(%%edx), %%ebp\n"
                     "movl 16(%%edx), %%esp\n"
                     "jmpl *20(%%edx)\n" ::
                         :);
}
#endif
#define setjmp(jb) prpl_emb_setjmp(jb)
#if defined(__SANITIZE_ADDRESS__)
extern void __asan_handle_no_return(void);
#define longjmp(jb, v)                                                                             \
    do {                                                                                           \
        __asan_handle_no_return();                                                                 \
        prpl_emb_longjmp((jb), (v));                                                               \
    } while (0)
#else
#define longjmp(jb, v) prpl_emb_longjmp((jb), (v))
#endif
#else
typedef int jmp_buf[1];
#define setjmp(jb) ((void)(jb), 0)
#define longjmp(jb, v) ((void)(jb), (void)(v))
#define PRPL_TLS
#endif
#include <stdarg.h>
#include <stddef.h>

#if defined(__linux__) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/prctl.h>
#endif

#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <immintrin.h>
#elif (defined(__SSE2__) || defined(_M_X64) || defined(_M_AMD64)) &&                               \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <emmintrin.h>
#elif defined(__aarch64__) && defined(__ARM_NEON) && !defined(PRPL_EMBEDDED_NO_STD) &&             \
    !defined(__wasm__)
#include <arm_neon.h>
#endif

static inline const uint8_t *prpl_memchr_simd(const uint8_t *hay, size_t len, uint8_t needle) {
    size_t i = 0u;
#if defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m256i vn = _mm256_set1_epi8((char)needle);
    while (i + 32u <= len) {
        __m256i chunk = _mm256_loadu_si256((const __m256i *)(hay + i));
        uint32_t mask = (uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 32u;
    }
#elif defined(__SSE2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m128i vn = _mm_set1_epi8((char)needle);
    while (i + 16u <= len) {
        __m128i chunk = _mm_loadu_si128((const __m128i *)(hay + i));
        uint32_t mask = (uint32_t)_mm_movemask_epi8(_mm_cmpeq_epi8(chunk, vn));
        if (mask != 0u) {
            return hay + i + (size_t)__builtin_ctz(mask);
        }
        i += 16u;
    }
#elif defined(__aarch64__) && defined(__ARM_NEON) && !defined(PRPL_EMBEDDED_NO_STD) &&             \
    !defined(__wasm__)
    uint8x16_t vn = vdupq_n_u8(needle);
    while (i + 16u <= len) {
        uint8x16_t eq = vceqq_u8(vld1q_u8(hay + i), vn);
        if (vmaxvq_u8(eq) != 0u) {
            for (size_t lane = 0u; lane < 16u; ++lane) {
                if (hay[i + lane] == needle)
                    return hay + i + lane;
            }
        }
        i += 16u;
    }
#endif
    for (; i < len; ++i) {
        if (hay[i] == needle)
            return hay + i;
    }
    return NULL;
}

static inline uint8_t prpl_byte_freq_rank(uint8_t b) {
    /* Lower rank = rarer byte in logs/English text (R12). */
    static const uint8_t k_common[26] = {/* a..z */ 22,
                                         10,
                                         15,
                                         16,
                                         25,
                                         12,
                                         11,
                                         18,
                                         21,
                                         3,
                                         7,
                                         15,
                                         13,
                                         20,
                                         21,
                                         11,
                                         1,
                                         18,
                                         19,
                                         24,
                                         14,
                                         8,
                                         9,
                                         4,
                                         10,
                                         2};
    if (b >= 'a' && b <= 'z')
        return k_common[b - 'a'];
    if (b >= 'A' && b <= 'Z')
        return (uint8_t)(k_common[b - 'A'] / 2u);
    if (b == ' ' || b == '0' || b == '1' || b == '2' || b == '=' || b == '-' || b == ':')
        return 26u;
    return 6u;
}

static inline const uint8_t *prpl_memmem_simd(const uint8_t *hay, size_t hlen, const uint8_t *ned,
                                              size_t nlen) {
    if (nlen == 0u)
        return hay;
    if (nlen > hlen)
        return NULL;
    if (nlen == 1u)
        return prpl_memchr_simd(hay, hlen, ned[0]);
    size_t anchor = 0u;
    uint8_t best_rank = prpl_byte_freq_rank(ned[0]);
    for (size_t i = 1u; i < nlen; ++i) {
        uint8_t r = prpl_byte_freq_rank(ned[i]);
        if (r < best_rank) {
            best_rank = r;
            anchor = i;
        }
    }
    uint8_t needle_byte = ned[anchor];
    uint8_t check_byte = ned[anchor == 0u ? nlen - 1u : 0u];
    size_t check_off = anchor == 0u ? nlen - 1u : 0u;
    size_t limit = hlen - nlen + 1u;
    size_t pos = 0u;
    while (pos < limit) {
        const uint8_t *hit = prpl_memchr_simd(hay + pos + anchor, limit - pos, needle_byte);
        if (!hit)
            return NULL;
        size_t idx = (size_t)(hit - hay) - anchor;
        if (hay[idx + check_off] == check_byte && memcmp(hay + idx, ned, nlen) == 0)
            return hay + idx;
        pos = idx + 1u;
    }
    return NULL;
}

static void prpl_volatile_zero_rt(void *p, size_t n) {
    size_t i = 0;
    if (((uintptr_t)p & 7u) == 0u) {
        volatile uint64_t *vp64 = (volatile uint64_t *)p;
        size_t words = n >> 3;
        for (size_t w = 0; w < words; ++w)
            vp64[w] = 0u;
        i = words << 3;
    }
    volatile uint8_t *vp = (volatile uint8_t *)p;
    for (; i < n; ++i) {
        vp[i] = 0u;
    }
}

#if defined(__has_feature)
#if __has_feature(address_sanitizer)
#define PRPL_ADDRESS_SANITIZED 1
#endif
#endif
#if defined(__SANITIZE_ADDRESS__) || defined(PRPL_ADDRESS_SANITIZED)
#include <sanitizer/asan_interface.h>
#else
#define ASAN_POISON_MEMORY_REGION(p, n) ((void)0)
#define ASAN_UNPOISON_MEMORY_REGION(p, n) ((void)0)
#endif

#ifdef PRPL_NATIVE_ROOT
#define PRPL_ROOT_TLS PRPL_TLS
#else
#define PRPL_ROOT_TLS static PRPL_TLS
#endif
#if defined(PRPL_NATIVE_ROOT) && defined(__OPTIMIZE__) &&                                          \
    (defined(__GNUC__) || defined(__clang__)) && !defined(PRPL_ADDRESS_SANITIZED) &&               \
    !defined(__SANITIZE_ADDRESS__)
#define PRPL_STD_INLINE __attribute__((always_inline)) inline
#else
#define PRPL_STD_INLINE
#endif
#if defined(__clang__) || (defined(__GNUC__) && __GNUC__ >= 12)
#define PRPL_UNINIT_IO_BUF __attribute__((uninitialized))
#else
#define PRPL_UNINIT_IO_BUF
#endif
PRPL_ROOT_TLS int g_prpl_allocation_line = 0;
static inline int prpl_allocation_site(int line) {
    volatile int previous = g_prpl_allocation_line;
    g_prpl_allocation_line = line;
    return previous;
}

static PRPL_TLS int64_t g_prpl_live_bytes = 0;
static void pv_mem_account(int64_t bytes);
static void pv_mem_release(int64_t bytes);

static void prpl_charge_raw(size_t n) {
    if (n > (size_t)INT64_MAX - 16u) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, g_prpl_allocation_line);
        return;
    }
    pv_mem_account((int64_t)(((n ? n : 1u) + 15u) & ~(size_t)15u));
}

static bool pv_checked_list_bytes(int64_t cap, size_t header, size_t elem, size_t *out) {
    if (cap < 0 || elem == 0u || header > SIZE_MAX - 15u ||
        (uint64_t)cap > (SIZE_MAX - header - 15u) / elem) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    *out = ((header + (size_t)cap * elem) + 15u) & ~(size_t)15u;
    return true;
}
