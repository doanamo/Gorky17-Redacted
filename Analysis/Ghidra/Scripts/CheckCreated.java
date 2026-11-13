// Read-only check after CreateFunctions.java: for every address we created a function at
// (the targets file + code addresses used as instruction constants), report whether a
// function still starts there, or the address got merged into another function, or is unowned.
// Usage: -postScript CheckCreated.java <targets.txt>   (run with -readOnly)
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.scalar.Scalar;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.*;

public class CheckCreated extends GhidraScript {

    @Override
    protected void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        Listing listing = currentProgram.getListing();

        Map<Address, String> origin = new TreeMap<>();
        for (String line : Files.readAllLines(Paths.get(getScriptArgs()[0])))
            if (!line.trim().isEmpty()) origin.put(toAddr(Long.decode(line.trim())), "vtable");

        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        long lo = text.getStart().getOffset(), hi = text.getEnd().getOffset();
        InstructionIterator it = listing.getInstructions(text.getStart(), true);
        while (it.hasNext()) {
            Instruction ins = it.next();
            if (ins.getMinAddress().getOffset() > hi) break;
            for (int op = 0; op < ins.getNumOperands(); op++) {
                Scalar s = ins.getScalar(op);
                if (s == null) continue;
                long v = s.getUnsignedValue();
                if (v < lo || v > hi || v % 16 != 0) continue;
                Address t = toAddr(v);
                if (listing.getInstructionAt(t) != null) origin.putIfAbsent(t, "constant");
            }
        }

        Map<String, Integer> counts = new TreeMap<>();
        Map<String, List<String>> examples = new TreeMap<>();
        for (Map.Entry<Address, String> e : origin.entrySet()) {
            Address a = e.getKey();
            String status;
            String detail = "";
            if (fm.getFunctionAt(a) != null) status = "function";
            else {
                Function owner = fm.getFunctionContaining(a);
                if (owner != null) {
                    status = "merged";
                    detail = " into " + owner.getName() + " (" + owner.getEntryPoint() + ", size " + owner.getBody().getNumAddresses() + ")";
                } else status = listing.getInstructionAt(a) != null ? "unowned code" : "undefined";
            }
            String key = e.getValue() + " / " + status;
            counts.merge(key, 1, Integer::sum);
            List<String> ex = examples.computeIfAbsent(key, k -> new ArrayList<>());
            if (ex.size() < 6) ex.add(a + detail);
        }
        println("==== CHECK CREATED (" + origin.size() + " addresses) ====");
        for (Map.Entry<String, Integer> e : counts.entrySet()) {
            println(String.format("  %-26s %5d", e.getKey(), e.getValue()));
            if (!e.getKey().endsWith("/ function"))
                for (String x : examples.get(e.getKey())) println("      e.g. " + x);
        }
    }
}
