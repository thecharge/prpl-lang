// Delimit one PRPL event per line and keep only the session ID between events.
#define main prpl_local_init
#include "local.c"
#undef main

static bool options(int argc, char **argv, const char **parent, const char **profile) {
    for (int i = 2; i < argc; i += 2) {
        if (i + 1 == argc || !*argv[i + 1])
            return false;
        if (!strcmp(argv[i], "--fork") && !**parent)
            *parent = argv[i + 1];
        else if (!strcmp(argv[i], "--model") && !**profile)
            *profile = argv[i + 1];
        else
            return false;
    }
    return true;
}

int main(int argc, char **argv) {
    char sid[37] = {0}, line[262146];
    const char *parent = "", *profile = "";
    if (argc < 2 || !*argv[1] || strspn(argv[1], "0123456789") != strlen(argv[1]) ||
        !options(argc, argv, &parent, &profile))
        return 125;
    long port = strtol(argv[1], NULL, 10);
    if (port < 1 || port > 65535 || prpl_local_init(argc, argv))
        return 125;
    while (fgets(line, sizeof(line), stdin)) {
        char *end = strchr(line, '\n');
        if (!end)
            return 3;
        *end = 0;
        prpl_arena_mark_t mark = prpl_arena_save();
        prpl_val_t args[] = {pv_int(port), pv_text(sid), pv_text(line), pv_text(parent),
                             pv_text(profile)};
        const char *result = pv_to_str(prpl_fn_local_event(NULL, 5, args));
        if (*result)
            parent = "";
        if (strlen(result) >= sizeof(sid) || fflush(stdout))
            return 125;
        memmove(sid, result, strlen(result) + 1);
        prpl_arena_rewind(mark);
    }
    return ferror(stdin) ? 125 : 0;
}
