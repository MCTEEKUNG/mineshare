# MineShare Android — UX/UI Redesign for Galaxy Z Fold 8

**Date:** 2026-12-22
**Target Device:** Samsung Galaxy Z Fold 8 (primary: unfolded large screen; secondary: folded cover screen)
**Scope:** UX/UI redesign only (theme, surfaces, adaptive foldable layout, overlay glass cleanup). No protocol, Rust JNI, audio, or new backend features in this phase.

---

## 1. Intent & Why

The user runs a three-device desk workflow: Desktop PC on the right, Laptop in the center, and **Galaxy Z Fold 8 unfolded directly in front of the Laptop** (cursor crosses down from the Laptop into the phone), with occasional folded cover-screen use.

The current Android UI ([MineShareTheme.kt](../../../android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt), [PhoneDashboard.kt](../../../android/app/src/main/java/com/mineshare/mobile/PhoneDashboard.kt), [SearchGlass.kt](../../../android/app/src/main/java/com/mineshare/mobile/SearchGlass.kt)) has two core problems:
1. **Visual mismatch & "AI slop" aesthetic:** It still uses an outdated frosted-glass theme (`GlassBackground`) that blends blue/violet/cyan radial glow blobs into a dark background, plus colored light-leak glows in `SearchGlass.kt`. Meanwhile, the current Desktop app ([ui/src/index.css](../../../ui/src/index.css)) already moved to a clean, zero-glow **Solid OLED Black (`#000000`)** design system with crisp neutral matte surfaces.
2. **Poor Z Fold 8 ergonomics:** `PhoneDashboard.kt` renders a single-column `LazyColumn` with a full-width bottom navigation bar even when unfolded on a large Z Fold screen, wasting horizontal space and feeling like a stretched phone app rather than a desk companion.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Match the current Desktop design language ([ui/src/index.css](../../../ui/src/index.css)) so the Z Fold 8 sitting in front of the Laptop feels like one cohesive product.
- Use **Solid Black (`#000000`)** canvas with crisp matte neutral surfaces (`#1B1B1B`, `#2B2B2B`, `#383838`), subtle white hairline highlights/borders, and restrained accent usage (`#4DA3FF` / `#F5F5F5` pills).
- Deliver a true **Adaptive Layout for Z Fold 8**:
  - **Unfolded (`width >= 600dp`):** Desktop-twin left Sidebar (`#1B1B1B`, `28dp` rounded) + 2-column content grid on `#000000` canvas.
  - **Folded Cover Screen (`width < 600dp`):** Clean bottom navigation bar on `#1B1B1B` + single-column one-handed layout.
- Remove colored glow / light-leak gradients everywhere, including the App Search overlay ([SearchGlass.kt](../../../android/app/src/main/java/com/mineshare/mobile/SearchGlass.kt)) and pointer preview ([PointerSettingsPanel.kt](../../../android/app/src/main/java/com/mineshare/mobile/PointerSettingsPanel.kt)).
- Preserve all existing accessibility semantics, Thai copy, and Compose UI test contracts while adding adaptive layout verification on the connected Z Fold 8 via ADB.

### Non-Goals (Deferred to Later Phases)
- New functional features (new protocol messages, desktop-like layout editor on phone, volume sliders, Light theme toggle, etc.).
- Rust JNI (`crates/mineshare-android`) or `MineShareAccessibility` gesture/input engine changes.
- Foldable hinge-angle / Flex Mode split-screen physics (handled in a later Z Fold behavior pass if needed).

### Anti-Goals (Hard Rejections)
- **Zero colored background glows:** No radial gradients or ambient color bleeding (`#4da3ff`, `#5b6cff`, `#7fd3e0`, `#7b6cff`) onto dark canvases or overlay panes.
- **No stretched single-column phone UI on unfolded Z Fold 8:** Unfolded mode must never show a full-width bottom nav bar or ultra-wide single-column cards.
- **No regression in pairing, audio toggles, accessibility prompts, or status-bar/cutout insets.**

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| --- | --- | --- | --- |
| **A. Desktop-Twin Adaptive Sidebar** | Unfolded (`>= 600dp`): rounded `#1B1B1B` left sidebar + `#000000` canvas with 2-column `#2B2B2B` cards. Folded (`< 600dp`): clean `#1B1B1B` bottom bar + 1-column stack. Full token alignment with `ui/src/index.css` + `SearchGlass.kt` cleanup. | Slightly more layout branching between expanded/compact widths, cleanly isolated in Compose. Best visual continuity with Desktop and best use of Z Fold 8 screen. | **Selected** |
| **B. Monochrome Desk Cockpit** | Single-screen 2-column cockpit without tabs/sidebar, pure black/white pills only. | Faster glance at all controls, but diverges from Desktop IA and becomes long/cramped when folded on the cover screen. | Rejected |
| **C. Clean Surface Upgrade** | Keep bottom bar and 3-tab structure, only replace theme colors and make cards 2-column when wide. | Lowest diff, but leaves a wide bottom bar on unfolded Z Fold 8 that still feels like a stretched phone app. | Rejected |

