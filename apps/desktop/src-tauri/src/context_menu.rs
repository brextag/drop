use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuStatus {
    pub supported: bool,
    pub installed: bool,
    pub os_label: String,
    pub menu_label: String,
    pub instructions: String,
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsRegEntry {
    pub key: String,
    pub label: String,
    pub command: String,
}

/// Builds Windows File Explorer HKCU registry entries (no admin required).
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub fn build_windows_registry_entries(exe_path: &str) -> Vec<WindowsRegEntry> {
    let quoted = format!("\"{exe_path}\"");
    vec![
        WindowsRegEntry {
            key: r"Software\Classes\*\shell\ShareWithDrop".into(),
            label: "Share with Drop".into(),
            command: format!(r#"{quoted} --share "%1""#),
        },
        WindowsRegEntry {
            key: r"Software\Classes\Directory\shell\ShareWithDrop".into(),
            label: "Share with Drop".into(),
            command: format!(r#"{quoted} --share "%1""#),
        },
        WindowsRegEntry {
            key: r"Software\Classes\Directory\Background\shell\ShareWithDrop".into(),
            label: "Share folder with Drop".into(),
            command: format!(r#"{quoted} --share "%V""#),
        },
    ]
}

/// Builds macOS Automator Quick Action Info.plist for Finder right-click menu.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub fn build_macos_workflow_info_plist() -> String {
    r#"<?xml version="1.0" encoding="UTF-8"?>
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
"#
    .to_string()
}

/// Builds the shell script embedded in the macOS Quick Action that forwards right-clicked
/// Finder paths directly to the running Drop local IPC endpoint (or launches Drop if closed).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub fn build_macos_quick_action_script() -> String {
    r#"#!/bin/bash
set -euo pipefail

if [ "$#" -eq 0 ]; then
  exit 0
fi

IPC_FILE="$HOME/Library/Application Support/drop/ipc.json"
[ -f "$IPC_FILE" ] || IPC_FILE="$HOME/.config/drop/ipc.json"

if [ -f "$IPC_FILE" ]; then
  PORT=$(/usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("port",""))' "$IPC_FILE" 2>/dev/null || true)
  TOKEN=$(/usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("token",""))' "$IPC_FILE" 2>/dev/null || true)
  if [ -n "$PORT" ] && [ -n "$TOKEN" ]; then
    JSON_BODY=$(/usr/bin/python3 -c 'import json,sys; print(json.dumps({"paths": sys.argv[1:]}))' "$@")
    if /usr/bin/curl -sf -X POST "http://127.0.0.1:${PORT}/api/v1/local/share" \
      -H "Content-Type: application/json" \
      -H "X-Drop-Local-Token: ${TOKEN}" \
      -d "$JSON_BODY" >/dev/null 2>&1; then
      /usr/bin/open -a "Drop" >/dev/null 2>&1 || true
      exit 0
    fi
  fi
fi

/usr/bin/open -a "Drop" --args --share "$@"
"#
    .to_string()
}

/// Builds macOS Automator Quick Action document.wflow XML invoking our shell script.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub fn build_macos_workflow_wflow(script: &str) -> String {
    let escaped_script = script
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>AMApplicationBuild</key>
  <string>523</string>
  <key>AMApplicationVersion</key>
  <string>2.10</string>
  <key>AMDocumentVersion</key>
  <string>2</string>
  <key>actions</key>
  <array>
    <dict>
      <key>action</key>
      <dict>
        <key>ActionBundlePath</key>
        <string>/System/Library/Automator/Run Shell Script.action</string>
        <key>ActionName</key>
        <string>Run Shell Script</string>
        <key>ActionParameters</key>
        <dict>
          <key>COMMAND_STRING</key>
          <string>{escaped_script}</string>
          <key>CheckedForUserDefaultShell</key>
          <true/>
          <key>inputMethod</key>
          <integer>1</integer>
          <key>shell</key>
          <string>/bin/bash</string>
          <key>source</key>
          <string></string>
        </dict>
        <key>AMAccepts</key>
        <dict>
          <key>Container</key>
          <string>List</string>
          <key>Optional</key>
          <true/>
          <key>Types</key>
          <array>
            <string>com.apple.cocoa.path</string>
          </array>
        </dict>
        <key>AMActionVersion</key>
        <string>2.0.3</string>
        <key>AMProvides</key>
        <dict>
          <key>Container</key>
          <string>List</string>
          <key>Types</key>
          <array>
            <string>com.apple.cocoa.path</string>
          </array>
        </dict>
        <key>BundleIdentifier</key>
        <string>com.apple.RunShellScript</string>
        <key>Class Name</key>
        <string>RunShellScriptAction</string>
      </dict>
    </dict>
  </array>
  <key>workflowMetaData</key>
  <dict>
    <key>applicationBundleID</key>
    <string>com.apple.finder</string>
    <key>applicationBundleIDsByPath</key>
    <dict>
      <key>/System/Library/CoreServices/Finder.app</key>
      <string>com.apple.finder</string>
    </dict>
    <key>inputTypeIdentifier</key>
    <string>com.apple.Automator.fileSystemObject</string>
    <key>outputTypeIdentifier</key>
    <string>com.apple.Automator.nothing</string>
    <key>presentationMode</key>
    <integer>15</integer>
    <key>processesInput</key>
    <false/>
    <key>serviceApplicationBundleID</key>
    <string>com.apple.finder</string>
    <key>serviceInputTypeIdentifier</key>
    <string>com.apple.Automator.fileSystemObject</string>
    <key>serviceOutputTypeIdentifier</key>
    <string>com.apple.Automator.nothing</string>
    <key>serviceProcessesInput</key>
    <false/>
    <key>systemImageName</key>
    <string>NSActionTemplate</string>
    <key>useAutomaticInputType</key>
    <false/>
    <key>workflowTypeIdentifier</key>
    <string>com.apple.Automator.servicesMenu</string>
  </dict>
</dict>
</plist>
"#
    )
}

