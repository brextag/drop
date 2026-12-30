#!/usr/bin/env bash
set -euo pipefail

WORKFLOW_DIR="$HOME/Library/Services/Share with Drop.workflow/Contents"
mkdir -p "$WORKFLOW_DIR"

cat > "$WORKFLOW_DIR/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>NSServices</key>
  <array>
    <dict>
      <key>NSBackgroundColorName</key>
      <string>background</string>
      <key>NSIconName</key>
      <string>NSActionTemplate</string>
      <key>NSMenuItem</key>
      <dict>
        <key>default</key>
        <string>Share with Drop</string>
      </dict>
      <key>NSMessage</key>
      <string>runWorkflowAsService</string>
      <key>NSRequiredContext</key>
      <dict>
        <key>NSApplicationIdentifier</key>
        <string>com.apple.finder</string>
      </dict>
      <key>NSSendFileTypes</key>
      <array>
        <string>public.item</string>
        <string>public.folder</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

cat > "$WORKFLOW_DIR/document.wflow" <<'WFLOW'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>AMApplicationBuild</key><string>523</string>
  <key>AMApplicationVersion</key><string>2.10</string>
  <key>AMDocumentVersion</key><string>2</string>
  <key>actions</key>
  <array>
    <dict>
      <key>action</key>
      <dict>
        <key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string>
        <key>ActionName</key><string>Run Shell Script</string>
        <key>ActionParameters</key>
        <dict>
          <key>COMMAND_STRING</key>
          <string>#!/bin/bash
set -euo pipefail
[ "$#" -eq 0 ] &amp;&amp; exit 0
IPC_FILE="$HOME/Library/Application Support/drop/ipc.json"
[ -f "$IPC_FILE" ] || IPC_FILE="$HOME/.config/drop/ipc.json"
if [ -f "$IPC_FILE" ]; then
  PORT=$(/usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("port",""))' "$IPC_FILE" 2&gt;/dev/null || true)
  TOKEN=$(/usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("token",""))' "$IPC_FILE" 2&gt;/dev/null || true)
  if [ -n "$PORT" ] &amp;&amp; [ -n "$TOKEN" ]; then
    BODY=$(/usr/bin/python3 -c 'import json,sys; print(json.dumps({"paths": sys.argv[1:]}))' "$@")
    if /usr/bin/curl -sf -X POST "http://127.0.0.1:${PORT}/api/v1/local/share" -H "Content-Type: application/json" -H "X-Drop-Local-Token: ${TOKEN}" -d "$BODY" &gt;/dev/null 2&gt;&amp;1; then
      /usr/bin/open -a "Drop" &gt;/dev/null 2&gt;&amp;1 || true
      exit 0
    fi
  fi
fi
/usr/bin/open -a "Drop" --args --share "$@"</string>
          <key>CheckedForUserDefaultShell</key><true/>
          <key>inputMethod</key><integer>1</integer>
          <key>shell</key><string>/bin/bash</string>
          <key>source</key><string></string>
        </dict>
        <key>AMAccepts</key><dict><key>Container</key><string>List</string><key>Optional</key><true/><key>Types</key><array><string>com.apple.cocoa.path</string></array></dict>
        <key>AMActionVersion</key><string>2.0.3</string>
        <key>AMProvides</key><dict><key>Container</key><string>List</string><key>Types</key><array><string>com.apple.cocoa.path</string></array></dict>
        <key>BundleIdentifier</key><string>com.apple.RunShellScript</string>
        <key>Class Name</key><string>RunShellScriptAction</string>
      </dict>
    </dict>
  </array>
  <key>workflowMetaData</key>
  <dict>
    <key>applicationBundleID</key><string>com.apple.finder</string>
    <key>inputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject</string>
    <key>outputTypeIdentifier</key><string>com.apple.Automator.nothing</string>
    <key>presentationMode</key><integer>15</integer>
    <key>processesInput</key><false/>
    <key>serviceApplicationBundleID</key><string>com.apple.finder</string>
    <key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject</string>
    <key>serviceOutputTypeIdentifier</key><string>com.apple.Automator.nothing</string>
    <key>serviceProcessesInput</key><false/>
    <key>systemImageName</key><string>NSActionTemplate</string>
    <key>useAutomaticInputType</key><false/>
    <key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string>
  </dict>
</dict>
</plist>
WFLOW

/System/Library/CoreServices/pbs -update || true
echo "Installed 'Share with Drop' macOS Finder Quick Action at $WORKFLOW_DIR"
