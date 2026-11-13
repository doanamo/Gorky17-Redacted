// Read-only lookup: prints what Ghidra knows about the function at or around each given address.
// Usage: -postScript PrintFunctionInfo.java 0x431020 0x4c91a0 ...
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.Reference;

public class PrintFunctionInfo extends GhidraScript {

    @Override
    protected void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        for (String arg : getScriptArgs()) {
            Address a = toAddr(Long.decode(arg));
            Function f = fm.getFunctionContaining(a);
            StringBuilder refs = new StringBuilder();
            int n = 0;
            for (Reference r : getReferencesTo(a)) {
                if (n++ < 6) refs.append(String.format(" %s(%s)", r.getFromAddress(), r.getReferenceType()));
            }
            if (f == null) {
                println(String.format("%s: no function; %d refs to it:%s", a, n, refs));
                continue;
            }
            println(String.format("%s: in %s (entry %s, size %d, noReturn=%b, thunk=%b, convention=%s, callers=%d); %d refs to %s:%s",
                a, f.getName(), f.getEntryPoint(), f.getBody().getNumAddresses(), f.hasNoReturn(), f.isThunk(),
                f.getCallingConventionName(), f.getCallingFunctions(monitor).size(), n, a, refs));
        }
    }
}
