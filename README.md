<h1 align="center">
  <a href="docs/media/desk-story.mp4">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/desk-story-poster.png" />
      <img src="docs/media/desk-story-0c5ecdd6.webp" width="100%" alt="MineShare — type on Ubuntu, paste on Windows, and search a Galaxy phone with one mouse and keyboard." />
    </picture>
  </a>
</h1>

<div align="center">
  <p><strong>Use one mouse and keyboard across Windows, Linux, and Android.</strong><br />
  MineShare syncs your clipboard, transfers files, and routes audio over your encrypted local connection.</p>
  <p><a href="docs/media/desk-story.mp4">Watch the illustrated demo in 1080p</a> · <a href="docs/media/desk-story-poster.png">Still image</a></p>
  <a href="https://github.com/MCTEEKUNG/mineshare/releases/latest">
    <img alt="Latest Release" src="https://img.shields.io/github/v/release/MCTEEKUNG/mineshare?style=for-the-badge&color=4DA3FF&label=Latest%20Release" />
  </a>
  <a href="https://github.com/MCTEEKUNG/mineshare/releases">
    <img alt="Total Downloads" src="https://img.shields.io/github/downloads/MCTEEKUNG/mineshare/total?style=for-the-badge&color=2B2B2B&label=Downloads" />
  </a>
  <a href="LICENSE">
    <img alt="License" src="https://img.shields.io/badge/License-MIT-2B2B2B?style=for-the-badge" />
  </a>
  <img alt="Rust 1.94+" src="https://img.shields.io/badge/Rust-1.94%2B-43474B?style=for-the-badge&logo=rust&logoColor=white" />

  <br /><br />

  <a href="#-download">Download</a> ·
  <a href="#-features">Features</a> ·
  <a href="#-the-desk-workflow">Desk Workflow</a> ·
  <a href="#-android-companion">Android</a> ·
  <a href="#-ubuntu--linux">Linux Setup</a> ·
  <a href="#-build-from-source">Build from Source</a>
</div>

## ⬇️ Download

