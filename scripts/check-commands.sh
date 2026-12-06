#!/bin/sh
# Fail when the README "Commands" table and `make help` list different targets.
set -eu
cd "$(dirname "$0")/.."
listed=$(make -s help | sed -n 's/^  \([a-z][a-z0-9<>-]*\) .*/\1/p' | sort -u)
documented=$(awk '/^## Commands/{f=1;next} /^## /{f=0} f' README.md | sed -n 's/^| `make \([a-z][a-z0-9<>-]*\).*/\1/p' | sort -u)
if [ "$listed" != "$documented" ]; then
	echo "check-commands: README.md Commands and make help differ (< help, > README):" >&2
	tmp=$(mktemp)
	printf '%s\n' "$documented" >"$tmp"
	printf '%s\n' "$listed" | diff - "$tmp" >&2 || true
	rm -f "$tmp"
	exit 1
fi
