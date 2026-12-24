#!/bin/bash
set -euo pipefail
if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script must run on macOS." >&2
  exit 1
fi
command -v node >/dev/null || { echo "Install Node.js 22.12+ first." >&2; exit 1; }
BUILD_DIR="$(cd -- "$(dirname -- "$0")" && pwd)"
exec node "$BUILD_DIR/build.mjs" mac "$@"
