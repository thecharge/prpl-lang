#if !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
typedef struct prpl_fs_node {
    int64_t handle;
    FILE *fp;
    bool is_stdin;
    char *buf1;
    char *buf2;
    struct prpl_fs_node *next;
} prpl_fs_node_t;

static prpl_fs_node_t *g_prpl_fs_nodes = NULL;

static void prpl_fs_node_close(prpl_fs_node_t *node) {
    if (!node)
        return;
    if (node->fp) {
        if (!node->is_stdin)
            fclose(node->fp);
        node->fp = NULL;
    }
    if (node->buf1) {
        free(node->buf1);
        node->buf1 = NULL;
    }
    if (node->buf2) {
        free(node->buf2);
        node->buf2 = NULL;
    }
}

/* Streams keep their node until shutdown. Opaque handles can be released immediately. */
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__)
static pthread_mutex_t g_prpl_fs_lock = PTHREAD_MUTEX_INITIALIZER;
static void prpl_fs_lock(void) { pthread_mutex_lock(&g_prpl_fs_lock); }
static void prpl_fs_unlock(void) { pthread_mutex_unlock(&g_prpl_fs_lock); }
#else
static void prpl_fs_lock(void) {}
static void prpl_fs_unlock(void) {}
#endif

static int64_t prpl_fs_register(prpl_fs_node_t *node, bool handle) {
    static int64_t last = 0;
    prpl_fs_lock();
    if (handle && last == INT64_MAX) {
        prpl_fs_unlock();
        return 0;
    }
    int64_t id = handle ? ++last : 0;
    node->handle = id;
    node->next = g_prpl_fs_nodes;
    g_prpl_fs_nodes = node;
    prpl_fs_unlock();
    return id;
}

static void prpl_fs_release(int64_t id) {
    if (id <= 0)
        return;
    prpl_fs_lock();
    prpl_fs_node_t **link = &g_prpl_fs_nodes;
    while (*link && (*link)->handle != id)
        link = &(*link)->next;
    prpl_fs_node_t *node = *link;
    if (node)
        *link = node->next;
    prpl_fs_unlock();
    prpl_fs_node_close(node);
    free(node);
}

static void prpl_fs_cleanup_all(void) {
    prpl_fs_node_t *cur = g_prpl_fs_nodes;
    g_prpl_fs_nodes = NULL;
    while (cur) {
        prpl_fs_node_t *nxt = cur->next;
        prpl_fs_node_close(cur);
        free(cur);
        cur = nxt;
    }
}
#endif
