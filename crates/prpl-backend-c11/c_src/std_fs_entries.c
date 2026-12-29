/* ===== Native std/fs Directory Entries & Stat Metadata (POSIX, thread-safe) ===== */
#if !defined(__wasm__) && !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD) &&           \
    !defined(_WIN32)
#include <dirent.h>
#include <fcntl.h>
#include <grp.h>
#include <pwd.h>
#include <sys/stat.h>
#include <unistd.h>

#define PRPL_ID_CACHE_CAP 64

typedef struct {
    bool used;
    uint32_t id;
    char name[64];
} prpl_id_slot_t;

static _Thread_local prpl_id_slot_t prpl_uid_cache[PRPL_ID_CACHE_CAP];
static _Thread_local prpl_id_slot_t prpl_gid_cache[PRPL_ID_CACHE_CAP];

static const char *pv_fs_lookup_uid(uint32_t uid) {
    size_t idx = (size_t)(uid % PRPL_ID_CACHE_CAP);
    prpl_id_slot_t *slot = &prpl_uid_cache[idx];
    if (slot->used && slot->id == uid)
        return slot->name;
    struct passwd pw;
    struct passwd *res = NULL;
    char buf[1024];
    if (getpwuid_r((uid_t)uid, &pw, buf, sizeof(buf), &res) == 0 && res && res->pw_name) {
        snprintf(slot->name, sizeof(slot->name), "%s", res->pw_name);
    } else {
        snprintf(slot->name, sizeof(slot->name), "%" PRIu32, uid);
    }
    slot->id = uid;
    slot->used = true;
    return slot->name;
}

static const char *pv_fs_lookup_gid(uint32_t gid) {
    size_t idx = (size_t)(gid % PRPL_ID_CACHE_CAP);
    prpl_id_slot_t *slot = &prpl_gid_cache[idx];
    if (slot->used && slot->id == gid)
        return slot->name;
    struct group gr;
    struct group *res = NULL;
    char buf[1024];
    if (getgrgid_r((gid_t)gid, &gr, buf, sizeof(buf), &res) == 0 && res && res->gr_name) {
        snprintf(slot->name, sizeof(slot->name), "%s", res->gr_name);
    } else {
        snprintf(slot->name, sizeof(slot->name), "%" PRIu32, gid);
    }
    slot->id = gid;
    slot->used = true;
    return slot->name;
}

static const char *pv_fs_mode_kind(mode_t m) {
    if (S_ISREG(m))
        return "file";
    if (S_ISDIR(m))
        return "dir";
    if (S_ISLNK(m))
        return "symlink";
    if (S_ISFIFO(m))
        return "fifo";
    if (S_ISSOCK(m))
        return "socket";
    if (S_ISBLK(m))
        return "block";
    if (S_ISCHR(m))
        return "char";
    return "other";
}