/// Builds a Linux Nautilus right-click script forwarding selected files/folders to Drop.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub fn build_linux_nautilus_script(exe_path: &str) -> String {
    format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
PATHS=()
while IFS= read -r line; do
  [ -n "$line" ] && PATHS+=("$line")
done <<< "${{NAUTILUS_SCRIPT_SELECTED_FILE_PATHS:-}}"

if [ "${{#PATHS[@]}}" -eq 0 ] && [ "$#" -gt 0 ]; then
  PATHS=("$@")
fi

if [ "${{#PATHS[@]}}" -eq 0 ]; then
  exit 0
fi

exec "{exe_path}" --share "${{PATHS[@]}}"
"#
    )
}

pub fn get_context_menu_status() -> ContextMenuStatus {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let installed = hkcu
            .open_subkey(r"Software\Classes\*\shell\ShareWithDrop")
            .is_ok();
        ContextMenuStatus {
            supported: true,
            installed,
            os_label: "Windows File Explorer".into(),
            menu_label: "Share with Drop".into(),
            instructions: "Right-click any file or folder in File Explorer (on Windows 11 click \"Show more options\" or press Shift+F10, or use Send to -> Drop for multi-select).".into(),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let workflow = dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Services/Share with Drop.workflow");
        ContextMenuStatus {
            supported: true,
            installed: workflow.exists(),
            os_label: "macOS Finder".into(),
            menu_label: "Quick Actions -> Share with Drop".into(),
            instructions: "Right-click any file or folder in Finder -> Quick Actions -> Share with Drop (also works via Open With -> Drop).".into(),
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let script = dirs::home_dir()
            .unwrap_or_default()
            .join(".local/share/nautilus/scripts/Share with Drop");
        ContextMenuStatus {
            supported: true,
            installed: script.exists(),
            os_label: "Linux File Manager".into(),
            menu_label: "Scripts -> Share with Drop".into(),
            instructions: "Right-click files or folders in Nautilus -> Scripts -> Share with Drop.".into(),
        }
    }
}

pub fn install_context_menu() -> Result<ContextMenuStatus, String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve current executable path: {e}"))?
        .to_string_lossy()
        .to_string();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for entry in build_windows_registry_entries(&exe_path) {
            let (key, _) = hkcu.create_subkey(&entry.key).map_err(|e| e.to_string())?;
            key.set_value("", &entry.label).map_err(|e| e.to_string())?;
            key.set_value("Icon", &format!("{exe_path},0"))
                .map_err(|e| e.to_string())?;
            let (cmd_key, _) = key.create_subkey("command").map_err(|e| e.to_string())?;
            cmd_key
                .set_value("", &entry.command)
                .map_err(|e| e.to_string())?;
        }
        return Ok(get_context_menu_status());
    }

    #[cfg(target_os = "macos")]
    {
        let contents_dir = dirs::home_dir()
            .ok_or_else(|| "Cannot resolve home directory".to_string())?
            .join("Library/Services/Share with Drop.workflow/Contents");
        std::fs::create_dir_all(&contents_dir).map_err(|e| e.to_string())?;
        std::fs::write(
            contents_dir.join("Info.plist"),
            build_macos_workflow_info_plist(),
        )
        .map_err(|e| e.to_string())?;
        let script = build_macos_quick_action_script();
        std::fs::write(
            contents_dir.join("document.wflow"),
            build_macos_workflow_wflow(&script),
        )
        .map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
            .arg("-update")
            .status();
        return Ok(get_context_menu_status());
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let scripts_dir = dirs::home_dir()
            .ok_or_else(|| "Cannot resolve home directory".to_string())?
            .join(".local/share/nautilus/scripts");
        std::fs::create_dir_all(&scripts_dir).map_err(|e| e.to_string())?;
        let script_path = scripts_dir.join("Share with Drop");
        std::fs::write(&script_path, build_linux_nautilus_script(&exe_path))
            .map_err(|e| e.to_string())?;
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        Ok(get_context_menu_status())
    }
}

