#ifndef PRPL_TEST_WORKSPACE_H
#define PRPL_TEST_WORKSPACE_H

#include "test_config.h"
#include <assert.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Each test executable owns a private working directory, including child processes. */
typedef struct {
    int previous;
    char *path;
} prpl_test_workspace;

static prpl_test_workspace prpl_test_enter(void) {
    const char *root = getenv(PRPL_ENV_TMPDIR);
    if (!root || !*root)
#ifdef P_tmpdir
        root = P_tmpdir;
#else
        root = ".";
#endif
    const char suffix[] = "/prpl-test-XXXXXX";
    size_t len = strlen(root);
    char *path = malloc(len + sizeof suffix);
    assert(path != NULL);
    memcpy(path, root, len);
    memcpy(path + len, suffix, sizeof suffix);
    int previous = open(".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    assert(previous >= 0);
    assert(mkdtemp(path) != NULL);
    assert(chdir(path) == 0);
    return (prpl_test_workspace){previous, path};
}

static void prpl_test_leave(prpl_test_workspace workspace) {
    assert(fchdir(workspace.previous) == 0);
    assert(close(workspace.previous) == 0);
    assert(rmdir(workspace.path) == 0);
    free(workspace.path);
}

#endif
