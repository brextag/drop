#!/usr/bin/env bash
set -euo pipefail

rm -rf "$HOME/Library/Services/Share with Drop.workflow"
/System/Library/CoreServices/pbs -update || true
echo "Removed 'Share with Drop' macOS Finder Quick Action."
