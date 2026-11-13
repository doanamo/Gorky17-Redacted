// Read-only: exports every undefined range of .text (bytes that are neither instructions nor
// defined data) with all references that point into it, so they can be classified later.
// Usage: -postScript ExportUndefined.java <output.json>   (run with -readOnly)
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.*;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.*;

public class ExportUndefined extends GhidraScript {

    @Override
    protected void run() throws Exception {
        Listing listing = currentProgram.getListing();
        FunctionManager fm = currentProgram.getFunctionManager();
        ReferenceManager rm = currentProgram.getReferenceManager();
        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        AddressSetView undefined = listing.getUndefinedRanges(
            new AddressSet(text.getStart(), text.getEnd()), false, monitor);

        List<String> records = new ArrayList<>();
        int withRefs = 0;
        for (AddressRange r : undefined) {
            List<String> refs = new ArrayList<>();
            AddressIterator dests = rm.getReferenceDestinationIterator(new AddressSet(r), true);
            while (dests.hasNext()) {
                Address to = dests.next();
                for (Reference ref : rm.getReferencesTo(to)) {
                    Address from = ref.getFromAddress();
                    Function owner = fm.getFunctionContaining(from);
                    Instruction fi = listing.getInstructionAt(from);
                    if (refs.size() < 12) refs.add(String.format(
                        "{\"to\": \"0x%s\", \"from\": \"0x%s\", \"type\": \"%s\", \"fromCode\": %b, \"fromFunction\": \"%s\"%s}",
                        to, from, ref.getReferenceType(), fi != null,
                        owner == null ? "" : owner.getName(),
                        fi == null ? "" : ", \"fromInstr\": \"" + fi.toString().replace("\"", "'") + "\""));
                }
            }
            if (!refs.isEmpty()) withRefs++;
            records.add(String.format("  {\"start\": \"0x%s\", \"end\": \"0x%s\", \"size\": %d, \"refs\": [%s]}",
                r.getMinAddress(), r.getMaxAddress(), r.getLength(), String.join(", ", refs)));
        }
        try (PrintWriter w = new PrintWriter(new FileWriter(getScriptArgs()[0]))) {
            w.println("[\n" + String.join(",\n", records) + "\n]");
        }
        println(String.format("exported %d undefined ranges (%d bytes), %d with references into them",
            records.size(), undefined.getNumAddresses(), withRefs));
    }
}
