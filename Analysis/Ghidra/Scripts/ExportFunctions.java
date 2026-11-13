// Exports every function Ghidra knows to a JSON file.
// Usage: -postScript ExportFunctions.java <output.json>     (run with -readOnly)
// One record per function: entry, name, how it was named, thunk flag, no-return flag,
// calling convention, body ranges, size, caller/callee counts.
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.AddressRange;
import ghidra.program.model.listing.Function;
import java.io.FileWriter;
import java.io.PrintWriter;

public class ExportFunctions extends GhidraScript {

    @Override
    protected void run() throws Exception {
        String out = getScriptArgs()[0];
        int count = 0;
        try (PrintWriter w = new PrintWriter(new FileWriter(out))) {
            w.println("[");
            boolean first = true;
            for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
                StringBuilder ranges = new StringBuilder();
                for (AddressRange r : f.getBody()) {
                    if (ranges.length() > 0) ranges.append(", ");
                    ranges.append(String.format("[\"0x%s\", \"0x%s\"]", r.getMinAddress(), r.getMaxAddress()));
                }
                String rec = String.format(
                    "  {\"entry\": \"0x%s\", \"name\": \"%s\", \"source\": \"%s\", \"thunk\": %b, \"noReturn\": %b, " +
                    "\"convention\": \"%s\", \"size\": %d, \"callers\": %d, \"callees\": %d, \"ranges\": [%s]}",
                    f.getEntryPoint(), esc(f.getName()), f.getSymbol().getSource(), f.isThunk(), f.hasNoReturn(),
                    esc(f.getCallingConventionName()), f.getBody().getNumAddresses(),
                    f.getCallingFunctions(monitor).size(), f.getCalledFunctions(monitor).size(),
                    ranges);
                w.print(first ? "" : ",\n");
                w.print(rec);
                first = false;
                count++;
            }
            w.println("\n]");
        }
        println("exported " + count + " functions to " + out);
    }

    private static String esc(String s) {
        return s == null ? "" : s.replace("\\", "\\\\").replace("\"", "\\\"");
    }
}
