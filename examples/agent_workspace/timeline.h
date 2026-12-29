// A bounded virtual view over the most recent tool events. Each pane has its own process.
#ifndef WORKSPACE_TIMELINE_H
#define WORKSPACE_TIMELINE_H
enum { ROWS_KEPT = 2048, ROW_BYTES = 1024 };
struct timeline {
    char rows[ROWS_KEPT][ROW_BYTES];
    int64_t total, tools, started, first;
    bool pending;
};

static int64_t clock_ms(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now))
        return -1;
    return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static int64_t slot(int64_t total, int64_t back) {
    prpl_val_t args[] = {pv_int(total), pv_int(back), pv_int(ROWS_KEPT)};
    return prpl_fn_timeline_slot(NULL, 3, args).as.i;
}

static void record_tool(struct timeline *log, const char *line) {
    ++log->tools;
    char *row = log->rows[slot(++log->total, 0)];
    size_t n = strlen(line);
    if (n >= ROW_BYTES) {
        n = ROW_BYTES - 4;
        while (n && ((unsigned char)line[n] & 0xc0) == 0x80)
            --n;
        memcpy(row, line, n);
        memcpy(row + n, "...", sizeof("..."));
    } else {
        memcpy(row, line, n + 1);
    }
    log->pending = true;
}

static void display_tool(struct timeline *log) {
    if (!log->pending)
        return;
    log->pending = false;
    printf("\n#%lld ", (long long)log->total);
    visible(log->rows[slot(log->total, 0)]);
    putchar('\n');
}

static void search_tools(struct timeline *log, const char *query) {
    prpl_arena_mark_t mark = prpl_arena_save();
    int64_t kept = log->total < ROWS_KEPT ? log->total : ROWS_KEPT;
    printf("Tool timeline %lld/%lld\n", (long long)kept, (long long)log->total);
    int shown = 0;
    for (int64_t i = 0; i < kept && shown < 8; ++i) {
        const char *row = log->rows[slot(log->total, i)];
        if (strstr(row, query)) {
            printf("#%lld ", (long long)(log->total - i));
            visible(row);
            putchar('\n');
            ++shown;
        }
    }
    if (!shown)
        puts("No matching tool events");
    fputs("You > ", stdout);
    fflush(stdout);
    prpl_arena_rewind(mark);
}

static bool observe(struct timeline *log, prpl_val_t event, const char *text, bool starting) {
    const char *kind = pv_to_str(pv_rec_get_field(event, "kind"));
    if (starting) {
        log->tools = 0;
        log->started = clock_ms();
        log->first = -1;
    }
    if (!strcmp(kind, "tool")) {
        record_tool(log, text);
        return true;
    }
    display_tool(log);
    if (!strcmp(kind, "assistant") && *text && log->first < 0)
        log->first = clock_ms() - log->started;
    if (strcmp(kind, "finished"))
        return false;
    prpl_val_t args[] = {pv_int(clock_ms() - log->started), pv_int(log->first),
                         pv_rec_get_field(event, "count"), pv_rec_get_field(event, "capacity"),
                         pv_int(log->tools)};
    visible(text);
    putchar('\n');
    visible(pv_to_str(prpl_fn_turn_summary(NULL, 5, args)));
    putchar('\n');
    return true;
}
#endif
