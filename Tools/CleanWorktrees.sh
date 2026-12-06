#!/bin/bash
# Removes finished worktrees and branches: those whose work is all on main already. It lists what it
# would remove and what it keeps (with the reason), asks y/n, then runs `git worktree remove`,
# `git worktree prune` and `git branch -d` (never a forced removal or -D, so git refuses anything
# that is not merged or not clean).
#
# Removed, when their tip is on main (`git merge-base --is-ancestor`):
#   worktrees under .claude/worktrees with no uncommitted or untracked changes, with their branch
#   (also a worktree with a detached HEAD, such as one the Claude app made and left at main)
#   claude/* branches without a worktree
# Always kept: the main checkout, main, the site branch (the project page, never merged into main)
# and its worktree, a worktree with changes, a branch with commits not on main, a branch that is
# not claude/* (its worktree may still go), and the worktree this script is run from.
#
# Usage (from anywhere): Tools/CleanWorktrees.sh [--dry-run]
#   --dry-run  only list, ask nothing, remove nothing
set -euo pipefail

dry_run=false
case "${1:-}" in
    "") ;;
    --dry-run|-n) dry_run=true ;;
    *) echo "Usage: $0 [--dry-run]" >&2; exit 2 ;;
esac

here="$(cd "$(dirname "$0")" && pwd)"
common="$(git -C "$here" rev-parse --path-format=absolute --git-common-dir)"
main_checkout="$(dirname "$common")"
worktrees_dir="$main_checkout/.claude/worktrees"
current="$(git -C "$PWD" rev-parse --show-toplevel 2>/dev/null || true)"
protected_branches=(main site)

git() { command git -C "$main_checkout" "$@"; }

is_protected() {
    local branch=$1 name
    for name in "${protected_branches[@]}"; do [[ $branch == "$name" ]] && return 0; done
    return 1
}

on_main() { git merge-base --is-ancestor "$1" main; }

remove_worktrees=()   # paths
remove_branches=()    # branch names
keep=()               # "what: why"

# Worktrees, from git's own list: path, then HEAD, then "branch refs/heads/x" or "detached".
seen_branches=" "
path="" head="" branch=""
flush() {
    [[ -z $path ]] && return
    local label="${path#"$main_checkout"/}${branch:+ ($branch)}"
    [[ -n $branch ]] && seen_branches+="$branch "
    if [[ $path == "$main_checkout" ]]; then
        :
    elif [[ $path != "$worktrees_dir"/* ]]; then
        keep+=("$label: not under .claude/worktrees")
    elif [[ -n $branch ]] && is_protected "$branch"; then
        keep+=("$label: protected branch")
    elif [[ $path == "$current" ]]; then
        keep+=("$label: this script runs from it")
    elif [[ ! -d $path ]]; then
        keep+=("$label: folder missing (git worktree prune clears it)")
    elif [[ -n "$(command git -C "$path" status --porcelain)" ]]; then
        keep+=("$label: uncommitted or untracked changes")
    elif ! on_main "$head"; then
        keep+=("$label: commits not on main")
    else
        remove_worktrees+=("$path")
        if [[ -z $branch ]]; then
            :
        elif [[ $branch == claude/* ]]; then
            remove_branches+=("$branch")
        else
            keep+=("branch $branch: not a claude/* branch (its worktree is removed)")
        fi
    fi
    path="" head="" branch=""
}
while IFS= read -r line; do
    case "$line" in
        "worktree "*) flush; path="${line#worktree }" ;;
        "HEAD "*) head="${line#HEAD }" ;;
        "branch refs/heads/"*) branch="${line#branch refs/heads/}" ;;
    esac
done < <(git worktree list --porcelain)
flush

# claude/* branches that no worktree has.
while IFS= read -r branch; do
    [[ $seen_branches == *" $branch "* ]] && continue
    if on_main "$branch"; then
        remove_branches+=("$branch")
    else
        keep+=("branch $branch: commits not on main")
    fi
done < <(git for-each-ref --format='%(refname:short)' 'refs/heads/claude/*')

if ((${#keep[@]})); then
    echo "Kept:"
    printf '  %s\n' "${keep[@]}"
fi
if ((${#remove_worktrees[@]} + ${#remove_branches[@]} == 0)); then
    echo "Nothing to remove."
    exit 0
fi
echo "To remove (all of it is on main):"
for p in ${remove_worktrees[@]+"${remove_worktrees[@]}"}; do echo "  worktree ${p#"$main_checkout"/}"; done
for b in ${remove_branches[@]+"${remove_branches[@]}"}; do echo "  branch   $b"; done
if $dry_run; then
    echo "Dry run: nothing removed."
    exit 0
fi

read -r -p "Remove these? [y/N] " answer
if [[ $answer != [yY] ]]; then
    echo "Nothing removed."
    exit 0
fi
for p in ${remove_worktrees[@]+"${remove_worktrees[@]}"}; do git worktree remove "$p" && echo "removed worktree ${p#"$main_checkout"/}"; done
git worktree prune
for b in ${remove_branches[@]+"${remove_branches[@]}"}; do git branch -d "$b"; done
