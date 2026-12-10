#!/usr/bin/env bash
# The clean architecture's dependency rule, checked from cargo metadata: each
# layer may only depend on the crates listed for it (normal dependencies;
# dev-dependencies such as rstest are free).
#
#   domain          -> thiserror
#   application     -> domain, crossbeam-channel, thiserror
#   infrastructure  -> application, domain + any external crate
#   presentation    -> application, domain + egui, egui-phosphor, unicorns-ui
#   app             -> anything (composition root)
#
# Usage: bash scripts/check-architecture.sh
set -euo pipefail

cd "$(dirname "$0")/.."

metadata=$(cargo metadata --format-version 1 --no-deps)

PYTHON=$(command -v python3 || command -v python) || {
  echo "::error::python est requis pour lire cargo metadata"; exit 1; }

# Normal dependencies of a workspace package, one per line. Fails when the
# package is missing, so a typo cannot make the check pass silently.
deps_of() {
  "$PYTHON" -c '
import json, sys
name = sys.argv[1]
meta = json.load(sys.stdin)
pkgs = [p for p in meta["packages"] if p["name"] == name]
if not pkgs:
    sys.exit("crate introuvable : " + name)
for d in pkgs[0]["dependencies"]:
    if d.get("kind") is None:
        print(d["name"])
' "$1" <<<"$metadata"
}

status=0

# check <crate> <allowed...>: fails when the crate depends on anything else.
check() {
  local crate=$1; shift
  local deps dep
  deps=$(deps_of "$crate" | tr -d '\r')
  while read -r dep; do
    [[ -z "$dep" ]] && continue
    local ok=0 allowed
    for allowed in "$@"; do
      [[ "$dep" == "$allowed" ]] && ok=1
    done
    if [[ $ok -eq 0 ]]; then
      echo "::error::$crate ne doit pas dépendre de $dep (autorisé : $*)"
      status=1
    fi
  done <<<"$deps"
}

# deny <crate> <forbidden...>: fails when the crate depends on one of them.
deny() {
  local crate=$1; shift
  local deps dep forbidden
  deps=$(deps_of "$crate" | tr -d '\r')
  while read -r dep; do
    for forbidden in "$@"; do
      if [[ "$dep" == "$forbidden" ]]; then
        echo "::error::$crate ne doit pas dépendre de $dep"
        status=1
      fi
    done
  done <<<"$deps"
}

check domain thiserror
check application domain crossbeam-channel thiserror
check presentation application domain egui egui-phosphor unicorns-ui
deny infrastructure presentation app

if [[ $status -eq 0 ]]; then
  echo "Architecture OK : les dépendances pointent vers le domaine."
fi
exit $status
