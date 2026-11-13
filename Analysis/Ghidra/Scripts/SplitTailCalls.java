// CHANGES THE PROJECT: fixes functions that absorbed their tail-call target.
// For each "stub:target" pair: remove the stub's function, create the target's function
// first, then re-create the stub. Because the target is then a function, Ghidra treats the
// stub's final jmp as a tail call that leaves the stub instead of continuing into it.
// Usage: -postScript SplitTailCalls.java 0x4c91b0:0x4c91c0 0x418d20:0x418d30 ...
//        (run WITHOUT -readOnly). Back up the project first.
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;

public class SplitTailCalls extends GhidraScript {

    @Override
    protected void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        for (String pair : getScriptArgs()) {
            String[] p = pair.split(":");
            Address stub = toAddr(Long.decode(p[0])), target = toAddr(Long.decode(p[1]));
            Function old = fm.getFunctionAt(stub);
            if (old == null) { println(pair + ": no function at stub, skipped"); continue; }
            if (!old.getBody().contains(target)) { println(pair + ": target not inside stub, skipped"); continue; }
            long oldSize = old.getBody().getNumAddresses();

            removeFunction(old);
            Function t = createFunction(target, null);
            Function s = createFunction(stub, null);
            println(String.format("%s: stub was %d bytes -> stub now %s bytes, target now %s bytes",
                pair, oldSize,
                s == null ? "FAILED" : String.valueOf(s.getBody().getNumAddresses()),
                t == null ? "FAILED" : String.valueOf(t.getBody().getNumAddresses())));
        }
    }
}