---

## 4. Design Specification (Approach A)

### 4.1 Color & Surface System (`MineShareTheme.kt`)
Aligned 1:1 with [ui/src/index.css](../../../ui/src/index.css) dark tokens:

| Token Role | Hex / Alpha | Usage |
| --- | --- | --- |
| Canvas / Background | `#000000` | True OLED solid black root canvas (`AppCanvas`), optional subtle white dot grid (`#FFFFFF` @ 12–16% alpha, 16dp pitch) on expanded workspace only — **zero colored glow**. |
| Sidebar / Nav Surface | `#1B1B1B` | Left sidebar container (unfolded, `28dp` radius) and bottom bar surface (folded). |
| Panel / Card | `#2B2B2B` | Primary cards (`DashboardPanel`, `DevicePanel`, dialogs, pointer preview box), `28dp` radius (or `20dp` for nested/compact). |
| Elevated Surface | `#383838` | Hover/pressed states, secondary chips, active nav item pill, keycap badges (`kbd`). |
| Hairline / Border | `#262626` / `#FFFFFF` @ 8% | Crisp subtle white/neutral border separating cards on `#000000` without glow. |
| Control Border | `#6B6B6B` | Outlined buttons, switches, text field outlines. |
| Primary Accent | `#4DA3FF` (on-accent `#05111F`) | Primary CTA buttons, active input badge, selected nav indicator, focus ring. |
| Crisp White Pill | `#F5F5F5` (on-pill `#0A0A0A`) | High-contrast neutral pills / secondary emphasis actions. |
| Primary / Muted Text | `#F5F5F5` / `#B3B3B3` | High-contrast body and secondary copy (>= 4.5:1 WCAG AA). |
| Semantic Status | Success `#8FE0B0`, Warning `#F2C879`, Error `#FF9C97` | Status dots, warnings, and error panels (never glowing backgrounds). |

- Replace `GlassBackground` with `SolidCanvas` (solid `#000000` background + subtle optional dot grid on wide screens; remove all `glow(...)` radial gradients).
- Replace `Modifier.glass(...)` with `Modifier.surfacePanel(...)` using solid `#2B2B2B` fill + crisp `1.dp` neutral/white-hairline border (`Color.White.copy(alpha = 0.08f)`).
- Update `MainActivity` edge-to-edge system bars (`statusBarColor`/`navigationBarColor` transparent with light icons on `#000000`) so there are no gray/colored system bar bands on Z Fold 8.

