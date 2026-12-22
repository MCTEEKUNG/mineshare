# MineShare Android — Z Fold 8 UX/UI Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Redesign the MineShare Android UI to match the zero-glow Solid OLED Black (`#000000`) desktop design language (`ui/src/index.css`) with a Desktop-Twin Adaptive Sidebar layout tailored for Samsung Galaxy Z Fold 8 (unfolded & folded), and remove all colored glow gradients from both the dashboard and App Search overlay.

**Architecture:** Extract a pure, unit-testable layout classifier (`AdaptiveLayout.kt`) that switches `PhoneDashboard` between an expanded left-sidebar + 2-column grid layout (`width >= 600dp`) and a compact bottom-bar + 1-column layout (`width < 600dp`). Centralize desktop-aligned OLED black and neutral matte surface tokens in `MineShareTheme.kt`, remove colored radial glows in `MineShareTheme.kt` and `SearchGlass.kt`, and verify on unit tests, Compose UI tests, and the physical Galaxy Z Fold 8 over ADB.

**Tech Stack:** Kotlin, Jetpack Compose (Material 3), Gradle 8.13 (`./scripts/build-android.ps1 -SkipNative`), JUnit 4, Compose UI Test (`androidTest`), ADB (`%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`).

**Spec:** [2026-12-22-android-zfold-ux-ui-design.md](../specs/2026-12-22-android-zfold-ux-ui-design.md)

## Global Constraints

