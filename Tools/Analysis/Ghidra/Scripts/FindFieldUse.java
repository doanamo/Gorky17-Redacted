// Read-only: lists the functions with an instruction that has the given displacement as an operand
// (a structure field: [reg + 0x36c]) and how many such instructions each has.
// Usage: -postScript FindFieldUse.java out=/abs/path.txt 0x36c [0x368 ...]   (run with -readOnly)
// Prints one block per displacement: "field 0x36c: <function> @ <entry>: <n> uses".
// @category Gorky17

import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.LinkedHashMap;
import java.util.Map;

public class FindFieldUse extends GhidraScript {

    @Override
    protected void run() throws Exception {
        String outPath = null;
        java.util.List<String> fields = new java.util.ArrayList<>();
        for (String arg : getScriptArgs()) {
            if (arg.startsWith("out=")) outPath = arg.substring(4); else fields.add(arg);
        }
        StringBuilder all = new StringBuilder();
        for (String field : fields) {
            long want = Long.decode(field);
            Map<Function, Integer> counts = new LinkedHashMap<>();
            InstructionIterator it = currentProgram.getListing().getInstructions(true);
            while (it.hasNext()) {
                Instruction ins = it.next();
                for (int op = 0; op < ins.getNumOperands(); op++) {
                    boolean hit = false;
                    for (Object o : ins.getOpObjects(op)) {
                        if (o instanceof ghidra.program.model.scalar.Scalar s && s.getValue() == want
                                && ins.getOperandRefType(op) != null && ins.toString().contains("[")) hit = true;
                    }
                    if (hit) {
                        Function f = currentProgram.getFunctionManager().getFunctionContaining(ins.getAddress());
                        if (f != null) counts.merge(f, 1, Integer::sum);
                    }
                }
            }
            for (Map.Entry<Function, Integer> e : counts.entrySet()) {
                all.append("field ").append(field).append(": ").append(e.getKey().getName()).append(" @ ")
                   .append(e.getKey().getEntryPoint()).append(": ").append(e.getValue()).append(" uses\n");
            }
        }
        if (outPath != null) {
            try (PrintWriter w = new PrintWriter(new FileWriter(outPath))) { w.print(all); }
            println("wrote " + outPath);
        } else {
            print(all.toString());
        }
    }
}
