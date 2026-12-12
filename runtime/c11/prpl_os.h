/* Cross-OS C11 abstraction layer for Linux, macOS, Windows, FreeBSD, and OpenBSD.
 * Unifies mutexes, monotonic clocks, process peak RSS, atomic file replace,
 * compiler attributes, and OS-native sandbox entry points.
 */
#ifndef PRPL_OS_H
#define PRPL_OS_H

#if !defined(_POSIX_C_SOURCE) && !defined(_WIN32)
#define _POSIX_C_SOURCE 200809L
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_MSC_VER)
#define PRPL_LIKELY(x) (x)
#define PRPL_UNLIKELY(x) (x)
#define PRPL_TLS __declspec(thread)
#else
#define PRPL_LIKELY(x) __builtin_expect(!!(x), 1)
#define PRPL_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define PRPL_TLS _Thread_local
#endif

/* ---- Cross-OS Mutexes (fixes macOS/Windows silent no-op bug) ---- */
#if defined(CBMC) || defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
typedef int prpl_os_mutex_t;
#define PRPL_OS_MUTEX_INIT 0
static inline void prpl_os_mutex_lock(prpl_os_mutex_t *m) { (void)m; }
static inline void prpl_os_mutex_unlock(prpl_os_mutex_t *m) { (void)m; }
#elif defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
typedef SRWLOCK prpl_os_mutex_t;
#define PRPL_OS_MUTEX_INIT SRWLOCK_INIT
static inline void prpl_os_mutex_lock(prpl_os_mutex_t *m) { AcquireSRWLockExclusive(m); }
static inline void prpl_os_mutex_unlock(prpl_os_mutex_t *m) { ReleaseSRWLockExclusive(m); }
#elif defined(__unix__) || defined(__APPLE__) || defined(__FreeBSD__) || defined(__OpenBSD__)
#include <pthread.h>
typedef pthread_mutex_t prpl_os_mutex_t;
#define PRPL_OS_MUTEX_INIT PTHREAD_MUTEX_INITIALIZER
static inline void prpl_os_mutex_lock(prpl_os_mutex_t *m) { pthread_mutex_lock(m); }
static inline void prpl_os_mutex_unlock(prpl_os_mutex_t *m) { pthread_mutex_unlock(m); }
#else
typedef int prpl_os_mutex_t;
#define PRPL_OS_MUTEX_INIT 0
static inline void prpl_os_mutex_lock(prpl_os_mutex_t *m) { (void)m; }
static inline void prpl_os_mutex_unlock(prpl_os_mutex_t *m) { (void)m; }
#endif

/* ---- Cross-OS Monotonic Nanosecond Clock ---- */
#if defined(_WIN32)
static inline uint64_t prpl_os_mono_ns(void) {
    LARGE_INTEGER freq, ctr;
    if (!QueryPerformanceFrequency(&freq) || freq.QuadPart == 0) {
        return 0u;
    }
    QueryPerformanceCounter(&ctr);
    return (uint64_t)((ctr.QuadPart * 1000000000LL) / freq.QuadPart);
}
#elif !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <time.h>
static inline uint64_t prpl_os_mono_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0) {
        return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
    }
    return 0u;
}
#else
static inline uint64_t prpl_os_mono_ns(void) { return 0u; }
#endif

/* ---- Cross-OS Process Peak RSS (bytes) ---- */
#if defined(_WIN32)
#include <psapi.h>
static inline uint64_t prpl_os_rss_bytes(void) {
    PROCESS_MEMORY_COUNTERS pmc;
    if (GetProcessMemoryInfo(GetCurrentProcess(), &pmc, sizeof(pmc))) {
        return (uint64_t)pmc.PeakWorkingSetSize;
    }
    return 0u;
}
#elif defined(__APPLE__)
#include <mach/mach.h>
static inline uint64_t prpl_os_rss_bytes(void) {
    struct mach_task_basic_info info;
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count) ==
        KERN_SUCCESS) {
        return (uint64_t)info.resident_size;
    }
    return 0u;
}
#elif defined(__linux__) || defined(__FreeBSD__) || defined(__OpenBSD__)
#include <sys/resource.h>
static inline uint64_t prpl_os_rss_bytes(void) {
    struct rusage ru;
    if (getrusage(RUSAGE_SELF, &ru) == 0 && ru.ru_maxrss > 0) {
        return (uint64_t)ru.ru_maxrss * 1024ULL;
    }
    return 0u;
}
#else
static inline uint64_t prpl_os_rss_bytes(void) { return 0u; }
#endif

/* ---- Cross-OS Atomic File Replace ---- */
#if defined(_WIN32)
static inline int prpl_os_atomic_replace(const char *tmp_path, const char *dst_path) {
    return MoveFileExA(tmp_path, dst_path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) ? 0
                                                                                               : -1;
}
#elif !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <stdio.h>
static inline int prpl_os_atomic_replace(const char *tmp_path, const char *dst_path) {
    return rename(tmp_path, dst_path);
}
#else
static inline int prpl_os_atomic_replace(const char *tmp_path, const char *dst_path) {
    (void)tmp_path;
    (void)dst_path;
    return -1;
}
#endif

/* ---- Unified OS Sandbox Entry Point (Linux/macOS/FreeBSD/OpenBSD/Windows) ---- */
typedef struct {
    bool allow_net;
    bool allow_fs_write;
    uint64_t mem_limit_bytes;
} prpl_os_sandbox_cfg_t;

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg);
const char *prpl_os_sandbox_backend_name(void);

#endif /* PRPL_OS_H */
