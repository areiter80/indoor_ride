#!/bin/bash
# Update Indoor Ride on the Mac in one step: pull the latest code, then rebuild the app and
# copy it to /Applications (tools/package-mac.sh --install).
#
#   tools/update-mac.sh          updates if there's anything new
#   tools/update-mac.sh --force  rebuilds and reinstalls even when nothing is new
#
# It stops, changing nothing, while Indoor Ride is running (quit it first, never update
# mid-ride) or when files in this folder have changes git would overwrite. Your settings,
# workouts and rides live in the data folder, not here, so an update never touches them.
set -euo pipefail

# Braces: bash reads the whole block before running it, so a pull that changes this script
# can't change the rest of this run.
{
force=false
case "${1:-}" in
    "") ;;
    --force) force=true ;;
    *)
        echo "Usage: $0 [--force]" >&2
        exit 2
        ;;
esac

cd "$(dirname "$0")/.."

if pgrep -x rustride >/dev/null; then
    echo "Indoor Ride is running. Quit it (Cmd+Q) and run this again." >&2
    exit 1
fi

if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "This folder has changes that aren't committed, so nothing was updated:" >&2
    git status --short --untracked-files=no >&2
    exit 1
fi

branch=$(git rev-parse --abbrev-ref HEAD)
if ! upstream=$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}' 2>/dev/null); then
    echo "Branch $branch doesn't follow a GitHub branch. Run: git checkout main" >&2
    exit 1
fi
if [ "$branch" != main ]; then
    echo "Note: you're on $branch, not main. To follow main: git checkout main"
fi

before=$(git rev-parse HEAD)
echo "Pulling ${upstream}..."
if ! git pull --ff-only --quiet; then
    echo "git couldn't fast-forward $branch to $upstream, so nothing was updated." >&2
    exit 1
fi
after=$(git rev-parse HEAD)

if [ "$before" = "$after" ]; then
    if ! $force && [ -d "/Applications/Indoor Ride.app" ]; then
        echo "Already up to date. (tools/update-mac.sh --force rebuilds anyway.)"
        exit 0
    fi
else
    echo "New since your last update:"
    git log --oneline --no-merges "$before..$after"
fi

tools/package-mac.sh --install
exit
}
