#!/usr/bin/env bash
# Reads changed paths, one per line, and prints `true` when any of them can change what the
# Rust jobs in rust.yml check, `false` otherwise. Used by that workflow's `changes` job.
#
# Ignored: the .NET resolver (built by resolver.yml), docs/, and resolver.yml itself. Everything
# else counts, design/ and Markdown included: gui_app tests read design/system/tokens.json and
# icons.md.
set -euo pipefail

while IFS= read -r path; do
    case "$path" in
        "" | resolver/* | docs/* | .github/workflows/resolver.yml) ;;
        *)
            echo true
            exit 0
            ;;
    esac
done
echo false
