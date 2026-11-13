// Read-only: classifies every "orphan code" range (decoded instructions that belong to no
// function) by how execution can reach its first instruction, and writes the details to JSON.
// Categories (first match wins):
//   called          - a CALL instruction targets it (should be a function start)
//   jumpFromFunc    - a jump from inside a function targets it (likely an unattached piece of that function)
//   afterCall       - the previous instruction is a CALL that would fall through into it
//                     (Ghidra probably thinks that callee never returns)
//   fallthrough     - the previous instruction (not a call) falls through into it
//   jumpFromOrphan  - only jumps from other orphan code reach it
//   dataRef         - only data/constant references point to it
//   unreferenced    - nothing found
// Usage: -postScript ClassifyOrphans.java <output.json>   (run with -readOnly)
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.Reference;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.*;

public class ClassifyOrphans extends GhidraScript {

    @Override
    protected void run() throws Exception {
        Listing listing = currentProgram.getListing();
        FunctionManager fm = currentProgram.getFunctionManager();
        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        AddressSet textSet = new AddressSet(text.getStart(), text.getEnd());

        AddressSet inFunctions = new AddressSet();
        for (Function f : fm.getFunctions(true)) inFunctions.add(f.getBody());
        AddressSet instr = new AddressSet();
        InstructionIterator it = listing.getInstructions(textSet, true);
        while (it.hasNext()) { Instruction i = it.next(); instr.add(i.getMinAddress(), i.getMaxAddress()); }
        AddressSetView orphans = instr.subtract(inFunctions);

        Map<String, long[]> stats = new TreeMap<>();            // category -> {ranges, bytes}
        Map<String, List<String>> examples = new TreeMap<>();
        Map<String, Integer> afterCallCallees = new TreeMap<>();
        List<String> records = new ArrayList<>();

        for (AddressRange r : orphans) {
            Address s = r.getMinAddress();
            String cat = null, detail = "";

            boolean jumpFromOrphan = false, dataRef = false;
            for (Reference ref : getReferencesTo(s)) {
                Address from = ref.getFromAddress();
                Instruction fi = listing.getInstructionAt(from);
                if (ref.getReferenceType().isCall()) { cat = "called"; detail = "from " + from; break; }
                if (ref.getReferenceType().isJump() && fi != null) {
                    Function owner = fm.getFunctionContaining(from);
                    if (owner != null) { cat = "jumpFromFunc"; detail = "from " + from + " in " + owner.getName(); break; }
                    jumpFromOrphan = true;
                } else dataRef = true;
            }
            if (cat == null) {
                Instruction prev = listing.getInstructionBefore(s);
                if (prev != null && s.equals(prev.getMaxAddress().next())
                        && (prev.getFlowType().isFallthrough() || prev.getFlowType().isCall())) {
                    if (prev.getFlowType().isCall()) {
                        Address[] flows = prev.getFlows();
                        Function callee = flows.length > 0 ? fm.getFunctionAt(flows[0]) : null;
                        String name = callee != null ? callee.getName() : (flows.length > 0 ? "?" + flows[0] : "indirect");
                        cat = "afterCall"; detail = "after call to " + name + " at " + prev.getMinAddress();
                        afterCallCallees.merge(name, 1, Integer::sum);
                    } else { cat = "fallthrough"; detail = "after " + prev.getMnemonicString() + " at " + prev.getMinAddress(); }
                }
            }
            if (cat == null) cat = jumpFromOrphan ? "jumpFromOrphan" : dataRef ? "dataRef" : "unreferenced";

            long[] st = stats.computeIfAbsent(cat, k -> new long[2]);
            st[0]++; st[1] += r.getLength();
            List<String> ex = examples.computeIfAbsent(cat, k -> new ArrayList<>());
            if (ex.size() < 4 || r.getLength() > 1000) ex.add(String.format("%s (%d B) %s", s, r.getLength(), detail));
            records.add(String.format("  {\"start\": \"0x%s\", \"end\": \"0x%s\", \"size\": %d, \"category\": \"%s\", \"detail\": \"%s\"}",
                s, r.getMaxAddress(), r.getLength(), cat, detail));
        }

        try (PrintWriter w = new PrintWriter(new FileWriter(getScriptArgs()[0]))) {
            w.println("[\n" + String.join(",\n", records) + "\n]");
        }

        println("==== ORPHAN CODE BY HOW IT IS REACHED ====");
        for (Map.Entry<String, long[]> e : stats.entrySet()) {
            println(String.format("  %-15s %5d ranges %7d bytes", e.getKey(), e.getValue()[0], e.getValue()[1]));
            for (String x : examples.get(e.getKey())) println("      e.g. " + x);
        }
        println("afterCall, by callee (top):");
        afterCallCallees.entrySet().stream().sorted((a, b) -> b.getValue() - a.getValue()).limit(8)
            .forEach(e -> println(String.format("      %-28s %4d", e.getKey(), e.getValue())));
        println("wrote " + records.size() + " ranges to " + getScriptArgs()[0]);
    }
}
