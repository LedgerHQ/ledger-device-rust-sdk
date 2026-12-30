#!/usr/bin/env bash
# Fail if the ledger_secure_sdk_sys package lacks link_wrap.sh: `cargo ledger
# setup` installs it from the published crate.
# Run from the repository root.
set -euo pipefail

cd "$(dirname "$0")/../../ledger_secure_sdk_sys"

# --allow-dirty: listing only, nothing is packaged or published.
files=$(cargo package --list --allow-dirty)
missing=0
for f in link_wrap.sh; do
  if ! grep -qxF "$f" <<< "$files"; then
    echo "[ERROR] $f is missing from the ledger_secure_sdk_sys package."
    missing=1
  fi
done
if [ "$missing" -ne 0 ]; then
  echo "[ERROR] Check include/exclude in ledger_secure_sdk_sys/Cargo.toml. Aborting."
  exit 1
fi
echo "[INFO] link_wrap.sh is packaged."
