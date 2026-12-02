---
name: ghidra
description: Running Ghidra headless on macOS (Homebrew install) to analyze binaries, e.g. Windows PE/x86 executables. Covers analyzeHeadless commands, read-only queries, writing GhidraScript Java scripts, API calls that work, reading results, and cross-checking with objdump. Use whenever Ghidra, analyzeHeadless or a Ghidra script is involved, or when reverse engineering an executable with Ghidra.
---

# Ghidra (headless, macOS)

Ghidra is the NSA's open-source reverse-engineering suite. Here it runs **headless** (no window), driven by small Java scripts, so every run is repeatable and its output can be reviewed.

## Keep this file up to date
This is a plain reference file inside the Gorky 17 project, not an installed Claude skill. `AGENTS.md` (the project's instructions) points here. It's written to be reusable, so it can be copied to other projects later.
- **Whenever you learn something general about Ghidra, add it here right away**: a command, an API call that works, a pitfall, a fix. Tell the user what you added; they commit it.
- Gorky-specific facts (paths, addresses, results) go in `PROJECT.md` and `ANALYSIS.md`, not here.
- Example scripts: `Tools/Analysis/Ghidra/Scripts/PrintStats.java` and `Tools/Analysis/Ghidra/Scripts/PrintGaps.java`.

## Install and setup (Homebrew)
- `brew install ghidra`. It's a **formula**, not a cask. It pulls in its own JDK (Ghidra 12.2 → `openjdk@25`).
- Check before installing: `brew info ghidra` and `brew deps --tree ghidra`. Only packages not yet installed are new.
- The JDK is **keg-only**: it isn't on PATH. Always set `JAVA_HOME`. Copy the value from Homebrew's wrapper:
  ```bash
  cat "$(brew --prefix)/bin/ghidraRun"
  ```
- `/opt/homebrew/opt/ghidra` is a symlink, and `find` doesn't follow it unless you use `find -L`.
- Headless launcher: `/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless`.
- Example scripts to learn the API from: `/opt/homebrew/opt/ghidra/libexec/Ghidra/Features/Base/ghidra_scripts/`.

```bash
export JAVA_HOME=/opt/homebrew/opt/openjdk@25/libexec/openjdk.jdk/Contents/Home
H=/opt/homebrew/opt/ghidra/libexec/support/analyzeHeadless
"$H"            # no arguments: prints usage, which proves Java and Ghidra load
```

## Core commands
A Ghidra **project** (`<Name>.gpr` + `<Name>.rep/`) stores everything the analysis learns. **The `.gpr` file is an empty (0-byte) marker**; all data lives in the `.rep/` folder. Opening the `.gpr` in an editor shows nothing. Open it from Ghidra instead (see "Browsing in the GUI"). Put it in a git-ignored output folder, apart from your scripts (e.g. `Output/GhidraProject/`, with logs in `Output/Logs/`), since it's derived from the binary. Prefer relative paths for `<projectDir>` and logs: a path with spaces breaks unquoted shell variables in check scripts. Ghidra makes `<projectDir>` absolute without resolving symbolic links and refuses it if any element starts with `.` (`Path element starting with '.' is not permitted`), for example when run from a worktree under `.claude/`: pass the link's resolved path (`pwd -P`) instead. Script, log and output paths may contain such elements.

**Import + full auto-analysis** (a 1 MB x86 exe takes about 30 s; the decompiler's switch analysis is the slowest part):
```bash
"$H" <projectDir> <ProjectName> -import <path/to/binary.exe> \
  -scriptPath <scriptsDir> -postScript PrintStats.java \
  -log <projectDir>/analysis.log > <projectDir>/run.out 2>&1
```

**Query an existing project without changing it** (the normal case):
```bash
"$H" <projectDir> <ProjectName> -process <binary.exe> -noanalysis -readOnly \
  -scriptPath <scriptsDir> -postScript MyScript.java [args...] > <projectDir>/MyScript.out 2>&1
grep "MyScript.java>" <projectDir>/MyScript.out
```
- `-process <name>` uses the program's name inside the project: the file name it was imported from.
- `-readOnly` means no changes are saved. `-noanalysis` means no re-analysis.
- **Changing the project** (creating functions, renaming): drop `-readOnly`. Make it a deliberate step and print counts before and after.

**Checking the run:**
- exit code 0, plus `REPORT: … succeeded` in the output
- `grep -c WARN` for warnings
- the `ANALYSIS TIMING` block lists each analyzer's time

## Writing scripts (Java)
- File name = class name. The class extends `ghidra.app.script.GhidraScript` and overrides `run()`. Add `// @category <Project>`. Ghidra compiles it on the fly; no build step.
- `println(...)` output appears as `INFO  <Script>.java> <text> (GhidraScript)`. Strip with:
  ```bash
  sed -E 's/^INFO  [A-Za-z]+\.java> //; s/ \(GhidraScript\) *$//'
  ```
- For bulk output, write files with plain Java I/O, taking the path from `getScriptArgs()`. Don't push large data through `println`.

### API calls that work (Ghidra 12.2)
- Functions:
  - `currentProgram.getFunctionManager().getFunctions(true)` iterates them
  - `f.getEntryPoint()`, `f.getBody()` (an `AddressSetView` of the address ranges it covers), `f.isThunk()`
  - `f.getSymbol().getSource()`: `SourceType.DEFAULT` means an unnamed `FUN_xxxxxxxx`. `ANALYSIS` is **not** the same as "recognized": in MSVC C++ binaries most of these are exception-handling pieces named `Unwind@<addr>` / `Catch@<addr>`. Count real library matches separately (names like `_malloc`, `__ftol`).
  - Function ID (library matching) recognized only 42 C runtime functions in a 1999 MSVC binary. Its databases match old compilers poorly. The statically linked C runtime sits at the end of `.text` (here from about 0x4f6000).
- Memory: `currentProgram.getMemory().getBlock(".text")` → `getStart()`, `getEnd()`
- Listing: `currentProgram.getListing()`
  - `listing.getInstructions(addrSet, true)` iterates instructions; `i.getLength()`, `i.getMinAddress()`, `i.getMaxAddress()`
  - `listing.getUndefinedRanges(addrSet, false, monitor)`: bytes that are neither instructions nor data
- `AddressSet` arithmetic: `add`, `subtract`, `intersect`, `getNumAddresses()`; iterate it for `AddressRange`s (`getMinAddress`, `getMaxAddress`, `getLength`)
- Classify an address: `fm.getFunctionAt(a)` (a function starts here), `fm.getFunctionContaining(a)` (inside one), `listing.getInstructionAt(a)` (decoded code), `listing.getInstructionContaining(a)` (the middle of an instruction, so not a real code pointer)
- Who refers to an address: `getReferencesTo(a)` gives `Reference`s; `r.getFromAddress()`. It's a code reference if `listing.getInstructionAt(from) != null`.
- Read raw memory: `currentProgram.getMemory().getInt(addr)` (little-endian; mask with `& 0xffffffffL`). `addr.getNewAddress(long)` makes an address from a number.
- Per function: `f.getCallingFunctions(monitor)`, `f.getCalledFunctions(monitor)`, `f.getCallingConventionName()`

### Changing the program from a script
- `disassemble(addr)` decodes code at an address (returns `false` if it can't). `createFunction(addr, null)` creates a function and lets Ghidra work out its body (returns `null` on failure). Decode first if there's no instruction at the address yet.
- `toAddr(long)` turns a number into an address.
- **Careful with `fm.getFunctionCount()`: it includes external (imported) functions**, while `fm.getFunctions(true)` iterates only functions inside the binary. Mixing the two makes counts look off by the number of imports (here 147). Count externals with `fm.getExternalFunctions()`.
- Constants inside instructions: `ins.getNumOperands()`, `ins.getScalar(op)` (may be `null`), `s.getUnsignedValue()`, `ins.getMnemonicString()`.
- Run **without `-readOnly`** to save. Headless then also does "ANALYZING changes made by post scripts" and saves ("Save succeeded").
- **Without `-noanalysis`, `-process` re-runs the full auto-analysis *before* the script.** A second pass can find extra functions by itself (here +3%). Add `-noanalysis` if you want only your script's effect; the follow-up analysis of your changes still runs.
- **Order matters when creating functions linked by tail calls.** If you create a stub (`mov ecx, X; jmp Y`) before its target Y, Ghidra follows the `jmp` and absorbs Y into the stub's body, so creating Y afterwards fails because it's "inside" the stub. Create the jump **targets first** (deepest first), then the stubs. Or detect `jmp <function start>` and treat it as a tail call.
- **Never create a function at an address already inside another function** (check `fm.getFunctionContaining(a)` first); it would split the owner wrongly. Skip such addresses and list them.
- **Splitting a function that absorbed its tail-call target** (see `SplitTailCalls.java`): `removeFunction(stub)`, then `createFunction(target)`, then `createFunction(stub)`. Afterwards the stub ends at its `jmp`.
- **Removing a function also removes its thunks**: functions that consist only of a `jmp` to it. Ghidra marks those as `thunk=true` and names them `thunk_FUN_…`. Diff the function list after any removal and re-create lost thunks.
- **Classifying undefined bytes** (not instructions, not defined data):
  1. Trim `90`/`CC` padding from both ends of each range; empty means padding.
  2. Check what's left for pointer tables (runs of code addresses), small-value index tables, or zeros.
  3. Otherwise it's probably code. A list of "typical openings" misses many real functions (e.g. ones starting with `fld`), so don't rely on it alone. Disassemble a few with `objdump`.
- **Dead code test:** collect every relative `call`/`jmp` target (`E8`/`E9` + rel32) and every 4-byte value in the file. Undecoded code whose start is in neither set is never referenced. If it *is* a call target, check where the call sites are. If all of them are in undecoded code too, the region is an unreachable island: dead code.
- **Verify after changing:** re-count in a separate read-only run, and diff a before/after function export by entry address (gone vs. new). Don't trust a script's own before/after count. Here an apparent "146 removed" turned out to be the import count, and the diff showed 0 gone.
- **Back up first:** close Ghidra, then copy `<Name>.gpr` + `<Name>.rep/` (`cp -Rp`) and check with `diff -rq`. Ghidra must be closed (no `*.lock` files) when you copy.
- **Filtering candidate function starts:** for MSVC, require a 16-byte boundary (here 768 of 770 vtable targets were). For constants, only accept targets that are **already decoded** code. An aligned undefined spot can be a data table inside `.text`, and forcing it to be decoded creates garbage functions.

### Running several scripts at once
- Several `-postScript Name.java arg…` pairs can follow one another in one `analyzeHeadless` call; each gets its own arguments.
- Pass **absolute** output paths. The script's working folder isn't guaranteed to be where you started the command.
- Building JSON by hand with `String.format` + `StringBuilder` works fine. Escape `\` and `"` in names.
- **JSON:** plain Java (the JDK) has no JSON library, but **Ghidra bundles Gson** (`Ghidra/Framework/Generic/lib/gson-2.13.2.jar`), so Ghidra scripts can `import com.google.gson.*` to read and write JSON properly. Outside Ghidra, use Python's built-in `json` instead.
- **Standalone Java** (outside Ghidra) runs without a separate compile step: `java File.java` (since Java 11). With Homebrew's keg-only JDK, call it via `$JAVA_HOME/bin/java`.

Example scripts from real use:
- [PrintStats.java](Scripts/PrintStats.java): function counts and code coverage of `.text`
- [PrintGaps.java](Scripts/PrintGaps.java): code outside functions and undefined bytes, by size
- [ExportFunctions.java](Scripts/ExportFunctions.java): all functions to JSON (entry, name, source, thunk, convention, ranges, caller/callee counts)
- [FindVTables.java](Scripts/FindVTables.java): tables of code pointers → JSON, vtable classification, and how many coverage gaps start at a vtable entry
- [CreateFunctions.java](Scripts/CreateFunctions.java): **changes the project**: creates functions from an address list plus constants that point to code (callbacks)
- [CheckCreated.java](Scripts/CheckCreated.java): read-only; checks that each address you created a function at still starts a function, or reports where it was merged
- [ClassifyOrphans.java](Scripts/ClassifyOrphans.java): read-only; classifies orphan code by how it's reached → JSON
- [PrintFunctionInfo.java](Scripts/PrintFunctionInfo.java): read-only lookup of addresses (owning function, noReturn, thunk, callers, references to it)
- [Decompile.java](Scripts/Decompile.java): read-only; Ghidra's decompiled C for the functions containing given addresses; `out=/abs/path.c` writes to a file
- [SplitTailCalls.java](Scripts/SplitTailCalls.java): **changes the project**; splits functions that absorbed their tail-call target (`stub:target` pairs)
- [ExportUndefined.java](Scripts/ExportUndefined.java): read-only; undefined ranges of `.text` with every reference into them → JSON
- [ClassifyUndefined.py](../Scripts/ClassifyUndefined.py): classifies those ranges by their bytes (padding, tables, function-like, other); Python, run with `python3 -I`

## Reading the results (x86 PE, MSVC)
- **"Decoded as instructions" vs. "inside functions"** are different records. Ghidra decodes code by following execution from known entry points (recursive descent). Separately, it creates functions at call targets. Code reached only through pointers (C++ virtual methods via vtables, callbacks) is often decoded but **not** registered as a function, or never decoded at all.
- **Padding:** MSVC starts functions on 16-byte boundaries and fills the space before them with `90` (NOP), sometimes `CC` (INT3). Many tiny undefined ranges ending on a 16-byte boundary are padding. Check: count runs ending at `address % 16 == 0`.
- **Don't trust the first bytes alone:** a block that starts with NOPs may be padding followed by a whole undecoded function. Disassemble a bit further.
- **Typical MSVC function openings:**
  - C++ exception-handling setup: `64 A1 00 00 00 00 6A FF 68 …` = `mov eax, fs:[0]; push -1; push handler`
  - methods with large locals: `81 EC xx xx 00 00` = `sub esp, N`
  - `this` arrives in `ecx` (`__thiscall`), and is often saved early with `mov esi, ecx` / `mov ebx, ecx`
- **Finding vtables:** scan `.rdata` (and `.data`) 4 bytes at a time, at addresses divisible by 4, for runs of values that point into `.text`. Classify each entry's target (see the API calls above).
  - A run whose entries point **inside** functions is a `switch` jump table, not a vtable.
  - A real vtable's start is referenced by code: the constructor stores it with `mov dword ptr [reg], <vtable>`.
  - **Without RTTI, MSVC puts vtables back to back.** A naive scan merges dozens of them into one run of 1,000+ entries. Split the run at every slot that code refers to. The same base-class method repeated N times in a run is the tell-tale sign of N merged derived-class vtables.
- **Callbacks:** a function whose address is only `push`ed as an argument (`push 0x4863c0` before a method call) gets decoded but **not** registered as a function. Look for immediate operands that point to code starts.
- **How is a function reached at all?** Search the raw file:
  1. for its address as a little-endian 4-byte value: that's a pointer (in a table, or an immediate in code)
  2. for `E8`/`E9` + rel32 where `address_of_instruction + 5 + rel == target`: that's a direct call or jump

  If neither finds anything, the function is most likely **dead code** the linker kept.
- **Global C++ objects (MSVC):** each one gets a tiny startup stub, often 10 bytes on a 16-byte boundary:
  - `call <construct>; jmp <register destructor>`, or
  - `jmp X` → `mov ecx, <object address>; jmp <constructor>`

  The C runtime runs them at startup from a **table of function pointers in `.data`** (`__xc_a`…`__xc_z`, run by `_initterm`). The table can contain **null slots** (`_initterm` skips them), so don't stop walking it at the first 0. Ghidra decodes these stubs but doesn't make them functions; they show up as "referenced only from data".
- **C++ exception handler stubs (MSVC):** `mov eax, <FuncInfo>; jmp __CxxFrameHandler`, one per function with exception handling, packed together near the `Unwind@` cleanup pieces (not aligned).
  - Function prologues reference them: `push -1; push <stub>; mov eax, fs:[0]`.
  - An alignment filter for function starts will skip them; handle them separately (byte pattern `B8 xx xx xx xx E9`).
- **Ghidra records `jmp <function start>` (a tail call) as a CALL reference.** So "the instruction before this is a call" doesn't prove the bytes after it are code following a call. It may be a jump, and the bytes after it the start of the next stub.
- **Classify orphan code by how it's reached:** called / jumped to from a function / falls through after a call / only from other orphan code / only from data (see `ClassifyOrphans.java`). Then look at a few of each by hand.
- **MSVC `switch` jump tables** (seen in a 1999 exe; useful for any decoder, not just Ghidra):
  - `cmp idx, N; ja default; jmp [idx*4 + table]` → N+1 entries
  - the bound in a register: `mov ebp, 4; cmp eax, ebp`
  - **two-level**: `mov cl, byte [eax + bytetable]; jmp [ecx*4 + table]`, where the `cmp` bounds `eax`; entries = max(byte table) + 1
  - a mask: `and edx, 3` → 4 entries
  - unoptimized code compares the variable, not the register: `cmp dword [ebp-0x10], N` … `mov edx, [ebp-0x10]`
  - the optimizer may put unrelated instructions (e.g. FPU) between `cmp` and `ja`

  **Don't find the `cmp` by decoding backwards from the jump.** A misaligned guess can decode cleanly, line up with the jump, and swallow the real `cmp`. Use the instructions you already decoded forward.
- **Finding where statically linked libraries start:** export the call graph and, for each candidate boundary B, count calls from functions at/after B into functions before B. Libraries sit after the program's code and almost never call back, so the count drops to ~0 at a library's start. The C runtime's only back call is startup → `WinMain`. Identify a library by its strings (error messages, copyright, version).
- **Import thunks** (`jmp [IAT entry]`) sit at the end of `.text`, among the C runtime. When attributing import calls to parts of the program, skip calls made *by* thunks, or every thunked import looks like a runtime call.
- **Identifying COM/DirectX usage:** Ghidra ships GUID name lists (`Ghidra/Features/Base/data/typeinfo/win32/msvcrt/iids.txt`, `guids.txt`, ~15,000 entries). Match every 16-byte value in the data sections against them (`FindKnownGuids.py`), then keep only the GUIDs that **code refers to**. Binaries that link `dxguid.lib` contain hundreds of unused DirectX GUIDs.
- **Reading COM calls in decompiled code:** `(**(code **)(*obj + 0x1c))(obj, …)` is a call to vtable slot 0x1c / 4 = 7. Count slots in the interface's declaration (QueryInterface = 0, AddRef = 1, Release = 2, …). `(**(code **)*obj)(obj, &IID, &out)` is `QueryInterface`.
- **Decompile instead of reading long disassembly**: `Decompile.java` prints C-like code for whole functions; much faster for understanding what a function does.
- **Self-modifying code check:** look at the section flags. If `.text` lacks WRITE and the binary doesn't import (or load with `GetProcAddress`) `VirtualProtect`/`WriteProcessMemory`/`FlushInstructionCache`, it can't patch its own code.
- **Arguments of API calls:** decode a few instructions before each call site and resolve pushed constants that point into **data** sections. Strings name DLLs, functions and file patterns; 16-byte values may be COM GUIDs (look them up). Constants pointing into code, or at import-table slots, produce fake "GUIDs"; skip them.
- **Which COM methods / DirectX calls are used** is hard to get statically (it needs data flow: which object sits in which register). When you'll write a replacement anyway, log every call in it instead.
- **Unresolved indirect jumps usually fall into a few kinds:** `jmp [IAT slot]` (an import thunk or tail call to an import), `jmp [reg+offset]` (virtual-method tail call), `jmp reg` after loading a global function pointer (hooks), hand-written runtime routines (`memcpy`/`memmove` with several small tables), and exception-unwinding continuations. List them all with their instruction text and classify; don't leave a bare count.
- **Shared code:** hand-written runtime assembly may `jmp` into the middle of another function. Ghidra assigns each byte to one function and ends the jumping function there, so an independent decoder will "reach more". That's not an error.
- **Data inside code:** decompiler warnings like "Could not follow disassembly flow into non-existing memory at 04040404" mean a data table was decoded as code.
- **Are C++ exceptions used? (MSVC)** Check three things:
  1. **Thrown at all:** count the callers of `__CxxThrowException@8`, the `throw` helper. Also count raw `E8` call sites, because Ghidra may link only some of them. Each throw site looks like `push <ThrowInfo>; push <object>; call __CxxThrowException@8`.
  2. **Caught:** `Catch@<addr>` functions are `catch` blocks.
  3. **Cleanup:** `Unwind@<addr>` functions run destructors while an exception passes through. They exist whenever exception handling is compiled in (`/GX`), even in code that never throws.

  `.?AV…@@` / `.?AU…@@` type names in a binary **without RTTI** are usually there because of exceptions: MSVC keeps type descriptors for thrown types so `catch` can match them. A handful of such names, all exception classes, is a strong sign of "exceptions on, RTTI off".

## Cross-checks without Ghidra (built into macOS)
- `objdump -h file.exe`: sections. `objdump -p file.exe`: headers and import DLLs.
- Disassemble a range with LLVM `objdump`:
  ```bash
  objdump -d --x86-asm-syntax=intel --start-address=0x41a0d8 --stop-address=0x41a130 file.exe
  ```
- Raw bytes: file offset = address − image base − section address + section raw offset. For a typical MSVC exe, `.text` is at address 0x1000 and raw offset 0x1000, so offset = address − 0x400000.
- Full import names: parse the PE import table with a short Python script (`python3 -I`); `objdump -p` only lists DLL names here.

## Browsing in the GUI
Good for learning: click through functions and see each one decompiled to C-like code.
1. Start Ghidra's window with `ghidraRun`, which Homebrew puts on PATH. It needs a minute the first time.
2. **File → Open Project…** and select the `.gpr` file.
3. In the project window, double-click the program (e.g. `gorky17.exe`). The **CodeBrowser** opens.
   - If Ghidra asks to analyze, answer **No**: the headless run already did that.
4. Useful panels:
   - **Symbol Tree** (left) → *Functions*
   - **Listing** (middle): the disassembly
   - **Decompile** (right): the C-like view
   - **G** jumps to an address (e.g. `414720`)
   - **Window → Functions** lists all functions with sizes
5. **Close Ghidra before running headless scripts.** An open project is locked, and `analyzeHeadless` will fail on it.
