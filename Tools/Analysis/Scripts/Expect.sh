# Shared by the test and report scripts (sourced, not run).
# expect <label> <actual> <expected>: prints "ok" or "DIFF" and counts differences.
# skip <label> <count> <reason>: checks that can't run here (e.g. a missing tool); counted apart.
# expect_summary <name>: prints the total and exits 1 if anything differed.
# output_dir <dir>: sets $out to the existing <dir> as an absolute path the report scripts can give
#   Ghidra and use unquoted. Ghidra's headless analyzer refuses a project path with an element
#   starting with "." (as in .claude/worktrees/), and a space splits an unquoted path: if the path has
#   either, $out is a link to <dir> in a new temporary folder (both removed on exit).
output_dir() {
    out="$(cd "$1" && pwd)"
    case "$out" in
        */.*|*[[:space:]]*)
            local tmp
            tmp="$(mktemp -d)"
            ln -s "$out" "$tmp/out"
            out="$tmp/out"
            trap "rm -f '$tmp/out'; rmdir '$tmp'" EXIT ;;
    esac
}
expect_fails=0
expect_count=0
expect_skipped=0
skip() {
    expect_skipped=$((expect_skipped + $2))
    printf '  skip  %-45s %s checks: %s\n' "$1" "$2" "$3"
}
expect() {
    expect_count=$((expect_count + 1))
    if [ "$2" = "$3" ]; then
        printf '  ok    %-45s %s\n' "$1" "$2"
    else
        printf '  DIFF  %-45s got "%s", expected "%s"\n' "$1" "$2" "$3"
        expect_fails=$((expect_fails + 1))
    fi
}
expect_summary() {
    local skipped=""
    if [ $expect_skipped != 0 ]; then skipped=" ($expect_skipped skipped)"; fi
    if [ $expect_fails = 0 ]; then
        echo "$1: all $expect_count checks ok$skipped."
    else
        echo "$1: $expect_fails of $expect_count checks DIFFER$skipped."
        exit 1
    fi
}
