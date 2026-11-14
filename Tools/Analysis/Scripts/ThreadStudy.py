"""How the game's second thread runs, and how the main thread talks to it (Phase 3, R0).

From raw bytes and the call graph:
1. imports: callers of the thread functions (CreateThread, ExitThread, Sleep) and of any
   synchronization function (critical sections, events, mutexes, semaphores, WaitFor..., TLS,
   Interlocked...). The functions that call Sleep.
2. start: the thread's start address (the `push imm32` of a function entry before CreateThread).
3. flags: which functions write the byte flags given on the command line (`mov byte [abs], imm8`
   = c6 05, `mov [abs], r8` = 88 05/0d/15/1d/25/2d/35/3d), with the value when it is an immediate.
4. hang: functions that read the busy flag once and then jump to themselves while it is set
   (`mov al,[busy]; test al,al; je +2; jmp $` = a0 <busy> 84 c0 74 02 eb fe), and how many places
   call them.
5. drawing: everything the thread body reaches through direct calls (its own Windows calls
   excluded): does any of it call Sleep, and which Windows functions does it call.

Prints "RESULT ..." lines.

Usage: python3 -I Tools/Analysis/Scripts/ThreadStudy.py <gorky17.exe> <Functions.json> <CallGraph.json>
           BUSY_FLAG ENABLE_FLAG
"""
import json
import struct
import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from ReadPE32 import Image  # noqa: E402

THREAD = ("KERNEL32.DLL!CreateThread", "KERNEL32.DLL!ExitThread", "KERNEL32.DLL!Sleep")
SYNC_WORDS = ("CriticalSection", "Event", "Mutex", "Semaphore", "WaitFor", "Interlocked", "Tls",
              "SuspendThread", "ResumeThread", "TerminateThread", "SignalObjectAndWait")


def main(argv):
    img = Image(argv[0])
    functions = json.load(open(argv[1]))
    graph = json.load(open(argv[2]))
    busy, enable = int(argv[3], 16), int(argv[4], 16)
    ranges = sorted((int(a, 16), int(b, 16), int(f["entry"], 16)) for f in functions for a, b in f["ranges"])
    entries = {int(f["entry"], 16) for f in functions}

    def owner(addr):
        for a, b, e in ranges:
            if a <= addr <= b:
                return e
        return None

    # 1. Thread and synchronization imports.
    ext = [e for e in graph if e["callee"] == "external"]
    for name in THREAD:
        sites = [e for e in ext if e["import"] == name]
        print(f"{name}: {len(sites)} call(s): " + ", ".join(f"{e['site']} in {e['caller']}" for e in sites))
        print(f"RESULT calls {name.split('!')[1]}={len(sites)}")
    sync = sorted({e["import"] for e in ext if any(w in e["import"] for w in SYNC_WORDS)})
    print(f"RESULT sync-functions={len(sync)} {','.join(sync)}")
    sleepers = sorted({int(e["caller"], 16) for e in ext if e["import"] == THREAD[2]})
    print(f"RESULT sleep-functions={','.join(f'{s:#x}' for s in sleepers)}")

    # 2. The start address: the last `push imm32` of a function entry before CreateThread.
    for e in ext:
        if e["import"] != THREAD[0]:
            continue
        site = int(e["site"], 16)
        before = img.read(site - 0x20, 0x20)
        starts = [struct.unpack_from("<I", before, i + 1)[0] for i in range(len(before) - 4) if before[i] == 0x68]
        starts = [s for s in starts if s in entries]
        print(f"RESULT thread-start={starts[-1]:#x}" if starts else "RESULT thread-start=none")
        body = starts[-1]

    # 3. Writes to the flags.
    start = img.text_start
    code = img.read(start, img.code_end - start)
    for flag, label in ((busy, "busy"), (enable, "enable")):
        target = struct.pack("<I", flag)
        writes = []
        i = code.find(target)
        while i != -1:
            if i >= 2 and code[i - 2] == 0xC6 and code[i - 1] == 0x05:      # mov byte [flag], imm8
                writes.append((start + i - 2, str(code[i + 4])))
            elif i >= 2 and code[i - 2] == 0x88 and code[i - 1] in (0x05, 0x0D, 0x15, 0x1D, 0x25, 0x2D, 0x35, 0x3D):
                writes.append((start + i - 2, "register"))                    # mov [flag], r8
            i = code.find(target, i + 1)
        writers = sorted({owner(a) for a, _ in writes})
        print(f"{label} flag {flag:#x}: {len(writes)} write(s): "
              + ", ".join(f"{a:#x} ({v}) in {owner(a):#x}" for a, v in writes))
        print(f"RESULT {label}-writers={','.join(f'{w:#x}' for w in writers)}")
        if flag == enable:
            outside = [(a, v) for a, v in writes if owner(a) not in sleepers + [body]]
            ones = sum(v == "1" for _, v in outside)
            zeros = sum(v == "0" for _, v in outside)
            print(f"RESULT enable-writes-elsewhere set={ones} cleared={zeros} "
                  f"functions={len({owner(a) for a, _ in outside})}")

    # 4. The busy wait that never re-reads the flag.
    pattern = b"\xa0" + struct.pack("<I", busy) + b"\x84\xc0\x74\x02\xeb\xfe"
    hangs = []
    i = code.find(pattern)
    while i != -1:
        hangs.append(start + i)
        i = code.find(pattern, i + 1)
    for h in hangs:
        callers = [e for e in graph if e["callee"] != "external" and int(e["callee"], 16) == owner(h)]
        print(f"busy wait at {h:#x} in {owner(h):#x}: jmp to itself at {h + 9:#x}; "
              f"{len(callers)} call site(s) in {len({e['caller'] for e in callers})} function(s)")
        print(f"RESULT hang-wait={owner(h):#x} jmp-self={h + 9:#x} callers={len(callers)}")
    if not hangs:
        print("RESULT hang-wait=none")

    # 5. What the thread body reaches while it draws (direct calls only).
    calls = {}
    for e in graph:
        calls.setdefault(int(e["caller"], 16), []).append(e)
    first = [int(e["callee"], 16) for e in calls.get(body, []) if e["callee"] != "external"]
    seen, todo, imports = set(), list(first), set()
    while todo:
        f = todo.pop()
        if f in seen:
            continue
        seen.add(f)
        for e in calls.get(f, []):
            if e["callee"] == "external":
                imports.add(e["import"])
            else:
                todo.append(int(e["callee"], 16))
    print(f"thread body {body:#x} calls {', '.join(f'{f:#x}' for f in sorted(set(first)))}")
    print(f"RESULT drawing-functions={len(seen)} reaches-sleep={'yes' if THREAD[2] in imports else 'no'} "
          f"imports={len(imports)}")
    print("drawing calls these Windows functions: " + ", ".join(sorted(imports)))


if __name__ == "__main__":
    main(sys.argv[1:])
