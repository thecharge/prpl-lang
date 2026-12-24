set pagination off
set confirm off
python
import gdb

saved = ("rbx", "rbp", "r12", "r13", "r14", "r15")

def check(valid, message):
    if not valid:
        raise gdb.GdbError(message)

def registers(frame):
    return [int(frame.read_register(key)) for key in saved]

def advance(command):
    gdb.execute(command, to_string=True)
    return gdb.newest_frame()

def entry(frame):
    check(int(frame.read_register("rdx")) == 129, "unexpected size")
    sp = int(frame.read_register("rsp"))
    check(sp % 16 == 8, "wrong entry stack alignment")
    return registers(frame), sp

def leave(state):
    frame = advance("finish")
    check(registers(frame) == state[0], "changed nonvolatile registers")
    check(int(frame.read_register("rsp")) == state[1] + 8, "wrong return stack")
    check(int(frame.read_register("rax")) == 2113536, "wrong signed result")

def inspect():
    direct = "pv_signed_product"
    targets = {"pv_signed_avx2": "vpmaddwd", "pv_signed_wide": "vpmaddwd", "pv_signed_vnni": "vpdpbusd"}
    points = [gdb.Breakpoint("*" + f, internal=True) for f in [direct, *targets]]
    outer = advance("run")
    check(outer.name() == direct, "did not enter dispatcher")
    caller = entry(outer)
    frame = advance("continue")
    name = frame.name()
    check(name in targets, "no eligible vector kernel")
    state = entry(frame)
    for i in range(160):
        asm = frame.architecture().disassemble(frame.pc(), count=1)[0]["asm"]
        if targets[name] in asm:
            break
        frame = advance("stepi")
    else:
        raise gdb.GdbError("did not reach vector body")
    while frame and frame.type() == gdb.INLINE_FRAME:
        frame = frame.older()
    check(frame and frame.name() == name, "wrong machine frame")
    frame.select()
    names = []
    while frame and len(names) < 4:
        names.append(frame.name())
        if len(names) == 2:
            check(registers(frame) == state[0], "bad saved kernel registers")
        frame = frame.older()
    check(names == [name, direct, "pv_packed_vector_dot", "main"], "wrong unwind chain")
    leave(state)
    leave(caller)
    gdb.execute("continue", to_string=True)
    check(int(gdb.parse_and_eval("$_exitcode")) == 0, "fixture did not exit cleanly")
    check(sum(p.hit_count for p in points) == 2, "rejected layout reached a kernel")
    print("verified " + " -> ".join(names))

inspect()
end
