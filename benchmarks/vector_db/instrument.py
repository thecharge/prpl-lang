"""Add observations to emitted C without changing the release compiler or runner."""
from pathlib import Path
import re
import sys

LOCKS = {
    "server->schedule": "SCHEDULE", "prpl_caps.lock": "CAP", "pool->mu": "GREP",
    "g_prpl_otel_writer": "OTEL", "g_prpl_fs_lock": "FILES",
}


def once(source, anchor, code):
    if source.count(anchor) != 1:
        raise ValueError(f"Expected one generated site for {anchor}")
    return source.replace(anchor, anchor + "\n" + code)


def locks(source):
    for name, kind in LOCKS.items():
        source = source.replace(f"pthread_mutex_lock(&{name});", f"trace_mutex(&{name}, {kind});")
        source = source.replace(f"pthread_mutex_unlock(&{name});",
                                f"do {{ trace_leave({kind}); pthread_mutex_unlock(&{name}); }} while (0);")
        source = re.sub(r"pthread_cond_wait\(([^,]+), &" + re.escape(name) + r"\);",
                        rf"trace_sleep(\1, &{name}, {kind});", source)
    for op, kind in (("rdlock", "CATALOG_READ"), ("wrlock", "CATALOG_WRITE")):
        source = source.replace(f"pthread_rwlock_{op}(&server->state);",
                                f"trace_rw(&server->state, {kind});")
    source = source.replace("pthread_rwlock_unlock(&server->state);",
                            "trace_leave(trace_catalog); pthread_rwlock_unlock(&server->state);")
    if re.search(r"pthread_(mutex_lock|rwlock_[rw][dr]lock|cond_wait)\(", source):
        raise ValueError("Unclassified lock")
    return source


def observe(source):
    source = locks(source)
    source = once(source, '#define PRPL_ATOMIC_WRITE "atomic"', '#include "lock_trace.h"')
    source = once(source, "static bool prpl_http_handle(prpl_http_server *server, int fd) {",
                  "trace_request = (trace_http){.recv = trace_now()};")
    source = once(source, "status = prpl_http_decode(fd, &input, server->limits, &req);",
                  "trace_request.decode = trace_now();")
    source = once(source, "prpl_http_send_response(out->fd, out->head, (size_t)out->length, out->body, out->size);",
                  "trace_request.reply = trace_now();")
    source = once(source, "atomic_fetch_add(&server->queued, 1);", """
        trace_request.enqueue = trace_now();
        unsigned batch = atomic_fetch_add(&trace_batch_count, 1);
        assert(batch < 64);
        trace_batches[batch] = trace_request;""")
    source = once(source, "prpl_storage scratch;\n#if defined(PRPL_MEM_ENGINE_TREE)\n    prpl_http_root root;",
                  "trace_segment *observation;")
    source = once(source, "const prpl_vboard_t *previous = prpl_isolated_board;", """
        unsigned slot = atomic_fetch_add(&trace_job_count, 1);
        assert(slot < 8192);
        trace_job = part->observation = &trace_jobs[slot];
        trace_job->owner = part->target;
        trace_job->dequeue = trace_now();""")
    source = once(source, "__atomic_exchange_n(&part->target->table, part->root.next, __ATOMIC_ACQ_REL);",
                  "part->observation->swap = trace_now();")
    worker = "append_group" if "prpl_fn_append_group(" in source else "consume_batch"
    begin = source.index("static prpl_val_t prpl_fn_" + worker +
                         "(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {")
    end = source.index("\n}", begin)
    function = once(source[begin:end], "(void)prpl_v_vectors;", "trace_job->scale = trace_now();")
    source = source[:begin] + function + source[end:]
    for name, field in (("plan_batch", "plan"), ("publish_batch", "end")):
        source = once(source, f"prpl_val_t _res = prpl_fn_raw___m0__{name}(_env, _argc, _argv);",
                      f"trace_job->{field} = trace_now();")
    source = once(source, 'prpl_otel_span_t _osp = prpl_otel_span_enter("index.publish_edges");',
                  "trace_job->publish = trace_now();")
    return once(source, 'prpl_otel_span_t _osp = prpl_otel_span_enter("search.parse_query");', """
        unsigned query = atomic_fetch_add(&trace_queries, 1) + 1;
        if (query == 1 || query == 5000) trace_totals(query);
        if (query == 1) trace_output();""")


if __name__ == "__main__":
    Path(sys.argv[2]).write_text(observe(Path(sys.argv[1]).read_text()))
