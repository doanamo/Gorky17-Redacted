// Prints a short summary of what Ghidra's auto-analysis found.
// Run as a -postScript of analyzeHeadless. Reads only; changes nothing.
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.address.AddressSetView;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.SourceType;

public class PrintStats extends GhidraScript {

    @Override
    protected void run() throws Exception {
        Listing listing = currentProgram.getListing();
        MemoryBlock text = currentProgram.getMemory().getBlock(".text");
        AddressSet textSet = new AddressSet(text.getStart(), text.getEnd());

        int total = 0, thunks = 0, named = 0, autoNamed = 0;
        AddressSet inFunctions = new AddressSet();
        for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
            total++;
            if (f.isThunk()) thunks++;
            // Default names look like FUN_00401000; anything else was recognised
            // (Function ID library match, entry point, import thunk, ...).
            if (f.getSymbol().getSource() == SourceType.DEFAULT) autoNamed++; else named++;
            inFunctions.add(f.getBody());
        }

        // Bytes of .text that Ghidra decoded as instructions.
        long instrBytes = 0;
        InstructionIterator it = listing.getInstructions(textSet, true);
        while (it.hasNext()) instrBytes += it.next().getLength();

        // Bytes of .text that are neither instructions nor defined data.
        long undefinedBytes = 0;
        AddressSetView undefined = listing.getUndefinedRanges(textSet, false, monitor);
        undefinedBytes = undefined.getNumAddresses();

        long textSize = textSet.getNumAddresses();
        long covered = inFunctions.intersect(textSet).getNumAddresses();

        println("==== GORKY17 STATS ====");
        println(String.format("functions total      : %d", total));
        // getFunctionCount() also counts external functions (imports), which getFunctions(true) skips.
        int externals = 0;
        for (Function f : currentProgram.getFunctionManager().getExternalFunctions()) externals++;
        println(String.format("  (external/imported : %d; getFunctionCount() = %d)",
            externals, currentProgram.getFunctionManager().getFunctionCount()));
        println(String.format("  recognised (named)  : %d", named));
        println(String.format("  unnamed (FUN_...)   : %d", autoNamed));
        println(String.format("  thunks              : %d", thunks));
        println(String.format(".text size           : %d bytes", textSize));
        println(String.format("  as instructions     : %d (%.1f%%)", instrBytes, 100.0 * instrBytes / textSize));
        println(String.format("  inside functions    : %d (%.1f%%)", covered, 100.0 * covered / textSize));
        println(String.format("  undefined           : %d (%.1f%%)", undefinedBytes, 100.0 * undefinedBytes / textSize));
        println("=======================");
    }
}
