#!/usr/bin/env bash
# Fails when the Android and Windows apps declare different versions.
# The update check compares version strings, so a missed bump makes it report wrongly.
set -euo pipefail
cd "$(dirname "$0")/.."

android=$(sed -n 's/^[[:space:]]*versionName = "\([^"]*\)".*/\1/p' app/build.gradle.kts)
cargo=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' windows/Cargo.toml | head -n 1)
manifest=$(sed -n 's/.*assemblyIdentity version="\([0-9.]*\)\.0".*/\1/p' windows/app.manifest | head -n 1)

echo "android  (app/build.gradle.kts): ${android:-<missing>}"
echo "windows  (windows/Cargo.toml):   ${cargo:-<missing>}"
echo "manifest (windows/app.manifest): ${manifest:-<missing>}"

if [ -z "$android" ] || [ -z "$cargo" ] || [ -z "$manifest" ]; then
  echo "error: could not read one of the versions" >&2
  exit 1
fi
if [ "$android" != "$cargo" ] || [ "$cargo" != "$manifest" ]; then
  echo "error: versions differ" >&2
  exit 1
fi
echo "ok: all versions are $android"
