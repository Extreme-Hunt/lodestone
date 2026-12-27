#!/usr/bin/env bash
# Prints what CHANGELOG.md says about a version, for its release:
#
#   packaging/signing/notes.sh 1.2.3
set -euo pipefail
awk -v version="${1:?usage: packaging/signing/notes.sh <version>}" '
    /^## / { inside = $2 == version; next }
    inside && (NF || text) { text = text $0 "\n" }
    END { sub(/\n+$/, "", text); print text }
' "$(dirname "$0")/../../CHANGELOG.md"