static prpl_val_t pv_fs_build_entry(const char *name, const struct stat *st,
                                    const char *link_target, bool is_broken, bool links_dir) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "name", pv_text(prpl_rt_strdup(name)));
    pv_rec_set_mut(rec.as.rec, "kind", pv_text(pv_fs_mode_kind(st->st_mode)));
    pv_rec_set_mut(rec.as.rec, "size", pv_int((int64_t)st->st_size));
    pv_rec_set_mut(rec.as.rec, "mode", pv_int((int64_t)st->st_mode));
    pv_rec_set_mut(rec.as.rec, "nlink", pv_int((int64_t)st->st_nlink));
    pv_rec_set_mut(rec.as.rec, "uid", pv_int((int64_t)st->st_uid));
    pv_rec_set_mut(rec.as.rec, "gid", pv_int((int64_t)st->st_gid));
    pv_rec_set_mut(rec.as.rec, "user",
                   pv_text(prpl_rt_strdup(pv_fs_lookup_uid((uint32_t)st->st_uid))));
    pv_rec_set_mut(rec.as.rec, "group",
                   pv_text(prpl_rt_strdup(pv_fs_lookup_gid((uint32_t)st->st_gid))));
    pv_rec_set_mut(rec.as.rec, "mtime", pv_int((int64_t)st->st_mtime));
    pv_rec_set_mut(rec.as.rec, "atime", pv_int((int64_t)st->st_atime));
    pv_rec_set_mut(rec.as.rec, "ctime", pv_int((int64_t)st->st_ctime));
    pv_rec_set_mut(rec.as.rec, "inode", pv_int((int64_t)st->st_ino));
    pv_rec_set_mut(rec.as.rec, "blocks", pv_int((int64_t)st->st_blocks));
    pv_rec_set_mut(rec.as.rec, "link_target",
                   link_target[0] ? pv_text(prpl_rt_strdup(link_target)) : pv_text(""));
    pv_rec_set_mut(rec.as.rec, "is_broken", pv_bool(is_broken));
    pv_rec_set_mut(rec.as.rec, "links_dir", pv_bool(links_dir));
    pv_rec_set_mut(rec.as.rec, "is_exec",
                   pv_bool(S_ISREG(st->st_mode) && ((st->st_mode & 0111) != 0)));
    return rec;
}

static void pv_fs_read_symlink_at(int dfd, const char *name, char *buf, size_t cap, bool *is_broken,
                                  bool *links_dir) {
    ssize_t n = readlinkat(dfd, name, buf, cap - 1u);
    buf[n > 0 ? (size_t)n : 0u] = '\0';
    struct stat tst;
    if (fstatat(dfd, name, &tst, 0) == 0) {
        *is_broken = false;
        *links_dir = S_ISDIR(tst.st_mode);
    } else {
        *is_broken = true;
        *links_dir = false;
    }
}

static prpl_val_t pv_fs_list_entries(const char *dir_path, bool follow) {
    prpl_val_t out = pv_list_new();
    DIR *dp = opendir(dir_path);
    if (!dp)
        return out;
    int dfd = dirfd(dp);
    int flags = follow ? 0 : AT_SYMLINK_NOFOLLOW;
    struct dirent *de;
    while ((de = readdir(dp)) != NULL) {
        const char *name = de->d_name;
        if (name[0] == '.' && (name[1] == '\0' || (name[1] == '.' && name[2] == '\0')))
            continue;
        struct stat st;
        if (fstatat(dfd, name, &st, flags) != 0)
            continue;
        char target[PATH_MAX];
        target[0] = '\0';
        bool is_broken = false;
        bool links_dir = false;
        if (S_ISLNK(st.st_mode))
            pv_fs_read_symlink_at(dfd, name, target, sizeof(target), &is_broken, &links_dir);
        pv_list_push_mut(out.as.list, pv_fs_build_entry(name, &st, target, is_broken, links_dir));
    }
    closedir(dp);
    return out;
}

static const char *pv_fs_basename(const char *path) {
    const char *slash = strrchr(path, '/');
    return (slash && slash[1] != '\0') ? (slash + 1) : path;
}

static prpl_val_t pv_fs_stat_entry(const char *path, bool follow) {
    struct stat st;
    int rc = follow ? stat(path, &st) : lstat(path, &st);
    if (rc != 0)
        return pv_null();
    char target[PATH_MAX];
    target[0] = '\0';
    bool is_broken = false;
    bool links_dir = false;
    if (S_ISLNK(st.st_mode)) {
        ssize_t n = readlink(path, target, sizeof(target) - 1u);
        target[n > 0 ? (size_t)n : 0u] = '\0';
        struct stat tst;
        if (stat(path, &tst) == 0) {
            links_dir = S_ISDIR(tst.st_mode);
        } else {
            is_broken = true;
        }
    }
    return pv_fs_build_entry(pv_fs_basename(path), &st, target, is_broken, links_dir);
}
#endif