Click your operating system below to grab the newest installer from the **[latest release ›](https://github.com/MCTEEKUNG/mineshare/releases/latest)** (or browse **[all releases ›](https://github.com/MCTEEKUNG/mineshare/releases)** including Android preview builds):

<div align="center">

| Platform | Download | Package / Format | Quick Install |
| :---: | :---: | :--- | :--- |
| <a href="https://github.com/MCTEEKUNG/mineshare/releases/latest"><img src="docs/media/os/windows.svg" width="32" height="32" alt="Windows" /></a><br /><sub>**Windows**</sub> | **[Get Latest Windows ›](https://github.com/MCTEEKUNG/mineshare/releases/latest)** | `*-setup.exe` / `*.msi` | Double-click to install or update in place |
| <a href="https://github.com/MCTEEKUNG/mineshare/releases/latest"><img src="docs/media/os/ubuntu.svg" width="32" height="32" alt="Ubuntu / Debian" /></a><br /><sub>**Ubuntu / Debian**</sub> | **[Get Latest .deb ›](https://github.com/MCTEEKUNG/mineshare/releases/latest)** | `*_amd64.deb` | `sudo apt install ./MineShare_*_amd64.deb` |
| <a href="https://github.com/MCTEEKUNG/mineshare/releases/latest"><img src="docs/media/os/fedora.svg" width="32" height="32" alt="Fedora / RHEL" /></a><br /><sub>**Fedora / RHEL**</sub> | **[Get Latest .rpm ›](https://github.com/MCTEEKUNG/mineshare/releases/latest)** | `*.x86_64.rpm` | `sudo rpm -i MineShare-*.x86_64.rpm` |
| <a href="https://github.com/MCTEEKUNG/mineshare/releases/latest"><img src="docs/media/os/linux.svg" width="32" height="32" alt="Any Linux" /></a><br /><sub>**Any Linux**</sub> | **[Get Latest AppImage ›](https://github.com/MCTEEKUNG/mineshare/releases/latest)** | `*_amd64.AppImage` | `chmod +x MineShare_*.AppImage && ./MineShare_*.AppImage` |
| <a href="https://github.com/MCTEEKUNG/mineshare/releases"><img src="docs/media/os/android.svg" width="32" height="32" alt="Android" /></a><br /><sub>**Android**</sub> | **[Get Latest APK ›](https://github.com/MCTEEKUNG/mineshare/releases)** | `*android*.apk` (ARM64) | Install APK on Android 14+ (see [Android guide](android/README.md)) |

</div>

> **Unsigned binaries:** Release binaries are not code-signed yet. On Windows SmartScreen, click **More info → Run anyway**. On Android, allow installation from your browser/file manager if prompted.

---

## ✨ Features

| Feature | Description |
| --- | --- |
| **Cursor crossing** | Push your cursor across any configured screen edge to move seamlessly between paired computers and Android phones. Multi-monitor aware. |
| **Smart keyboard routing** | Keys automatically follow the active screen, or pin them anytime with **`Ctrl+Alt+K`**. |
| **Two-way system audio** | Stream system sound (WASAPI loopback on Windows, PipeWire on Linux, media audio on Android) using low-latency **Opus over UDP**. |
| **Microphone bridge** | Share your microphone to a paired computer (PipeWire null-sink on Linux, VB-CABLE on Windows). |
| **Clipboard sync** | Text syncs automatically across devices. Files transfer on demand when you press **`Ctrl+V`**. |
| **File transfer** | Drag and drop files onto the MineShare window to stream directly over the encrypted channel with SHA-256 verification. |
| **Encrypted by default** | **Noise XX** handshake + **ChaCha20-Poly1305** AEAD encryption on every packet. Explicit request + 6-digit PIN pairing. |
| **Zero-config discovery** | mDNS announces `_mineshare._tcp.local.` on your LAN — paired devices reconnect automatically. |
| **Multi-device mesh** | Connect multiple paired devices simultaneously (PC, laptop, phone) with independent per-device audio routes. |
| **Game-mode lock** | Lock input to the focused desktop with **`Ctrl+Shift+L`**. |
| **Latency telemetry** | Live RTT Ping/Pong metrics and per-stage input timing diagnostics in daemon logs. |

**Non-goals:** macOS, internet/NAT traversal, video mirroring.

---

## 🖥️ The Desk Workflow

1. **Install** compatible MineShare builds (`control-v5`) on each device and connect them to the same local network.
2. **Pair** from **Home → Add a device**. Choose a device and select **Send request**. Accept on the other device. For the first pairing, type the PIN shown there into the computer that sent the request.
3. **Arrange** the screens under **Home → Your workspace**. Drag each device to the edge it sits beside, or select it and use the arrow keys.
4. **Move** the pointer across that edge. Your keyboard follows. Pick audio routes separately in **Audio & Devices**.

To try the [illustrated workflow](docs/media/desk-story.mp4), place Ubuntu to the left of your Windows PC and a Galaxy phone to the right. Copy text on Ubuntu, move back to Windows and paste it. Cross the right edge and press `Ctrl+F` to search for apps on a Galaxy phone with Samsung Finder.

### Default Hotkeys

| Combo | Action |
| --- | --- |
| `Ctrl+Alt+R` | Toggle Remote (enter / exit / ask peer to release) |
| `Ctrl+Alt+K` | Cycle keyboard target (Smart → Pin-to-peer → Pin-to-local → Auto) |
| `Ctrl+Shift+L` | Toggle Game-mode lock on the focused desktop |

---

## 📱 Android Companion

The Android app (`Android 14+`) receives mouse & keyboard input, shares clipboard text, and streams supported media audio in both directions.

- **Adaptive OLED layout** uses bottom navigation on narrow screens and a sidebar with up to two columns on wider screens.
- **Shizuku input** uses Android’s native mouse pointer via UHID where supported, with input injection as a fallback. It works without enabling `AccessibilityService`.
- **One-Tap Banking Mode:** Shut down MineShare, hide overlays, and call `AccessibilityService.disableSelf()` in one tap from the app, notification shade, or **Quick Settings Tile**.
- **Fallback Accessibility Mode:** Works out of the box without Shizuku if preferred.

Full setup and build instructions: **[android/README.md](android/README.md)**.

---

## 🐧 Ubuntu / Linux

- See **[docs/ubuntu-readiness.md](docs/ubuntu-readiness.md)** for Wayland/X11 setup and acceptance notes.
- See **[docs/linux-touchpad.md](docs/linux-touchpad.md)** for touchpad gesture mappings.
- After installing the `.deb` package, **log out and back in** once so your user joins the `input` group for `/dev/uinput`.

For a portable `.AppImage`, add yourself to the `input` group manually:
```bash
sudo usermod -aG input "$USER"
```

---

## 🛠️ Build from Source

Prerequisites: **Rust 1.94+**, **Node.js 24+**, and platform deps below.

### Windows
```powershell
git clone https://github.com/MCTEEKUNG/mineshare.git
cd mineshare
.\scripts\build-installer.ps1
# Artifacts at ui\src-tauri\target\release\bundle\{msi,nsis}\
```

### Ubuntu / Debian
```bash
sudo apt install -y \
    libwebkit2gtk-4.1-dev libssl-dev libgtk-3-dev \
    libayatana-appindicator3-dev librsvg2-dev \
    libasound2-dev libpipewire-0.3-dev pulseaudio-utils \
    libopus-dev libudev-dev cmake libarchive-tools \
    pkg-config build-essential

git clone https://github.com/MCTEEKUNG/mineshare.git
cd mineshare
./scripts/build-installer.sh
# Artifacts at ui/src-tauri/target/release/bundle/{deb,appimage,rpm}/
```

### Android APK
```powershell
rustup target add aarch64-linux-android x86_64-linux-android
.\scripts\build-android.ps1
# APK at android\app\build\outputs\apk\debug\app-debug.apk
```

### Automated Releases (GitHub Actions)
Pushing a `v*` tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml) to build Windows (`.msi`, `.exe`), Linux (`.deb`, `.rpm`, `.AppImage`), and Android (`.apk`) artifacts automatically and stage a draft GitHub Release.

```bash
git tag vX.Y.Z
git push origin vX.Y.Z
```

---

## 🧱 Architecture

| Crate / Directory | Responsibility |
| --- | --- |
| `mineshare-core` | Layout config, `PeerSide`, and shared FSM helpers. |
| `mineshare-net` | mDNS discovery, Noise XX handshake, ChaCha20-Poly1305 AEAD framing. |
| `mineshare-input` | OS capture & injection (Win32 hooks / evdev / uinput) and smart keyboard routing. |
| `mineshare-audio` | WASAPI loopback, PipeWire monitor, cpal playback, Opus codec. |
| `mineshare-ipc` | Shared daemon ↔ GUI message types. |
| `mineshare-daemon` | Runtime orchestrating discovery, pairing, input/audio routing, and telemetry. |
| `ui/` & `ui/src-tauri/` | React + TypeScript + Tauri 2 desktop GUI with embedded daemon. |
| `android/` & `crates/mineshare-android` | Kotlin + Compose Android companion with Rust JNI bridge & Shizuku backend. |

Logs:
- **Windows:** `%APPDATA%\MineShare\logs\daemon.YYYY-MM-DD`
- **Linux:** `~/.config/MineShare/logs/daemon.YYYY-MM-DD`

---

## 📚 Documentation

- **[Connection Controls](docs/connection-controls.md)**
- **[Design Guideline](Design.md)**
- **[Ubuntu Readiness](docs/ubuntu-readiness.md)**
- **[Linux Realtime Input](docs/linux-realtime-input.md)**
- **[Performance Roadmap](docs/performance-roadmap-2026-10-27.md)**
- **[Round B Performance Report](docs/performance-round-b-2026-10-30.md)**

---

## License

MIT — see [LICENSE](LICENSE).
