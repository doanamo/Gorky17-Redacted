#!/bin/bash
# Checks the boundary between the runtime and the bridge (Source/Bridge): the runtime's modules
# (Source/Runtime/src/**/*.rs) read like game code and leave the machine level to the bridge. Prints
# "ok"/"DIFF" lines like the other test scripts; exit code 1 if anything differs.
#
# Usage (from anywhere): Source/Verify/CheckBoundary.sh
#
# No module may contain, comments included:
#   - a hex literal in the game image's range 0x00400000-0x00ffffff (0x4570c0, 0x0045_70c0, ...):
#     game code, the C runtime, globals; the bridge declares them by name;
#   - "Cpu", rd8/rd16/rd32/wr8/wr16/wr32, call_guest (registers, guest memory, calls by address);
#   - "+ 0x" or "+0x" (struct offsets: the bridge declares fields);
#   - a constant named like a Windows or DirectX value (WM_, VK_, DDSD_, ERROR_, IID_, ...): the
#     bridge declares those, a module per API (bridge::windows::user32, directx, errors, ...).
# The bridge's types do the rest: handles and Vars give no address, and the traits that read
# memory or turn handles into numbers need a token only the bridge can make. The runtime denies
# unsafe code (main.rs); it is allowed only on the declarations of the platform modules (in their
# folder's mod.rs) and on main.rs's state global, each after a comment that says why.
#
# Modules are named by their path under Source/Runtime/src, without ".rs" (platform/mac/display).
#
# HOST lists host-side modules that never touch the game (pixels, keys, meshes, no `bridge`): their
# hex numbers are colours (0xRRGGBB) and key codes ("+ 0x20"), so the address and offset rules
# skip them; every other rule applies. A listed module those rules no longer hit is a DIFF too.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
source Tools/Analysis/Scripts/Expect.sh

HOST="render/textures/arrow platform/input render/models/loop_subdivision"

# Every finding as "<rule> <module>:<line>", for every module.
findings() {
    local f m
    while read -r f; do
        m=${f#Source/Runtime/src/}
        awk -v module="${m%.rs}" '
        function report(rule) { print rule, module ":" FNR }
        {
            line = $0
            # Hex literals in the game image (underscores and leading zeros ignored).
            s = line
            while (match(s, /0[xX][0-9a-fA-F_]+/)) {
                h = tolower(substr(s, RSTART + 2, RLENGTH - 2)); s = substr(s, RSTART + RLENGTH)
                gsub(/_/, "", h); sub(/^0+/, "", h)
                if (length(h) == 6 && h ~ /^[4-9a-f]/) { report("address"); break }
            }
            if (line ~ /(^|[^A-Za-z0-9_])Cpu([^A-Za-z0-9_]|$)/) report("cpu")
            if (line ~ /(^|[^A-Za-z0-9_])(rd|wr)(8|16|32)([^A-Za-z0-9_]|$)/) report("memory")
            if (line ~ /(^|[^A-Za-z0-9_])call_guest([^A-Za-z0-9_]|$)/) report("call_guest")
            # An unsafe allow: kept until the next code line, which must declare a module.
            if (allow && line !~ /^[ \t]*(\/\/|#)/) { if (line !~ /^(pub )?mod [a-z_0-9]+;/ && module != "main") report("unsafe"); allow = 0 }
            if (line ~ /allow[(][^)]*unsafe_code/) allow = 1
            if (line ~ /[+] *0[xX]/) report("offset")
            if (line ~ /^[ \t]*(pub(\([a-z]+\))? )?const (IDOK|(WM|VK|MK|PM|GWL|SWP|LB|DD[A-Z0-9]*|D3D[A-Z0-9]*|IID|CLSID|MSPID|MS_E|STREAMSTATE|E|S|REGDB_E|ERROR|HKEY|REG|GENERIC|CREATE|OPEN|TRUNCATE|PAGE|FILE_ATTRIBUTE|MEM|HEAP|LCMAP|INVALID_HANDLE|QSTAT)_[A-Z0-9_]*):/) report("winapi")
        }' "$f"
    done < <(find Source/Runtime/src -name '*.rs' | sort)
}

listed() { case " $(echo $2) " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

all="$(findings)"
# The findings for one rule (HOST modules: not the address and offset rules).
of() {
    local rule="$1" r loc out=""
    while read -r r loc; do
        [ "$r" = "$rule" ] || continue
        case $rule in address|offset) listed "${loc%%:*}" "$HOST" && continue ;; esac
        out="$out${out:+, }$loc"
    done <<< "$all"
    echo "$out"
}

echo "== The runtime names no machine-level detail"
expect "no game addresses (hex 0x00400000-0x00ffffff)" "$(of address)" ""
expect "no Cpu"                                     "$(of cpu)" ""
expect "no rd8/16/32, wr8/16/32"                    "$(of memory)" ""
expect "no call_guest"                              "$(of call_guest)" ""
expect "no + 0x offsets"                            "$(of offset)" ""
expect "no Windows API constants (the bridge's)"    "$(of winapi)" ""

echo "== Unsafe code only in the platform modules"
expect "the runtime denies unsafe code"             "$(grep -c '^#!\[deny(unsafe_code)\]' Source/Runtime/src/main.rs)" "1"
expect "allowed only on module declarations"        "$(of unsafe)" ""
# Each allow says why: right after a comment that starts "// Unsafe: ", or with a comment on its
# own line ("// see STATE").
unexplained() {
    awk '/^\/\/ Unsafe: / { ok = 1; next } /^\/\// { next }
         /allow[(][^)]*unsafe_code/ && $0 !~ /\/\/ / && !ok { print FNR } { ok = 0 }' "$1" | paste -sd, -
}
expect "every allow says why"                       "$(find Source/Runtime/src -name '*.rs' | sort | while read -r f; do l=$(unexplained "$f"); [ -n "$l" ] && printf '%s:%s ' "${f#Source/Runtime/src/}" "$l"; done)" ""
expect "(an allow without a reason is found)"       "$(unexplained <(printf '// Unsafe: x\n#[allow(unsafe_code)]\nmod a;\n// other\n#[allow(unsafe_code)]\nmod b;\n'))" "5"

# The host list may only shrink: every listed module exists and still needs to be on it.
stale=""
for m in $HOST; do
    if [ ! -f "Source/Runtime/src/$m.rs" ]; then stale="$stale${stale:+, }$m (gone)"
    elif ! grep -qE "^(address|offset) $m:" <<< "$all"; then stale="$stale${stale:+, }$m (host rules not needed)"
    fi
done
expect "host list: all still needed" "$stale" ""
expect_summary "CheckBoundary"