### 4.2 Adaptive Layout for Z Fold 8 (`PhoneDashboard.kt`)
Breakpoint driven by `BoxWithConstraints` (matching Material 3 window size classes):
- **Expanded / Unfolded (`maxWidth >= 600.dp`):**
  - Outer shell: `Row(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp))`
  - **Left Sidebar (`width = 220.dp`, `#1B1B1B`, `RoundedCornerShape(28.dp)`):**
    - Top: `MineShare` title + `Build.MODEL` subtitle + crisp status pill (`● เชื่อมต่อ N เครื่อง` / `พร้อมจับคู่` / `หยุดชั่วคราว`).
    - Middle: Vertical navigation items (`อุปกรณ์`, `ปรับแต่ง`, `วิธีใช้`) with pill-shaped active highlight (`#2B2B2B` / `#383838` + `#4DA3FF` icon/label accent).
    - Bottom: Quick action stack when active (`หยุดควบคุม`, `หยุดเสียง`, `หยุดสัญญาณชั่วคราว` / `เชื่อมต่อต่อ`) — always visible without scrolling.
  - **Right Main Area (`weight(1f)` on `#000000`):**
    - Clean page header (`อุปกรณ์`, `ปรับแต่ง`, `วิธีใช้`).
    - Error banner (if any) spanning full width at top.
    - **Tab 0 (`อุปกรณ์`):** Blocking accessibility prompt (full width if needed), then connected `DevicePanel` cards in a **2-column grid** (`Arrangement.spacedBy(16.dp)`), followed by paired/nearby offline devices in a 2-column grid.
    - **Tab 1 (`ปรับแต่ง`):** 2-column card grid pairing `เคอร์เซอร์และการเลื่อน` + `แนวหน้าจอ` on top, and `การควบคุมและเสียง` below.
    - **Tab 2 (`วิธีใช้`):** 2-column card grid for the 4 help cards (`จับคู่ครั้งแรก`, `ย้ายเมาส์เข้ามือถือ`, `แชร์เสียงระหว่างสองเครื่อง`, `คีย์ลัด เมื่อเมาส์อยู่บนมือถือ` with clean `#383838` keycap pills).
- **Compact / Folded (`maxWidth < 600.dp`):**
  - Classic `Scaffold` with `#000000` canvas, single-column `LazyColumn`, compact top header with inline status pill + pause/resume action, and clean `#1B1B1B` bottom `NavigationBar` (with slim top hairline `#262626`, no translucent frosted blur).
  - Quick action bar (`หยุดควบคุม` / `หยุดเสียง`) appears neatly right above the bottom `NavigationBar` only when active.
- **Shallow Landscape (`maxWidth >= 600.dp && maxHeight < 480.dp`):**
  - Sidebar narrows slightly (`188.dp`) with scrollable nav content so nothing is clipped on short screens.

### 4.3 Dialogs, Pointer Preview & App Search Overlay
- **[PhonePairingDialog.kt](../../../android/app/src/main/java/com/mineshare/mobile/PhonePairingDialog.kt) & [PointerSettingsPanel.kt](../../../android/app/src/main/java/com/mineshare/mobile/PointerSettingsPanel.kt):**
  - Dialog container uses `#1B1B1B` / `#2B2B2B` with `28dp` corner radius and crisp `1.dp` neutral border.
  - Pointer preview box in `PointerSettingsPanel.kt` replaces `.glass(...)` with a solid `#000000` preview surface + crisp `1.dp` `#383838` border so the user previews cursor colors accurately on true black.
  - Primary dialog buttons use pill shape (`CircleShape`) matching Desktop `.button-primary` / `.button-secondary`.
- **[SearchGlass.kt](../../../android/app/src/main/java/com/mineshare/mobile/SearchGlass.kt):**
  - Remove `leakBlue` and `leakViolet` radial glow layers completely.
  - Keep translucent dark pane (so the underlying app remains faintly visible per existing design intent) using **neutral charcoal/black only** (`#0F0F0F` / `#1B1B1B`) with a crisp subtle white rim (`#FFFFFF` @ 18% top → 6% bottom), and neutral/white-bordered pill controls (`#2B2B2B` unselected, `#383838` + `#4DA3FF` crisp border when selected).

---

## 5. Builder Calls & Verification Plan

### Decisions Left to Implementation
- Exact spacing/typography scale fine-tuning to ensure zero overflow across font scales up to `1.5f` and both unfolded (`~700–900dp` wide) and folded (`~340–410dp` wide) Z Fold 8 configurations.
- Whether the subtle dot grid on the `#000000` expanded canvas uses `Canvas` `drawBehind` with minimal draw calls for 120Hz smoothness.

### Verification
1. Unit + Lint + Debug APK build: `.\scripts\build-android.ps1 -SkipNative` (or full if native lib missing) and `./gradlew.bat :app:testDebugUnitTest :app:lintDebug`.
2. Existing & new Compose UI tests (`PhoneDashboardTest`, `PhonePairingDialogTest`, `PointerSettingsPanelTest`, `AppSearchOverlayTest`) plus adaptive width tests verifying Sidebar (`>= 600dp`) vs BottomBar (`< 600dp`).
3. Live ADB install & visual verification on the user's **Galaxy Z Fold 8** (both unfolded and folded screenshots via `adb exec-out screencap -p`).
