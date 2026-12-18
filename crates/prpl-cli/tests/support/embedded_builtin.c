#include "embedded.h"
#include <stdio.h>

int main(void) {
    int status = prpl_embedded_run();
    fwrite(prpl_emb_stdout_ptr(), 1, prpl_emb_stdout_len(), stdout);
    fwrite(prpl_emb_stderr_ptr(), 1, prpl_emb_stderr_len(), stderr);
    return status;
}
