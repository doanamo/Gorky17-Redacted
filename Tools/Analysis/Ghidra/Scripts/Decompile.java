// Read-only: prints Ghidra's decompiled C for the functions containing the given addresses.
// Usage: -postScript Decompile.java 0x437640 0x4378c0 ...   (run with -readOnly)
//        Output goes to the log; with an output file as first argument ("out=/abs/path.c")
//        it is written there instead.
// @category Gorky17

import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import java.io.FileWriter;
import java.io.PrintWriter;

public class Decompile extends GhidraScript {

    @Override
    protected void run() throws Exception {
        DecompInterface dec = new DecompInterface();
        dec.openProgram(currentProgram);
        StringBuilder all = new StringBuilder();
        String outPath = null;
        for (String arg : getScriptArgs()) {
            if (arg.startsWith("out=")) { outPath = arg.substring(4); continue; }
            Address a = toAddr(Long.decode(arg));
            Function f = currentProgram.getFunctionManager().getFunctionContaining(a);
            if (f == null) { all.append("// ").append(arg).append(": no function\n\n"); continue; }
            DecompileResults r = dec.decompileFunction(f, 60, monitor);
            all.append("// ===== ").append(f.getName()).append(" @ ").append(f.getEntryPoint()).append(" =====\n");
            all.append(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// decompile failed: " + r.getErrorMessage());
            all.append("\n");
        }
        dec.dispose();
        if (outPath != null) {
            try (PrintWriter w = new PrintWriter(new FileWriter(outPath))) { w.print(all); }
            println("wrote " + outPath);
        } else {
            for (String line : all.toString().split("\n")) println(line);
        }
    }
}
