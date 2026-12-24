/* Host adapter for a freestanding PRPL image. Observe the target's exit and both streams. */
#include "embedded.h"
#include <setjmp.h>
#include <stdio.h>

static jmp_buf handler;
static int32_t result;

static void stop(int32_t code) {
    result = code;
    longjmp(handler, 1);
}

int main(void) {
    prpl_emb_set_trap_hook(stop);
    if (setjmp(handler) == 0)
        result = prpl_embedded_run();
    if (fwrite(prpl_emb_stdout_ptr(), 1, prpl_emb_stdout_len(), stdout) != prpl_emb_stdout_len() ||
        fwrite(prpl_emb_stderr_ptr(), 1, prpl_emb_stderr_len(), stderr) != prpl_emb_stderr_len())
        return 125;
    return result;
}
