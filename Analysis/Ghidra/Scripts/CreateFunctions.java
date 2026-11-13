// CHANGES THE PROJECT: creates functions at addresses we know are function starts.
//  1. every address listed in a text file (one hex address per line), e.g. vtable targets
//  2. callbacks: code addresses used as instruction constants (push 0x4863c0, mov [x], 0x...)
//     that start on a 16-byte boundary, are already decoded as code, and belong to no function yet
// Usage: -postScript CreateFunctions.java <targets.txt>   (run WITHOUT -readOnly / -noanalysis,
//        so Ghidra saves and re-analyzes the changes afterwards). Back up the project first.
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.scalar.Scalar;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.*;

public class CreateFunctions extends GhidraScript {

    private FunctionManager fm;
    private Listing listing;
    private int created, disassembled, failed, skipped, insideOther;
    private final List<String> failures = new ArrayList<>();
    private final List<String> insideExamples = new ArrayList<>();

    @Override
    protected void run() throws Exception {
        fm = currentProgram.getFunctionManager();
        listing = currentProgram.getListing();
        // Count only functions inside the binary (getFunctionCount() would include imports).
        int before = countInternal();

        // 1. Targets from the file
        List<String> lines = Files.readAllLines(Paths.get(getScriptArgs()[0]));
        for (String line : lines) {
            line = line.trim();
            if (!line.isEmpty()) make(toAddr(Long.decode(line)));
        }
        println(String.format("file targets: %d -> created %d, disassembled first %d, already existed %d, inside another function (skipped) %d, failed %d",
            lines.size(), created, disassembled, skipped, insideOther, failed));
        for (String x : insideExamples) println("  inside: " + x);
        int fromFile = created;

        // 2. Callbacks: constants in instructions that point to unowned code starts
        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        long lo = text.getStart().getOffset(), hi = text.getEnd().getOffset();
        Set<Address> callbackTargets = new TreeSet<>();
        Map<String, Integer> byMnemonic = new TreeMap<>();
        InstructionIterator it = listing.getInstructions(text.getStart(), true);
        while (it.hasNext() && !monitor.isCancelled()) {
            Instruction ins = it.next();
            if (ins.getMinAddress().getOffset() > hi) break;
            for (int op = 0; op < ins.getNumOperands(); op++) {
                Scalar s = ins.getScalar(op);
                if (s == null) continue;
                long v = s.getUnsignedValue();
                if (v < lo || v > hi || v % 16 != 0) continue;
                Address t = toAddr(v);
                if (fm.getFunctionContaining(t) != null) continue;
                // Only already-decoded code: an undefined aligned spot could be data inside .text.
                if (listing.getInstructionAt(t) == null) continue;
                if (callbackTargets.add(t)) byMnemonic.merge(ins.getMnemonicString(), 1, Integer::sum);
            }
        }
        for (Address t : callbackTargets) make(t);
        println(String.format("callback targets: %d (by instruction: %s) -> created %d",
            callbackTargets.size(), byMnemonic, created - fromFile));

        int after = countInternal();
        println(String.format("internal functions: %d before, %d after (+%d); failed: %d",
            before, after, after - before, failed));
        for (String f : failures.subList(0, Math.min(10, failures.size()))) println("  failed: " + f);
    }

    private int countInternal() {
        int n = 0;
        for (Function f : fm.getFunctions(true)) n++;
        return n;
    }

    private void make(Address a) {
        if (fm.getFunctionAt(a) != null) { skipped++; return; }
        // Never split an existing function: skip addresses that are already inside one.
        Function owner = fm.getFunctionContaining(a);
        if (owner != null) {
            insideOther++;
            if (insideExamples.size() < 8) insideExamples.add(a + " in " + owner.getName());
            return;
        }
        if (listing.getInstructionAt(a) == null) {
            if (!disassemble(a)) { failed++; failures.add(a + " (could not disassemble)"); return; }
            disassembled++;
        }
        if (createFunction(a, null) != null) created++;
        else { failed++; failures.add(a + " (createFunction returned null)"); }
    }
}
