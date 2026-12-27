# MineShare desk story

The [README](../../README.md) opens with a silent 15-second loop. A keyboard follows the pointer to Ubuntu, a note travels to Windows via the clipboard, and `Ctrl+F` opens Finder on a Samsung Galaxy phone. The UI is illustrated. Device names, text and latency are examples.

## Edit

Run these commands from the repository root with Node.js 24 and npm.

```sh
cd media/promo
npm ci
npm run dev
```

Select **DeskStory** in Remotion Studio. Edit the camera and pointer path in [motion.ts](src/motion.ts), the devices in [Hardware.tsx](src/Hardware.tsx), and the screen contents in [Desktop.tsx](src/Desktop.tsx) and [Galaxy.tsx](src/Galaxy.tsx). [Composition.tsx](src/Composition.tsx) controls the captions, shortcuts and lighting. All motion follows the frame clock.

The logo comes directly from the [desktop app](../../ui/src/assets/mineshare-app-icon.svg). Check the [desktop colors](../../ui/src/index.css) and [phone UI](../../android/app/src/main/java/com/mineshare/mobile/PhoneDashboard.kt) when changing the illustrations. The published render uses Segoe UI Variable and Leelawadee UI on Windows. Other systems need a Thai-capable fallback font.

## Export

From `media/promo`, use FFmpeg with `libx264` and `libwebp_anim`. Render the 450 PNG frames once to avoid re-encoding compressed video. Frame zero is also the reduced-motion poster.

```sh
npm run lint
npx remotion render DeskStory out/frames --sequence --image-format=png --concurrency=6
ffmpeg -y -framerate 30 -i out/frames/element-%03d.png -c:v libx264 -pix_fmt yuv420p -crf 16 -preset slow -movflags +faststart ../../docs/media/desk-story.mp4
ffmpeg -y -framerate 30 -i out/frames/element-%03d.png -vf "scale=1120:-2:flags=lanczos,format=bgra" -c:v libwebp_anim -quality 75 -compression_level 6 -loop 0 out/desk-story.webp
```

Publish from the same directory with PowerShell. The filename includes the first eight hex digits of the WebP hash to prevent stale previews.

```powershell
Copy-Item out/frames/element-000.png ../../docs/media/desk-story-poster.png
$hash = (Get-FileHash out/desk-story.webp -Algorithm SHA256).Hash.Substring(0, 8).ToLowerInvariant()
Copy-Item out/desk-story.webp "../../docs/media/desk-story-$hash.webp"
```

Update the root README image path and remove the superseded WebP. Check that the first and last frames match, the cursor lands on each editor icon, and the poster appears with reduced motion enabled. The WebP encoder can combine identical frames while retaining their display time.

## Artwork

The device illustrations and original source use the repository’s MIT license. The [Ubuntu Circle of Friends](https://assets.ubuntu.com/v1/ce518a18-CoF-2022_solid+O.svg), Windows and Android marks identify the platforms and belong to their respective owners. Remotion has its own license.
