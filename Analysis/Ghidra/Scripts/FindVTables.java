// Finds tables of code pointers in .rdata/.data (vtable candidates), classifies
// every entry by what Ghidra currently has at the target, writes them to JSON,
// and measures how many coverage gaps start at a vtable entry.
// Usage: -postScript FindVTables.java <output.json>     (run with -readOnly)
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.Reference;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.*;

public class FindVTables extends GhidraScript {

    private Listing listing;
    private FunctionManager fm;
    private long textStart, textEnd;

    @Override
    protected void run() throws Exception {
        String out = getScriptArgs()[0];
        listing = currentProgram.getListing();
        fm = currentProgram.getFunctionManager();
        Memory mem = currentProgram.getMemory();
        MemoryBlock text = mem.getBlock(".text");
        textStart = text.getStart().getOffset();
        textEnd = text.getEnd().getOffset();

        List<String> records = new ArrayList<>();
        Map<String, Integer> kindCount = new TreeMap<>();
        Map<String, Integer> entryClassInVtables = new TreeMap<>();
        Set<Long> vtTargets = new TreeSet<>();          // orphan/undefined targets of vtable candidates
        int vtEntries = 0;

        for (String blockName : new String[] {".rdata", ".data"}) {
            MemoryBlock b = mem.getBlock(blockName);
            if (b == null) continue;
            Address a = b.getStart();
            long first = (a.getOffset() + 3) & ~3L;
            a = a.getNewAddress(first);
            List<Address> run = new ArrayList<>();
            while (a.compareTo(b.getEnd()) <= 0 && !monitor.isCancelled()) {
                long v = b.isInitialized() && a.add(3).compareTo(b.getEnd()) <= 0
                        ? (mem.getInt(a) & 0xffffffffL) : -1;
                // Without RTTI, MSVC vtables sit back to back. Start a new table at
                // any slot that code refers to (a constructor storing its vtable).
                boolean referenced = hasCodeRef(a);
                if (v >= textStart && v <= textEnd && !(referenced && !run.isEmpty())) {
                    run.add(a);
                } else if (v >= textStart && v <= textEnd) {
                    if (run.size() >= 2) {
                        String kind = handleRun(blockName, run, records, entryClassInVtables, vtTargets);
                        kindCount.merge(kind, 1, Integer::sum);
                        if (kind.equals("vtable")) vtEntries += run.size();
                    }
                    run.clear();
                    run.add(a);
                } else {
                    if (run.size() >= 2) {
                        String kind = handleRun(blockName, run, records, entryClassInVtables, vtTargets);
                        kindCount.merge(kind, 1, Integer::sum);
                        if (kind.equals("vtable")) vtEntries += run.size();
                    }
                    run.clear();
                }
                a = a.add(4);
            }
        }

        try (PrintWriter w = new PrintWriter(new FileWriter(out))) {
            w.println("[");
            w.println(String.join(",\n", records));
            w.println("]");
        }

        // Measurement: which coverage gaps begin at (or within 16 bytes before) a vtable target?
        MemoryBlock textBlock = text;
        AddressSet textSet = new AddressSet(textBlock.getStart(), textBlock.getEnd());
        AddressSet inFunctions = new AddressSet();
        for (Function f : fm.getFunctions(true)) inFunctions.add(f.getBody());
        AddressSet instr = new AddressSet();
        InstructionIterator it = listing.getInstructions(textSet, true);
        while (it.hasNext()) { Instruction i = it.next(); instr.add(i.getMinAddress(), i.getMaxAddress()); }

        println("==== TABLES OF CODE POINTERS ====");
        for (Map.Entry<String, Integer> e : kindCount.entrySet())
            println(String.format("  %-14s %5d tables", e.getKey(), e.getValue()));
        println(String.format("vtable candidates hold %d entries; by target:", vtEntries));
        for (Map.Entry<String, Integer> e : entryClassInVtables.entrySet())
            println(String.format("  %-14s %5d", e.getKey(), e.getValue()));
        println(String.format("distinct orphan/undefined targets in vtables: %d", vtTargets.size()));
        measure("ORPHAN CODE ranges", instr.subtract(inFunctions), vtTargets);
        measure("UNDEFINED ranges", listing.getUndefinedRanges(textSet, false, monitor), vtTargets);
        println("wrote " + records.size() + " tables to " + out);
    }