- Solid OLED Black (`#000000`) root canvas with **zero** colored radial glows or ambient color-bleed gradients anywhere in the app or overlays.
- Surface palette matches `ui/src/index.css` dark tokens: canvas `#000000`, sidebar `#1B1B1B`, panel `#2B2B2B`, elevated `#383838`, border `#262626`, control border `#6B6B6B`, primary accent `#4DA3FF` (`onPrimary #05111F`), crisp white pill `#F5F5F5` (`onPill #0A0A0A`), text `#F5F5F5` / `#B3B3B3`, semantic success `#8FE0B0`, warning `#F2C879`, error `#FF9C97`.
- Preserve all existing Thai copy, accessibility `contentDescription` / `stateDescription` semantics, and functional callbacks (no Rust/JNI, protocol, or backend changes).
- Existing `minSdk = 34`, `compileSdk = 36`, `targetSdk = 37`, and all existing tests in `android/app/src/test` and `android/app/src/androidTest` must continue to pass.
- Build and lint via `./scripts/build-android.ps1 -SkipNative` (which automatically selects Android Studio's JBR for Gradle 8.13).

## Review Focus

1. **Shallow landscape (`800dp x 360dp`) with blocking accessibility warning:** Sidebar must not clip vertical items, and `"เปิดการควบคุมมือถือก่อนใช้เมาส์"` + `"เปิดสิทธิ์ควบคุม"` must still appear above `"My laptop"` without scrolling (pinned by `PhoneDashboardTest.connectedWithoutControlLeadsWithThePermissionInLandscape` and `AdaptiveLayoutTest`).
2. **Large font scale (`fontScale >= 1.5f`) on unfolded Z Fold 8 (`768dp x 900dp`):** 2-column cards must gracefully collapse to 1 column when `fontScale >= 1.5f` so Thai toggle labels never wrap into unreadable narrow strips (pinned in `AdaptiveLayoutTest`).
3. **Fold ↔ Unfold state preservation:** Switching screen width across `600dp` must preserve selected `tab` (`rememberSaveable`) and per-tab scroll state without crashing or losing pairing dialogs (pinned in `PhoneDashboardTest`).
4. **Session quick actions always reachable with 30+ offline peers:** `"หยุดรับการควบคุมจากคอมพิวเตอร์"`, `"หยุดแชร์เสียงมือถือ"`, and pause/resume controls must remain visible without scrolling in both unfolded Sidebar and folded Bottom Bar (pinned in `PhoneDashboardTest`).
5. **App Search overlay readability without colored glows:** Removing `leakBlue` / `leakViolet` in `SearchGlass.kt` must preserve `paneAlpha(blurred)` legibility and distinct selected/unselected control drawables (pinned in `SearchGlassTest`).

---

### Task 1: Adaptive Layout Classifier & 2-Column Grid Helper

**Files:**
- Create: `android/app/src/main/java/com/mineshare/mobile/AdaptiveLayout.kt`
- Test: `android/app/src/test/java/com/mineshare/mobile/AdaptiveLayoutTest.kt`

**Interfaces:**
- Consumes: Compose `foundation.layout` (`Row`, `Column`, `Box`, `Spacer`), `Dp`.
- Produces:
  - `enum class DashboardLayoutMode { COMPACT, EXPANDED_SIDEBAR, SHALLOW_SIDEBAR }`
  - `data class DashboardLayoutSpec(val mode: DashboardLayoutMode, val sidebarWidthDp: Int, val gridColumns: Int, val showDotGrid: Boolean)`
  - `fun classifyDashboardLayout(widthDp: Float, heightDp: Float, fontScale: Float = 1f): DashboardLayoutSpec`
  - `@Composable fun <T> AdaptiveCardGrid(items: List<T>, columns: Int, horizontalSpacing: Dp, verticalSpacing: Dp, modifier: Modifier = Modifier, itemContent: @Composable (T) -> Unit)`

- [ ] **Step 1: Write the failing unit tests in `AdaptiveLayoutTest.kt`**

```kotlin
package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AdaptiveLayoutTest {
    @Test fun foldedCoverScreenUsesCompactSingleColumn() {
        val spec = classifyDashboardLayout(widthDp = 360f, heightDp = 800f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.COMPACT, spec.mode)
        assertEquals(0, spec.sidebarWidthDp)
        assertEquals(1, spec.gridColumns)
        assertFalse(spec.showDotGrid)
    }

    @Test fun unfoldedZFoldUsesExpandedSidebarAndTwoColumns() {
        val spec = classifyDashboardLayout(widthDp = 768f, heightDp = 900f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, spec.mode)
        assertEquals(220, spec.sidebarWidthDp)
        assertEquals(2, spec.gridColumns)
        assertTrue(spec.showDotGrid)
    }

    @Test fun shallowLandscapeUsesNarrowSidebar() {
        val spec = classifyDashboardLayout(widthDp = 800f, heightDp = 360f, fontScale = 1f)
        assertEquals(DashboardLayoutMode.SHALLOW_SIDEBAR, spec.mode)
        assertEquals(188, spec.sidebarWidthDp)
        assertEquals(2, spec.gridColumns)
    }

    @Test fun largeFontScaleCollapsesGridToSingleColumnEvenWhenUnfolded() {
        val spec = classifyDashboardLayout(widthDp = 768f, heightDp = 900f, fontScale = 1.5f)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, spec.mode)
        assertEquals(1, spec.gridColumns)
    }

    @Test fun breakpointAt600DpSwitchesFromCompactToSidebar() {
        assertEquals(DashboardLayoutMode.COMPACT, classifyDashboardLayout(599f, 800f).mode)
        assertEquals(DashboardLayoutMode.EXPANDED_SIDEBAR, classifyDashboardLayout(600f, 800f).mode)
    }
}
```

- [ ] **Step 2: Run unit test to verify it fails**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: FAIL with unresolved reference `classifyDashboardLayout` / `DashboardLayoutMode`.

- [ ] **Step 3: Implement `AdaptiveLayout.kt`**

Implement `DashboardLayoutMode`, `DashboardLayoutSpec`, `classifyDashboardLayout(widthDp: Float, heightDp: Float, fontScale: Float = 1f): DashboardLayoutSpec`, and `AdaptiveCardGrid` in `android/app/src/main/java/com/mineshare/mobile/AdaptiveLayout.kt`.
- Rules: `widthDp < 600f` → `COMPACT` (`sidebarWidthDp = 0`, `gridColumns = 1`, `showDotGrid = false`); `widthDp >= 600f && heightDp < 480f` → `SHALLOW_SIDEBAR` (`sidebarWidthDp = 188`, `gridColumns = if (fontScale < 1.5f) 2 else 1`, `showDotGrid = true`); otherwise `EXPANDED_SIDEBAR` (`sidebarWidthDp = 220`, `gridColumns = if (fontScale < 1.5f) 2 else 1`, `showDotGrid = true`).
- `AdaptiveCardGrid` chunks `items` by `columns.coerceAtLeast(1)`, rendering equal-width `Row` cells with `Modifier.weight(1f)` and empty `Spacer(Modifier.weight(1f))` fillers for an odd last row so cards never stretch asymmetrically.

- [ ] **Step 4: Run unit tests and verify pass**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: `:app:testDebugUnitTest` PASS including all 5 tests in `AdaptiveLayoutTest`.

- [ ] **Step 5: Commit**

```powershell
git add android/app/src/main/java/com/mineshare/mobile/AdaptiveLayout.kt android/app/src/test/java/com/mineshare/mobile/AdaptiveLayoutTest.kt
git commit -m "feat(android): add adaptive layout classifier for Z Fold screens"
```

---

### Task 2: Solid OLED Black Theme System & Edge-to-Edge Activity

**Files:**
- Modify: `android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt`
- Modify: `android/app/src/main/java/com/mineshare/mobile/MainActivity.kt`

**Interfaces:**
- Consumes: `ui/src/index.css` dark color tokens (copied verbatim in Global Constraints).
- Produces:
  - `object MineShareTokens` with `Canvas = Color(0xFF000000)`, `Sidebar = Color(0xFF1B1B1B)`, `Panel = Color(0xFF2B2B2B)`, `Elevated = Color(0xFF383838)`, `Border = Color(0xFF262626)`, `Hairline = Color.White.copy(alpha = 0.08f)`, `ControlBorder = Color(0xFF6B6B6B)`, `Accent = Color(0xFF4DA3FF)`, `OnAccent = Color(0xFF05111F)`, `AccentSoft = Color(0xFF4DA3FF).copy(alpha = 0.14f)`, `Pill = Color(0xFFF5F5F5)`, `OnPill = Color(0xFF0A0A0A)`, `TextPrimary = Color(0xFFF5F5F5)`, `TextMuted = Color(0xFFB3B3B3)`, `Success = Color(0xFF8FE0B0)`, `Warning = Color(0xFFF2C879)`, `Error = Color(0xFFFF9C97)`, `DotGrid = Color.White.copy(alpha = 0.14f)`.
  - `val PanelShape = RoundedCornerShape(28.dp)`
  - `val SidebarShape = RoundedCornerShape(28.dp)`
  - `@Composable fun SolidCanvas(modifier: Modifier = Modifier, showDotGrid: Boolean = false, content: @Composable BoxScope.() -> Unit)`
  - `fun Modifier.surfacePanel(shape: Shape = PanelShape, containerColor: Color = MineShareTokens.Panel, borderColor: Color = MineShareTokens.Hairline): Modifier`
  - Keep `MineShareTheme` updated to use `MineShareTokens` in `darkColorScheme(...)`.
  - Keep a temporary `@Deprecated` alias or update all call sites of `GlassBackground` and `Modifier.glass` in Tasks 3 & 4 so every intermediate commit compiles cleanly.

- [ ] **Step 1: Update `MineShareTheme.kt` with `MineShareTokens`, `SolidCanvas`, and `Modifier.surfacePanel`**

In `android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt`:
- Update `MineShareColors` to use the exact `MineShareTokens` values (`background = #000000`, `surface = #1B1B1B`, `surfaceContainer = #2B2B2B`, `surfaceContainerHigh = #383838`, `primary = #4DA3FF`, `onPrimary = #05111F`, `onBackground = #F5F5F5`, `onSurface = #F5F5F5`, `onSurfaceVariant = #B3B3B3`, `outline = #6B6B6B`, `outlineVariant = #262626`, `error = #FF9C97`).
- Implement `SolidCanvas`: solid `MineShareTokens.Canvas` (`#000000`) with NO colored glows; when `showDotGrid` is true, draw a subtle `1.dp` radius white dot grid at `16.dp` spacing using `drawBehind` and `MineShareTokens.DotGrid`.
- Implement `Modifier.surfacePanel(shape, containerColor, borderColor)`: clips to `shape`, fills with `containerColor`, adds crisp `1.dp` `borderColor`.
- Temporarily delegate `GlassBackground` → `SolidCanvas` and `Modifier.glass` → `Modifier.surfacePanel` (removing all radial glow code immediately) so existing callers compile until Tasks 3–4 remove the old names completely.

- [ ] **Step 2: Enable dark edge-to-edge system bars in `MainActivity.kt`**

In `android/app/src/main/java/com/mineshare/mobile/MainActivity.kt`:
- Call `enableEdgeToEdge(statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT), navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))` in `onCreate` before `setContent`.
- Replace `GlassBackground { ... }` with `SolidCanvas { ... }`.

- [ ] **Step 3: Build and verify unit tests + lint pass**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: BUILD SUCCESSFUL, lint passes with 0 errors.

- [ ] **Step 4: Commit**

```powershell
git add android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt android/app/src/main/java/com/mineshare/mobile/MainActivity.kt
git commit -m "feat(android): replace frosted glow theme with solid OLED black tokens"
```

---

### Task 3: Desktop-Twin Adaptive Sidebar & Z Fold 8 Dashboard (`PhoneDashboard.kt`)

**Files:**
- Modify: `android/app/src/main/java/com/mineshare/mobile/PhoneDashboard.kt`
- Modify: `android/app/src/androidTest/java/com/mineshare/mobile/PhoneDashboardTest.kt`

**Interfaces:**
- Consumes: `classifyDashboardLayout`, `DashboardLayoutMode`, `AdaptiveCardGrid` from `AdaptiveLayout.kt`; `MineShareTokens`, `SolidCanvas`, `Modifier.surfacePanel`, `PanelShape`, `SidebarShape` from `MineShareTheme.kt`.
- Produces: Updated `PhoneDashboard(...)` keeping its exact public signature so `MainActivity.kt` and all existing tests remain source-compatible, plus semantic test tags `"dashboard-sidebar"` and `"dashboard-bottom-bar"`.

- [ ] **Step 1: Add failing Z Fold 8 unfolded Compose UI tests to `PhoneDashboardTest.kt`**

Add two tests to `android/app/src/androidTest/java/com/mineshare/mobile/PhoneDashboardTest.kt`:
- `unfoldedZFoldShowsSidebarAndHidesBottomBar`: renders `PhoneDashboard` inside `Modifier.requiredSize(768.dp, 900.dp)` with 2 connected peers (`"Desktop PC"` and `"My laptop"`), asserts `onNodeWithTag("dashboard-sidebar").assertIsDisplayed()`, `onNodeWithTag("dashboard-bottom-bar").assertDoesNotExist()`, and asserts both peer cards are displayed side-by-side (`abs(pcBounds.top - laptopBounds.top) < 4f` and `pcBounds.right <= laptopBounds.left`).
- `foldedCoverScreenShowsBottomBarAndHidesSidebar`: renders `PhoneDashboard` inside `Modifier.requiredSize(360.dp, 800.dp)`, asserts `onNodeWithTag("dashboard-bottom-bar").assertIsDisplayed()` and `onNodeWithTag("dashboard-sidebar").assertDoesNotExist()`.

- [ ] **Step 2: Refactor `PhoneDashboard.kt` into Adaptive Sidebar (unfolded) + Clean Bottom Bar (folded)**

In `android/app/src/main/java/com/mineshare/mobile/PhoneDashboard.kt`:
- Inside `BoxWithConstraints(Modifier.fillMaxSize())`, compute `val layout = classifyDashboardLayout(maxWidth.value, maxHeight.value, LocalDensity.current.fontScale)`.
- Wrap content in `SolidCanvas(showDotGrid = layout.showDotGrid)`:
  - When `layout.mode != DashboardLayoutMode.COMPACT` (`EXPANDED_SIDEBAR` or `SHALLOW_SIDEBAR`):
    - Render a `Row(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp))`.
    - **Left Sidebar (`Modifier.width(layout.sidebarWidthDp.dp).fillMaxHeight().surfacePanel(SidebarShape, MineShareTokens.Sidebar, MineShareTokens.Border).testTag("dashboard-sidebar")`):**
      - Top header: `"MineShare"`, `Build.MODEL`, and status pill with `8.dp` semantic dot (`MineShareTokens.Success` when connected, `MineShareTokens.Accent` when running, `MineShareTokens.TextMuted` when paused/idle).
      - Middle scrollable nav (`Column(Modifier.weight(1f).verticalScroll(...))`): 3 full-width pill nav buttons (`อุปกรณ์`, `ปรับแต่ง`, `วิธีใช้`) with `#2B2B2B` active fill + `#4DA3FF` icon/text tint.
      - Bottom pinned session actions (never scrolled off-screen): `"หยุดควบคุม"` (`contentDescription = "หยุดรับการควบคุมจากคอมพิวเตอร์"`), `"หยุดเสียง"` (`contentDescription = "หยุดแชร์เสียงมือถือ"`), and `"เชื่อมต่อต่อ"` / `"หยุดสัญญาณชั่วคราว"` (`contentDescription = "หยุดสัญญาณชั่วคราว ตัดการเชื่อมต่อทุกเครื่อง"`).
    - **Right Main Area (`Modifier.weight(1f).fillMaxHeight()`):**
      - `LazyColumn` keyed by `destination` with per-tab `LazyListState`.
      - Tab 0 (`อุปกรณ์`): blocking `ControlPermissionPanel` at top if `!state.accessibility && connected > 0`, then connected peers in `AdaptiveCardGrid(connectedPeers, columns = layout.gridColumns, ...)`, then offline/nearby peers in `AdaptiveCardGrid(...)`.
      - Tab 1 (`ปรับแต่ง`): `AdaptiveCardGrid` placing `PointerSettingsPanel` + rotation panel side-by-side, followed by control/audio panel.
      - Tab 2 (`วิธีใช้`): `AdaptiveCardGrid` placing the 4 help cards in 2 columns, styling shortcut keys as `#383838` rounded keycap pills (`RoundedCornerShape(8.dp)`).
  - When `layout.mode == DashboardLayoutMode.COMPACT`:
    - Render `Scaffold` with transparent container (showing `#000000` `SolidCanvas`), single-column `LazyColumn`, compact header with status pill + pause/resume button, and solid `#1B1B1B` bottom bar (`Modifier.testTag("dashboard-bottom-bar")`) with `1.dp` `#262626` top divider and optional quick-action row above `NavigationBar`.
- Update `DashboardPanel` to use `Modifier.fillMaxWidth().surfacePanel().padding(20.dp)` and primary/outlined buttons to pill shapes (`CircleShape`) matching Desktop.
- Ensure `AlertDialog` for forget-peer uses `containerColor = MineShareTokens.Sidebar` and `shape = PanelShape`.

- [ ] **Step 3: Build and verify unit tests + lint pass**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: BUILD SUCCESSFUL, lint passes with 0 errors.

- [ ] **Step 4: Commit**

```powershell
git add android/app/src/main/java/com/mineshare/mobile/PhoneDashboard.kt android/app/src/androidTest/java/com/mineshare/mobile/PhoneDashboardTest.kt
git commit -m "feat(android): implement Desktop-Twin adaptive sidebar layout for Z Fold 8"
```

---

### Task 4: Dialogs, Pointer Preview & SearchGlass Glow Removal

**Files:**
- Modify: `android/app/src/main/java/com/mineshare/mobile/PhonePairingDialog.kt`
- Modify: `android/app/src/main/java/com/mineshare/mobile/PointerSettingsPanel.kt`
- Modify: `android/app/src/main/java/com/mineshare/mobile/SearchGlass.kt`
- Modify: `android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt` (remove temporary deprecated `GlassBackground` / `Modifier.glass` shims)
- Test: `android/app/src/test/java/com/mineshare/mobile/SearchGlassTest.kt`

**Interfaces:**
- Consumes: `MineShareTokens`, `PanelShape`, `Modifier.surfacePanel` from `MineShareTheme.kt`.
- Produces: Zero-glow `SearchGlass.pane(...)` and `SearchGlass.control(...)`, plus solid-dark `PhonePairingDialog` and `PointerSettingsPanel`.

- [ ] **Step 1: Write unit test `SearchGlassTest.kt` pinning zero-glow layers**

```kotlin
package com.mineshare.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class SearchGlassTest {
    @Test fun paneAlphaPreservesReadabilityContract() {
        assertEquals(0.66f, SearchGlass.paneAlpha(blurred = true))
        assertEquals(0.56f, SearchGlass.paneAlpha(blurred = false))
    }

    @Test fun searchGlassDisablesColoredGlowLeaks() {
        assertFalse(SearchGlass.USES_COLORED_GLOW)
    }
}
```

- [ ] **Step 2: Run unit test to verify it fails**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: FAIL with unresolved reference `USES_COLORED_GLOW`.

- [ ] **Step 3: Clean up `SearchGlass.kt`, `PhonePairingDialog.kt`, `PointerSettingsPanel.kt`, and remove legacy glass shims**

- In `SearchGlass.kt`:
  - Add `const val USES_COLORED_GLOW = false`.
  - Remove `glow(...)`, `leakBlue`, and `leakViolet` completely.
  - Build `pane(...)` from 2 clean layers: subtle white rim (`#FFFFFF` @ 18% top → 6% bottom) + solid neutral charcoal/black translucent base (`#0F0F0F` → `#1B1B1B` at `paneAlpha(blurred)`).
  - Build `control(...)` with neutral `#2B2B2B` unselected surface / `#383838` selected surface + crisp `#4DA3FF` selected border (`#FFFFFF` @ 14% unselected border), no colored wash glow.
- In `PointerSettingsPanel.kt`:
  - Replace `.glass(MaterialTheme.shapes.medium)` on `AndroidView` preview with `.surfacePanel(RoundedCornerShape(16.dp), containerColor = MineShareTokens.Canvas, borderColor = MineShareTokens.Elevated)`.
  - Set `AlertDialog` `containerColor = MineShareTokens.Sidebar`, `shape = PanelShape`.
- In `PhonePairingDialog.kt`:
  - Set `AlertDialog` `containerColor = MineShareTokens.Sidebar`, `shape = PanelShape`.
- In `MineShareTheme.kt`:
  - Delete any remaining `GlassBackground` / `Modifier.glass` compatibility shims so zero legacy frosted-glow APIs remain.

- [ ] **Step 4: Run build, unit tests, and lint**

Run: `.\scripts\build-android.ps1 -SkipNative`
Expected: BUILD SUCCESSFUL, all unit tests pass, 0 lint errors.

- [ ] **Step 5: Commit**

```powershell
git add android/app/src/main/java/com/mineshare/mobile/SearchGlass.kt android/app/src/main/java/com/mineshare/mobile/PhonePairingDialog.kt android/app/src/main/java/com/mineshare/mobile/PointerSettingsPanel.kt android/app/src/main/java/com/mineshare/mobile/MineShareTheme.kt android/app/src/test/java/com/mineshare/mobile/SearchGlassTest.kt
git commit -m "feat(android): remove colored glows from SearchGlass and align dialogs with OLED black theme"
```

---

### Task 5: Physical Galaxy Z Fold 8 Verification over ADB

**Files:**
- No product code edits (verification & visual sign-off).

**Interfaces:**
- Consumes: Built debug APK at `android/app/build/outputs/apk/debug/app-debug.apk` and instrumentation tests in `android/app/src/androidTest`.

- [ ] **Step 1: Verify ADB connection to Galaxy Z Fold 8**

Run: `& "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe" devices -l`
Expected: One authorized `device` entry for the Galaxy Z Fold 8. (If empty or `unauthorized`, prompt user to plug in USB cable and tap **Allow USB debugging** on the phone.)

- [ ] **Step 2: Run full Compose instrumentation test suite on Z Fold 8**

Run:
```powershell
$env:JAVA_HOME = 'C:/Program Files/Android/Android Studio/jbr'
$env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA 'Android/Sdk'
Push-Location android
try { ./gradlew.bat :app:connectedDebugAndroidTest --console plain } finally { Pop-Location }
```
Expected: All instrumentation tests (`PhoneDashboardTest`, `PhonePairingDialogTest`, `PointerSettingsPanelTest`, `AppSearchOverlayTest`) PASS on the physical device.

- [ ] **Step 3: Install debug APK, launch app, and inspect unfolded + folded screenshots**

Run:
```powershell
$adb = "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe"
& $adb install -r android/app/build/outputs/apk/debug/app-debug.apk
& $adb shell am start -n com.mineshare.mobile/.MainActivity
```
Capture unfolded screenshot (`adb exec-out screencap -p`) and folded cover-screen screenshot, inspect both visually via `read_file`, and confirm:
- True solid `#000000` OLED black background with zero colored glow.
- Crisp `#1B1B1B` left sidebar + 2-column `#2B2B2B` cards when unfolded.
- Clean `#1B1B1B` bottom bar + 1-column cards when folded.
- No clipped text, overlapping system bars, or layout jumps.
