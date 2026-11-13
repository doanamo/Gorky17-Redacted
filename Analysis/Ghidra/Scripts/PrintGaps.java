// Lists the parts of .text that are not inside any function:
//  (a) decoded instructions that belong to no function ("orphan code")
//  (b) bytes that are neither instructions nor data ("undefined")
// Prints counts by size and the largest ranges. Reads only.
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import java.util.*;

public class PrintGaps extends GhidraScript {

    @Override
    protected void run() throws Exception {
        Listing listing = currentProgram.getListing();
        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        AddressSet textSet = new AddressSet(text.getStart(), text.getEnd());

        AddressSet inFunctions = new AddressSet();
        for (Function f : currentProgram.getFunctionManager().getFunctions(true))
            inFunctions.add(f.getBody());

        AddressSet instr = new AddressSet();
        InstructionIterator it = listing.getInstructions(textSet, true);
        while (it.hasNext()) {
            Instruction i = it.next();
            instr.add(i.getMinAddress(), i.getMaxAddress());
        }

        report("ORPHAN CODE (instructions outside functions)", instr.subtract(inFunctions));
        report("UNDEFINED BYTES", listing.getUndefinedRanges(textSet, false, monitor));
    }

    private void report(String title, AddressSetView set) throws Exception {
        List<AddressRange> ranges = new ArrayList<>();
        for (AddressRange r : set) ranges.add(r);
        long[] buckets = new long[5]; // <16, <256, <4K, <64K, >=64K
        long[] bucketBytes = new long[5];
        for (AddressRange r : ranges) {
            long n = r.getLength();
            int b = n < 16 ? 0 : n < 256 ? 1 : n < 4096 ? 2 : n < 65536 ? 3 : 4;
            buckets[b]++; bucketBytes[b] += n;
        }
        println("==== " + title + " ====");
        println(String.format("ranges: %d, bytes: %d", ranges.size(), set.getNumAddresses()));
        String[] names = {"<16 B", "16-255 B", "256 B-4 KB", "4-64 KB", ">=64 KB"};
        for (int i = 0; i < 5; i++)
            println(String.format("  %-11s %6d ranges %8d bytes", names[i], buckets[i], bucketBytes[i]));
        ranges.sort((a, b) -> Long.compare(b.getLength(), a.getLength()));
        println("  largest:");
        for (int i = 0; i < Math.min(8, ranges.size()); i++) {
            AddressRange r = ranges.get(i);
            println(String.format("    %s-%s  %d bytes", r.getMinAddress(), r.getMaxAddress(), r.getLength()));
        }
    }
}
