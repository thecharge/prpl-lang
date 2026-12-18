#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
// Each caller owns its context until all lanes finish. The queue only holds unclaimed work.
typedef struct prpl_cap_job {
    struct prpl_cap_job *next, *prev;
    size_t width, unclaimed, pending, depth;
    pthread_cond_t done;
    void *(*entry)(void *);
    void *context;
    const prpl_vboard_t *isolated;
    _Atomic int64_t *budget;
} prpl_cap_job;

static struct {
    pthread_mutex_t lock;
    pthread_cond_t work;
    pthread_t *threads;
    size_t size;
    bool stop;
    prpl_cap_job *head, *tail;
} prpl_caps = {.lock = PTHREAD_MUTEX_INITIALIZER, .work = PTHREAD_COND_INITIALIZER};

static int64_t prpl_cgroup_v2_cpus(void) {
#ifdef __linux__
    FILE *f = fopen("/sys/fs/cgroup/cpu.max", "r");
    if (!f)
        return 0;
    char buf[64];
    long long quota = -1, period = 100000;
    int ok = fgets(buf, sizeof(buf), f) && strncmp(buf, "max", 3) != 0 &&
             sscanf(buf, "%lld %lld", &quota, &period) == 2 && quota > 0 && period > 0;
    fclose(f);
    if (ok) {
        int64_t limit = (int64_t)((quota + period - 1) / period);
        return limit > 0 ? limit : 1;
    }
#endif
    return 0;
}

static int64_t prpl_cgroup_v1_cpus(void) {
#ifdef __linux__
    FILE *fq = fopen("/sys/fs/cgroup/cpu/cpu.cfs_quota_us", "r");
    FILE *fp = fopen("/sys/fs/cgroup/cpu/cpu.cfs_period_us", "r");
    long long q = -1, p = -1;
    int ok =
        fq && fp && fscanf(fq, "%lld", &q) == 1 && fscanf(fp, "%lld", &p) == 1 && q > 0 && p > 0;
    if (fq)
        fclose(fq);
    if (fp)
        fclose(fp);
    if (ok) {
        int64_t limit = (int64_t)((q + p - 1) / p);
        return limit > 0 ? limit : 1;
    }
#endif
    return 0;
}

static int64_t prpl_cgroup_cpus(void) {
    int64_t v2 = prpl_cgroup_v2_cpus();
    return v2 > 0 ? v2 : prpl_cgroup_v1_cpus();
}

static int64_t prpl_effective_cpus(void) {
    const char *env = getenv(PRPL_ENV_THREADS);
    if (env && *env) {
        char *end = NULL;
        long forced = strtol(env, &end, 10);
        if (end != env && *end == '\0' && forced >= 1)
            return (int64_t)forced;
    }
    long online = sysconf(_SC_NPROCESSORS_ONLN);
    int64_t cpus = online > 0 ? (int64_t)online : 1;
    int64_t cgroup = prpl_cgroup_cpus();
    if (cgroup > 0 && cgroup < cpus)
        cpus = cgroup;
    return cpus > 0 ? cpus : 1;
}

static PRPL_TLS size_t prpl_lane, prpl_stride, prpl_partition_width;

// The parent owns all output handles before dispatch. No result retains a worker pointer.
static prpl_owner *prpl_cap_outputs(size_t count) {
    if (count > SIZE_MAX / sizeof(prpl_owner))
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
    prpl_owner *owners = prpl_rt_alloc(count * sizeof(*owners));
    for (size_t i = 0; i < count; ++i) {
        owners[i].next = prpl_owners;
        owners[i].pending = true;
        prpl_owners = &owners[i];
    }
    return owners;
}

static prpl_val_t prpl_cap_copy(prpl_owner *owner, prpl_val_t value) {
    prpl_layout measure = {0};
    pv_layout_value(&measure, value);
    if (measure.external)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
    if (!measure.size)
        return value;
    prpl_claim((int64_t)measure.size);
    owner->bytes = prpl_owner_resize(owner, measure.size);
    if (!owner->bytes) {
        prpl_refund((int64_t)measure.size);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
    }
    owner->capacity = measure.size;
    prpl_layout copy = {.base = owner->bytes};
    return pv_layout_value(&copy, value);
}

static void prpl_cap_collect(prpl_owner *owners, size_t count) {
    int64_t bytes = 0;
    for (size_t i = 0; i < count; ++i)
        bytes += (int64_t)owners[i].capacity;
    prpl_refund(bytes);
    pv_mem_account(bytes);
    prpl_owned_bytes += bytes;
    for (size_t i = 0; i < count; ++i)
        owners[i].pending = false;
}

// Enter and return with the queue locked. Never hold the lock during user computation.
static void prpl_cap_take(prpl_cap_job *job) {
    size_t lane = job->unclaimed--;
    if (!job->unclaimed) {
        if (job->prev)
            job->prev->next = job->next;
        else
            prpl_caps.head = job->next;
        if (job->next)
            job->next->prev = job->prev;
        else
            prpl_caps.tail = job->prev;
    }
    pthread_mutex_unlock(&prpl_caps.lock);
    size_t saved_lane = prpl_lane, saved_stride = prpl_stride;
    _Atomic int64_t *saved_credit = prpl_credit;
    size_t saved_depth = prpl_dispatch_depth;
    prpl_dispatch_depth = job->depth;
    prpl_lane = lane;
    prpl_stride = job->width;
    int64_t saved_reserve = prpl_reserve;
    prpl_reserve = 0;
    prpl_credit = job->budget;
    prpl_arena_mark_t mark = prpl_arena_save();
    const prpl_vboard_t *outer = prpl_isolated_board;
    prpl_isolated_board = job->isolated;
    job->entry(job->context);
    prpl_isolated_board = outer;
    prpl_arena_rewind(mark);
    prpl_refund(prpl_reserve);
    prpl_reserve = saved_reserve;
    prpl_credit = saved_credit;
    prpl_dispatch_depth = saved_depth;
    prpl_lane = saved_lane;
    prpl_stride = saved_stride;
    pthread_mutex_lock(&prpl_caps.lock);
    if (!--job->pending)
        pthread_cond_signal(&job->done);
}