pub fn uninstall_context_menu() -> Result<ContextMenuStatus, String> {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for key in [
            r"Software\Classes\*\shell\ShareWithDrop",
            r"Software\Classes\Directory\shell\ShareWithDrop",
            r"Software\Classes\Directory\Background\shell\ShareWithDrop",
        ] {
            let _ = hkcu.delete_subkey_all(key);
        }
        return Ok(get_context_menu_status());
    }

    #[cfg(target_os = "macos")]
    {
        let workflow = dirs::home_dir()
            .ok_or_else(|| "Cannot resolve home directory".to_string())?
            .join("Library/Services/Share with Drop.workflow");
        if workflow.exists() {
            std::fs::remove_dir_all(&workflow).map_err(|e| e.to_string())?;
        }
        let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
            .arg("-update")
            .status();
        return Ok(get_context_menu_status());
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let script = dirs::home_dir()
            .ok_or_else(|| "Cannot resolve home directory".to_string())?
            .join(".local/share/nautilus/scripts/Share with Drop");
        if script.exists() {
            std::fs::remove_file(&script).map_err(|e| e.to_string())?;
        }
        Ok(get_context_menu_status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_registry_entries_cover_files_folders_and_background() {
        let entries = build_windows_registry_entries(r"C:\Users\Alex\AppData\Local\Drop\drop-desktop.exe");
        assert_eq!(entries.len(), 3);
        assert!(entries[0].key.contains(r"*\shell\ShareWithDrop"));
        assert!(entries[0].command.contains(r#"--share "%1""#));
        assert!(entries[1].key.contains(r"Directory\shell\ShareWithDrop"));
        assert!(entries[2].key.contains(r"Directory\Background\shell\ShareWithDrop"));
        assert!(entries[2].command.contains(r#"--share "%V""#));
    }

    #[test]
    fn macos_quick_action_plist_and_wflow_are_well_formed() {
        let plist = build_macos_workflow_info_plist();
        assert!(plist.contains("Share with Drop"));
        assert!(plist.contains("com.apple.finder"));
        assert!(plist.contains("public.folder"));

        let script = build_macos_quick_action_script();
        assert!(script.contains("/api/v1/local/share"));
        assert!(script.contains("X-Drop-Local-Token"));
        assert!(script.contains("open -a \"Drop\""));

        let wflow = build_macos_workflow_wflow(&script);
        assert!(wflow.contains("RunShellScriptAction"));
        assert!(wflow.contains("&amp;&amp;"));
        assert!(!wflow.contains(" && "));
    }

    #[test]
    fn linux_nautilus_script_passes_share_flag() {
        let script = build_linux_nautilus_script("/usr/bin/drop-desktop");
        assert!(script.contains("NAUTILUS_SCRIPT_SELECTED_FILE_PATHS"));
        assert!(script.contains(r#"exec "/usr/bin/drop-desktop" --share"#));
    }
}
