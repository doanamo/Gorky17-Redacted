// Read-only: exports the call graph as JSON: one record per call site.
// For each call/jump-to-function reference inside a function: the caller's entry, the call
// site, the callee's entry, and if the callee is an imported (external) function, its DLL
// and name. Calls through a thunk to an import are resolved to the import.
// Usage: -postScript ExportCallGraph.java <output.json>   (run with -readOnly)
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.*;

public class ExportCallGraph extends GhidraScript {

    @Override
    protected void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        ReferenceManager rm = currentProgram.getReferenceManager();
        List<String> records = new ArrayList<>();
        int toImports = 0;
        for (Function caller : fm.getFunctions(true)) {
            for (Address site : rm.getReferenceSourceIterator(caller.getBody(), true)) {
                for (Reference ref : rm.getReferencesFrom(site)) {
                    RefType t = ref.getReferenceType();
                    if (!t.isCall() && !(t.isJump() && fm.getFunctionAt(ref.getToAddress()) != null)) continue;
                    Address to = ref.getToAddress();
                    Function callee = fm.getFunctionAt(to);
                    if (callee == null && to.isExternalAddress()) callee = fm.getReferencedFunction(to);
                    if (callee == null) {
                        Symbol s = currentProgram.getSymbolTable().getPrimarySymbol(to);
                        if (s != null && s.isExternal()) callee = (Function) s.getObject();
                    }
                    if (callee == null) continue;
                    // Follow thunks to the import they forward to
                    Function target = callee;
                    if (target.isThunk() && target.getThunkedFunction(true) != null) target = target.getThunkedFunction(true);
                    String imp = "";
                    if (target.isExternal()) {
                        ExternalLocation loc = target.getExternalLocation();
                        imp = String.format(", \"import\": \"%s!%s\"", loc.getLibraryName(), loc.getLabel());
                        toImports++;
                    }
                    records.add(String.format("  {\"caller\": \"0x%s\", \"site\": \"0x%s\", \"callee\": \"%s\", \"kind\": \"%s\"%s}",
                        caller.getEntryPoint(), site,
                        target.isExternal() ? "external" : "0x" + target.getEntryPoint(),
                        t.isCall() ? "call" : "jump", imp));
                }
            }
        }
        try (PrintWriter w = new PrintWriter(new FileWriter(getScriptArgs()[0]))) {
            w.println("[\n" + String.join(",\n", records) + "\n]");
        }
        println(String.format("exported %d call sites (%d to imported functions) to %s", records.size(), toImports, getScriptArgs()[0]));
    }
}