static void *prpl_cap_worker(void *arg) {
    (void)arg;
    pthread_mutex_lock(&prpl_caps.lock);
    for (;;) {
        while (!prpl_caps.stop && !prpl_caps.head)
            pthread_cond_wait(&prpl_caps.work, &prpl_caps.lock);
        if (prpl_caps.stop)
            break;
        prpl_cap_take(prpl_caps.head);
    }
    pthread_mutex_unlock(&prpl_caps.lock);
    prpl_rt_thread_cleanup();
    return NULL;
}

static void prpl_cap_shutdown(void) {
    pthread_mutex_lock(&prpl_caps.lock);
    prpl_caps.stop = true;
    pthread_cond_broadcast(&prpl_caps.work);
    pthread_mutex_unlock(&prpl_caps.lock);
    for (size_t i = 0; i < prpl_caps.size; ++i)
        pthread_join(prpl_caps.threads[i], NULL);
    free(prpl_caps.threads);
    prpl_caps.threads = NULL;
}

static void prpl_cap_dispatch(size_t count, prpl_lane_action action, void *context);

static void prpl_cap_start(int64_t width) {
    prpl_run_lanes = prpl_cap_dispatch;
    int64_t effective = prpl_effective_cpus();
    if (width > effective)
        width = effective;
    if (width <= 1)
        return;
    prpl_caps.threads = calloc((size_t)(width - 1), sizeof(pthread_t));
    if (!prpl_caps.threads)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
    if (atexit(prpl_cap_shutdown) != 0)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
    for (int64_t i = 1; i < width; ++i) {
        size_t k = prpl_caps.size;
        if (pthread_create(&prpl_caps.threads[k], NULL, prpl_cap_worker, NULL))
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        ++prpl_caps.size;
    }
}

static void prpl_cap_submit(prpl_cap_job *job, void *(*entry)(void *), void *context,
                            size_t width) {
    if (!width || prpl_dispatch_depth >= PRPL_MAX_DISPATCH_DEPTH)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_DISPATCH_LIMIT, 0);
    // Divide a nested job among the workers left per outer lane.
    size_t available = (prpl_caps.size + 1) / (prpl_partition_width ? prpl_partition_width : 1);
    if (prpl_request_readers && atomic_load(prpl_request_readers) > 1)
        available = 1;
    if (width > available)
        width = available ? available : 1;
    job->entry = entry;
    job->context = context;
    job->budget = prpl_credit;
    job->isolated = prpl_isolated_board;
    job->width = width;
    job->pending = job->unclaimed = width - 1;
    if (width > 1 && pthread_cond_init(&job->done, NULL))
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
    job->depth = ++prpl_dispatch_depth;
    if (width == 1)
        return;
    pthread_mutex_lock(&prpl_caps.lock);
    job->prev = prpl_caps.tail;
    job->next = NULL;
    if (job->prev)
        job->prev->next = job;
    else
        prpl_caps.head = job;
    prpl_caps.tail = job;
    pthread_cond_broadcast(&prpl_caps.work);
    pthread_mutex_unlock(&prpl_caps.lock);
}

static void prpl_cap_finish(prpl_cap_job *job) {
    if (job->width == 1) {
        --prpl_dispatch_depth;
        return;
    }
    pthread_mutex_lock(&prpl_caps.lock);
    while (job->pending) {
        // Nested workers must be able to make progress even when all workers submit.
        if (job->depth > 1 && job->unclaimed)
            prpl_cap_take(job);
        else
            pthread_cond_wait(&job->done, &prpl_caps.lock);
    }
    pthread_mutex_unlock(&prpl_caps.lock);
    pthread_cond_destroy(&job->done);
    --prpl_dispatch_depth;
}

typedef struct {
    size_t count;
    prpl_lane_action action;
    void *context;
} prpl_lane_group;

static void *prpl_lane_run(void *arg) {
    prpl_lane_group *group = arg;
    size_t outer = prpl_partition_width;
    prpl_partition_width = prpl_stride;
    for (size_t i = prpl_lane; i < group->count; i += prpl_stride)
        group->action(group->context, i);
    prpl_partition_width = outer;
    return NULL;
}

static void prpl_cap_dispatch(size_t count, prpl_lane_action action, void *context) {
    if (!count)
        return;
    prpl_lane_group group = {count, action, context};
    prpl_cap_job job = {0};
    size_t lane = prpl_lane, stride = prpl_stride;
    prpl_cap_submit(&job, prpl_lane_run, &group, count);
    prpl_lane = 0;
    prpl_stride = job.width;
    prpl_lane_run(&group);
    prpl_lane = lane;
    prpl_stride = stride;
    prpl_cap_finish(&job);
}
#endif
