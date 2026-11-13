# Shared by RebuildAnalysis.sh and RunReports.sh (sourced, not run).
# expect <label> <actual> <expected>: prints "ok" or "DIFF" and counts differences.
# expect_summary <name>: prints the total and exits 1 if anything differed.
expect_fails=0
expect_count=0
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
    if [ $expect_fails = 0 ]; then
        echo "$1: all $expect_count checks ok."
    else
        echo "$1: $expect_fails of $expect_count checks DIFFER."
        exit 1
    fi
}
