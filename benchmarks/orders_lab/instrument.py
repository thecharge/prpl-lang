"""Verify the five supplied inputs before adapting private copies for a matched run."""
import hashlib
import re

DIGESTS = {
    "orders_all.prpl": "d6aa0b8b73bf7fc60ede16ced86dd907bad441dec8180c0800ac2e6c3826274a",
    "orders_few.prpl": "b44601ea11d8a15fda9a8d96620389accf87b1dccfe97b14c0db26ffb76a25e9",
    "prpl_lab.c": "4fa374df5beb81e97a2593e121af96097d4fd05948281fe27b8dea1d8e0d9b64",
    "run_lab.sh": "d210cd9bb467ff42a7b7b55d10b14e6007bef8f005cc53ba4e81b60005157f21",
    "speculate.c": "8685f8df3b25ac68412bd40f259db2b6c59089c505982ad62ee85a057d764067",
}

ROW = """static inline Row row(int64_t i) {
    return (Row){i * 7 % 200, i / 200 % 4, i * 13 % 100 + 1, i * 7919 % 1000001};
}"""
CLOCK = """static double lab_ms(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) abort();
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_lab(directory):
    files = {}
    for name, expected in DIGESTS.items():
        data = (directory / name).read_bytes()
        if digest(data) != expected:
            raise ValueError(f"{name} differs from the reviewed lab")
        files[name] = data.decode()
    return files


def once(source, pattern, replacement):
    result, count = re.subn(pattern, replacement, source, flags=re.MULTILINE)
    if count != 1:
        raise ValueError(f"expected exactly one {pattern}, found {count}")
    return result


def same_rows(source):
    source = once(source, r"^static inline Row row\(int64_t i\) \{\n[^\n]+\n[^\n]+\n}", ROW)
    source = once(source, "rep < 7", "rep < 1")
    # Include the dictionary and block index in construction, retain six decimals of ms.
    source = once(source, "    double t0 = now\\(\\);\n", "")
    source = once(source, "^    int64_t blocks =", "    double t0 = now();\n    int64_t blocks =")
    return once(source, r"build_ms %\.1f query_ms %\.3f", "build_ms %.6f query_ms %.6f")


def surround(source, pattern, phase):
    def timer(match):
        return (f"    const double {phase}_t = lab_ms();\n{match[0]}\n"
                f"    const double {phase}_ms = lab_ms() - {phase}_t;\n"
                f'    printf("{phase}_ms %.6f\\n", {phase}_ms);')
    return once(source, pattern, timer)


def time_generated(source, query):
    source = once(source, "^int main\\(", CLOCK + "int main(")
    source = surround(source, r"^ +prpl_val_t prpl_v_rows = pv_bind\(prpl_fn_build\(.+;$", "build")
    pattern = rf"^ +prpl_v_t = pv_add\(prpl_v_t, prpl_fn_{query}\(.+;$"
    return surround(source, pattern, "query")


def oracle():
    all_rows = few = count = 0
    for i in range(1_000_000):
        value = (1 + 13 * i % 100) * (7919 * i % 1_000_001)
        all_rows += value
        if (i // 200) % 4 == 2 and f"bg{7 * i % 200}".upper() == "BG7":
            count += 1
            few += value
    return {"all": {"rows": 1_000_000, "sum": all_rows}, "few": {"rows": count, "sum": few}}
