# Drop

Fast, local-Wi-Fi file and folder transfer across **Windows**, **macOS**, **Linux**, **iOS**, and **Android** — with zero cloud uploads and native **File Explorer / Finder** right-click sharing.

- **Desktop (`apps/desktop`)**: Native **Tauri v2** app backed by a high-speed async Rust engine (`crates/drop-core`). Streams files directly to disk over LAN HTTP with parallel transfers, SHA-256 verification, full folder-tree preservation, system tray mode, and single-instance batching.
- **Mobile (`apps/mobile`)**: **Expo SDK 58** React Native app built exclusively with Expo Go–bundled SDK modules so it runs immediately in **Expo Go** on iOS and Android without custom native builds.

---

## How Discovery & Transfers Work Across All 4 Platforms

| Direction | Discovery | Transfer |
| --- | --- | --- |
| **Desktop ↔ Desktop** | Automatic UDP multicast (`224.0.0.167:53317`) + broadcast + mDNS (`_drop._tcp.local.`) | Direct parallel streaming HTTP (`POST /api/v1/prepare` → `POST /api/v1/upload`), folder structure preserved |
| **Mobile (Expo Go) ↔ Desktop** | Auto `/24` Wi-Fi subnet probe + saved hosts + QR code / manual IP + live WebSocket gossip | **Mobile → Desktop**: Direct streaming upload via `expo-file-system` `UploadTask`. **Desktop → Mobile**: Reverse-pull offer pushed over WebSocket with individual file or single folder `.zip` download |
| **Mobile (Expo Go) ↔ Mobile (Expo Go)** | Gossipped via any Drop desktop on the same Wi-Fi | Automatic zero-config desktop LAN streaming relay (`POST /api/v1/relay/*`), temp files deleted immediately after download |

All transfers stay strictly on your local Wi-Fi network and require per-session 256-bit random tokens plus recipient approval (unless auto-accept is enabled).

---

## Repository Layout

```text
drop/
├── crates/drop-core/           # High-speed Rust LAN engine (Axum, Tokio, UDP/mDNS, ZIP, SHA-256)
├── packages/protocol/          # Shared TypeScript protocol types, formatters & unit tests
├── apps/
│   ├── desktop/                # Tauri v2 + React/Vite/Tailwind desktop app (Windows/macOS/Linux)
│   │   ├── src/                # React UI (radar, staged right-click tray, QR modal, settings)
│   │   ├── src-tauri/          # Tauri v2 backend, tray icon, NSIS hooks, macOS Info.plist
│   │   └── scripts/            # Standalone Explorer/Finder right-click menu scripts
│   └── mobile/                 # Expo Go SDK 58 mobile app (iOS & Android)
└── Cargo.toml                  # Root Rust workspace
```

---

## Running the Desktop App

### Prerequisites
- Rust (stable) + Cargo
- Node.js 20+ and npm
- **Linux** (only if building on Linux):
  `sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf`
- **Windows**: WebView2 runtime + MSVC C++ build tools + Rust MSVC toolchain (`rustup default stable-x86_64-pc-windows-msvc`)
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)

### Develop & Build
```bash
npm --prefix packages/protocol install
npm --prefix packages/protocol run build
npm --prefix apps/desktop install
npm --prefix apps/desktop run tauri dev
```

To build native installers (`.exe`/`.msi` on Windows, `.dmg`/`.app` on macOS):
```bash
npm --prefix apps/desktop run tauri build
```

---

## Right-Click "Share with Drop" (File Explorer & Finder)

You can enable or remove the right-click menu anytime with one click inside **Drop → Settings**.

### Windows File Explorer
- Automatically registered for the current user (`HKCU`, no admin required) by the Windows NSIS installer (`apps/desktop/src-tauri/nsis/hooks.nsh`).
- Adds **"Share with Drop"** for files, folders, and folder backgrounds, plus **Send to → Drop** for multi-select.
- Standalone script:
  ```powershell
  powershell -ExecutionPolicy Bypass -File apps/desktop/scripts/install-windows-context-menu.ps1
  ```
  *(On Windows 11, click **Show more options** or press `Shift+F10` when right-clicking.)*

### macOS Finder
- Ships `CFBundleDocumentTypes` and `NSServices` in `apps/desktop/src-tauri/Info.plist` for **Open With → Drop** and Finder Services.
- Installing from Settings creates `~/Library/Services/Share with Drop.workflow` (**Quick Actions → Share with Drop**), which forwards selected paths directly to the running Drop instance via loopback IPC (`127.0.0.1` + token from `ipc.json`).
- Standalone script:
  ```bash
  ./apps/desktop/scripts/install-macos-quick-action.sh
  ```

### Linux (Nautilus)
- Installing from Settings writes `~/.local/share/nautilus/scripts/Share with Drop`.

---

## Running the Mobile App in Expo Go (iOS & Android)

1. Install **Expo Go** from the Apple App Store or Google Play Store.
2. Ensure your phone and computer are connected to the **same Wi-Fi network**.
3. Start the mobile dev server:
   ```bash
   cd apps/mobile
   npm install
   npx expo start
   ```
4. Scan the terminal QR code with your iPhone Camera or Expo Go (Android).
5. In Drop Mobile, pull down to scan your Wi-Fi — or tap **Pair** and scan the QR code shown inside **Drop Desktop → Pair Phone**.

> **Note:** On iOS, allow **Local Network** permission when prompted by Expo Go so Drop can discover and connect to devices on your Wi-Fi.

---

## Verification Commands

```bash
npm run test:protocol       # TypeScript compile + @drop/protocol unit tests
npm run test:core           # drop-core unit + end-to-end LAN transfer/relay/ZIP/IPC tests
cargo test --workspace      # All Rust tests including Tauri CLI parser & context menu builders
npm run build:desktop       # TypeScript check + Vite production bundle
npm run export:mobile       # Expo Go iOS & Android bundle export check
```
