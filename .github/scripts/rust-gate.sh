#!/usr/bin/env bash
# The `gate` job of rust.yml: the one check to require. Passes only when the Rust jobs ran and
# passed, or were skipped because the `changes` job found nothing they read had changed. Any
# other combination fails, so a skip for any other reason never counts as a pass.
#
# Reads CHANGES (the changes job's result), RUST (its `rust` output), TEST and LINT (results).
set -euo pipefail

case "${CHANGES:-}/${RUST:-}" in
    success/true) expected=success ;;
    success/false) expected=skipped ;;
    *)
        echo "The changes job ended '${CHANGES:-}' with rust='${RUST:-}'."
        exit 1
        ;;
esac

for job in "test=${TEST:-}" "lint=${LINT:-}"; do
    if [ "${job#*=}" != "$expected" ]; then
        echo "${job%%=*} ended '${job#*=}'; with rust=$RUST it should be $expected."
        exit 1
    fi
done
echo "rust=$RUST: test and lint $expected."
