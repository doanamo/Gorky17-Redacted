#!/bin/bash
# Checks the boundary between the runtime and the bridge (Source/Bridge): the runtime's modules
# (Source/Runtime/src/*.rs) read like game code and leave the machine level to the bridge. Prints
# "ok"/"DIFF" lines like the other test scripts; exit code 1 if anything differs.
#
# Usage (from anywhere): Source/Verify/CheckBoundary.sh
#
# A checked module may not contain, comments included:
#   - a hex literal in the game image's range 0x00400000-0x00ffffff (0x4570c0, 0x0045_70c0, ...):
#     game code, the C runtime, globals; the bridge declares them by name;
#   - "raw::" or "bridge::raw" (the machine-level API for unported modules);
#   - "Cpu", rd8/rd16/rd32/wr8/wr16/wr32, call_guest (registers, guest memory, calls by address);
#   - the bridge under another name ("use bridge as", "bridge::{self as", "extern crate bridge as",
#     "raw as"), which would hide raw:: from the rule above;
#   - "+ 0x" or "+0x" (struct offsets: the bridge declares fields).
# The bridge's types do the rest: handles and Vars give no address, and the traits that read
# memory or turn handles into numbers need a token only the bridge can make.
# hooks.rs is checked too, but it also installs the hooks of the unported modules: there
# `raw::replace`, `raw::legacy` and `raw::address` (and importing `raw`) are allowed; every other
# raw:: use is not.
#
# UNPORTED lists the modules not yet ported to the bridge's named items (Docs/TODO.md). They are
# not checked. The list may only shrink: a listed module that no longer needs it (nothing above
# found in it) or no longer exists is a DIFF, so it is taken off the list when it is ported.
# HOST lists host-side modules that never touch the game (pixels, keys, meshes, no `bridge`): their
# hex numbers are colours (0xRRGGBB) and key codes ("+ 0x20"), so the address and offset rules
# skip them; every other rule applies. A listed module those rules no longer hit is a DIFF too.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
source Tools/Analysis/Scripts/Expect.sh

UNPORTED="amstream blood camera characters clock console continue_game cursor ddraw
depth_calibration dialog direct3d display effects empty_locks facing_arrows files fps_overlay
heap hud_restore item_list item_reuse item_tooltip kernel32 keys loader loading main miles ole32
panel_hero party popup_slide portrait quick_save registry save_repair screen_shake
selection_brackets shadow_map shadow_penumbra shadow_resolution smooth_models soundtrack
span_patch studies text_edges threads trap ui_mouse user32 video_skip virtual_memory weaken
wide_menu widescreen zoom"
HOST="arrow_texture input loop_subdivision"

# Every finding as "<rule> <module>:<line>", for every module (the unported ones too).
findings() {
    local f
    for f in Source/Runtime/src/*.rs; do
        awk -v module="$(basename "$f" .rs)" '
        function report(rule) { print rule, module ":" FNR }
        BEGIN { hooks = (module == "hooks") }
        {
            line = $0
            # Hex literals in the game image (underscores and leading zeros ignored).
            s = line
            while (match(s, /0[xX][0-9a-fA-F_]+/)) {
                h = tolower(substr(s, RSTART + 2, RLENGTH - 2)); s = substr(s, RSTART + RLENGTH)
                gsub(/_/, "", h); sub(/^0+/, "", h)
                if (length(h) == 6 && h ~ /^[4-9a-f]/) { report("address"); break }
            }
            # raw:: uses (hooks.rs: only replace, legacy and address).
            s = line; bad = 0
            while (match(s, /raw::[A-Za-z_]*/)) {
                name = substr(s, RSTART + 5, RLENGTH - 5); before = substr(s, 1, RSTART - 1); s = substr(s, RSTART + RLENGTH)
                # A path ending in raw:: other than bridge::raw:: is not ours (std::os::raw::c_int).
                if (before ~ /[A-Za-z0-9_]$/ || (before ~ /::$/ && before !~ /(^|[^A-Za-z0-9_])bridge::$/)) continue
                if (!hooks || !(name == "replace" || name == "legacy" || name == "address")) bad = 1
            }
            if (!hooks && (line ~ /bridge::raw([^:A-Za-z0-9_]|$)/ || line ~ /use bridge::[{][^}]*(^|[^A-Za-z0-9_])raw([^A-Za-z0-9_:]|$)/)) bad = 1
            if (bad) report("raw")
            if (line ~ /(^|[^A-Za-z0-9_])Cpu([^A-Za-z0-9_]|$)/) report("cpu")
            if (line ~ /(^|[^A-Za-z0-9_])(rd|wr)(8|16|32)([^A-Za-z0-9_]|$)/) report("memory")
            if (line ~ /(^|[^A-Za-z0-9_])call_guest([^A-Za-z0-9_]|$)/) report("call_guest")
            if (line ~ /(use|extern crate) +bridge +as / || line ~ /bridge::[{][^}]*self +as / || line ~ /(^|[^A-Za-z0-9_])raw +as /) report("alias")
            if (line ~ /[+] *0[xX]/) report("offset")
        }' "$f"
    done
}

listed() { case " $(echo $2) " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
unported() { listed "$1" "$UNPORTED"; }

all="$(findings)"
checked=""
for f in Source/Runtime/src/*.rs; do
    m=$(basename "$f" .rs)
    unported "$m" || checked="$checked $m"
done
# The findings in checked modules for one rule (HOST modules: not the address and offset rules).
of() {
    local rule="$1" r loc out=""
    while read -r r loc; do
        [ "$r" = "$rule" ] || continue
        unported "${loc%%:*}" && continue
        case $rule in address|offset) listed "${loc%%:*}" "$HOST" && continue ;; esac
        out="$out${out:+, }$loc"
    done <<< "$all"
    echo "$out"
}

echo "== The runtime names no machine-level detail (checked:$checked)"
expect "no game addresses (hex 0x00400000-0x00ffffff)" "$(of address)" ""
expect "no raw:: (hooks.rs: replace, legacy, address)" "$(of raw)" ""
expect "no Cpu"                                     "$(of cpu)" ""
expect "no rd8/16/32, wr8/16/32"                    "$(of memory)" ""
expect "no call_guest"                              "$(of call_guest)" ""
expect "no bridge or raw under another name"        "$(of alias)" ""
expect "no + 0x offsets"                            "$(of offset)" ""
expect "pilots and hooks.rs checked"                "$(for m in inventory_close enemy_turn chest_take aim hooks; do listed $m "$UNPORTED $HOST" && printf '%s ' $m; done)" ""

# The lists may only shrink: every listed module exists and still needs to be on its list.
stale=""
for m in $UNPORTED $HOST; do
    if [ ! -f "Source/Runtime/src/$m.rs" ]; then stale="$stale${stale:+, }$m (gone)"
    elif unported "$m" && ! grep -q " $m:" <<< "$all"; then stale="$stale${stale:+, }$m (ported)"
    elif ! unported "$m" && ! grep -qE "^(address|offset) $m:" <<< "$all"; then stale="$stale${stale:+, }$m (host rules not needed)"
    fi
done
expect "unported and host lists: all still needed" "$stale" ""
expect_summary "CheckBoundary"