    private String handleRun(String block, List<Address> run, List<String> records,
                             Map<String, Integer> entryClassInVtables, Set<Long> vtTargets) throws Exception {
        Memory mem = currentProgram.getMemory();
        List<String> entries = new ArrayList<>();
        List<String> classes = new ArrayList<>();
        int inside = 0, mid = 0;
        for (Address slot : run) {
            Address t = slot.getNewAddress(mem.getInt(slot) & 0xffffffffL);
            String c = classify(t);
            if (c.equals("insideFunction")) inside++;
            if (c.equals("midInstruction")) mid++;
            classes.add(c);
            entries.add(String.format("{\"target\": \"0x%s\", \"class\": \"%s\"}", t, c));
        }

        // Who refers to the table's first slot? Code references hint at a constructor.
        List<String> refs = new ArrayList<>();
        int codeRefs = 0;
        for (Reference r : getReferencesTo(run.get(0))) {
            if (listing.getInstructionAt(r.getFromAddress()) != null) codeRefs++;
            if (refs.size() < 10) refs.add("\"0x" + r.getFromAddress() + "\"");
        }

        String kind;
        if (inside == 0 && mid == 0 && codeRefs > 0) kind = "vtable";
        else if (inside > run.size() / 2) kind = "jumpTableLike";
        else if (inside == 0 && mid == 0) kind = "unreferenced";
        else kind = "mixed";

        if (kind.equals("vtable")) {
            for (int i = 0; i < run.size(); i++) {
                String c = classes.get(i);
                entryClassInVtables.merge(c, 1, Integer::sum);
                if (c.equals("orphan") || c.equals("undefined"))
                    vtTargets.add(mem.getInt(run.get(i)) & 0xffffffffL);
            }
        }

        records.add(String.format(
            "  {\"address\": \"0x%s\", \"section\": \"%s\", \"kind\": \"%s\", \"length\": %d, " +
            "\"codeRefs\": %d, \"refsFrom\": [%s], \"entries\": [%s]}",
            run.get(0), block, kind, run.size(), codeRefs, String.join(", ", refs), String.join(", ", entries)));
        return kind;
    }

    private boolean hasCodeRef(Address a) {
        for (Reference r : getReferencesTo(a))
            if (listing.getInstructionAt(r.getFromAddress()) != null) return true;
        return false;
    }

    private String classify(Address t) {
        if (fm.getFunctionAt(t) != null) return "function";
        if (fm.getFunctionContaining(t) != null) return "insideFunction";
        if (listing.getInstructionAt(t) != null) return "orphan";
        if (listing.getInstructionContaining(t) != null) return "midInstruction";
        return "undefined";
    }

    private void measure(String title, AddressSetView gaps, Set<Long> targets) {
        int ranges = 0, explained = 0;
        long bytes = 0, explainedBytes = 0;
        for (AddressRange r : gaps) {
            ranges++;
            bytes += r.getLength();
            long s = r.getMinAddress().getOffset();
            Long t = ((TreeSet<Long>) targets).ceiling(s);
            if (t != null && t - s < 16 && t <= r.getMaxAddress().getOffset()) {
                explained++;
                explainedBytes += r.getLength();
            }
        }
        println(String.format("%s: %d of %d ranges (%d of %d bytes, %.1f%%) start at a vtable target",
            title, explained, ranges, explainedBytes, bytes, bytes == 0 ? 0.0 : 100.0 * explainedBytes / bytes));
    }
}
