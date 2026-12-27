# Kitclip

Trim a recording, save a playlist, export audio or make a transcript from a link or local video. Both apps include yt-dlp and FFmpeg.

**[Windows x64 · Portable](https://github.com/midnitefox/kitclip/releases/download/v1.2/Kitclip-Windows-x64.7z)**　 **[Android ARM64 · Preview](https://github.com/midnitefox/kitclip/releases/download/v1.2/Kitclip-Android-arm64-v8a-4.apk)**　 [Release notes and checksums](https://github.com/midnitefox/kitclip/releases/tag/v1.2)

| Light | Dark |
|:---:|:---:|
| [![Kitclip on Windows in Light with a 90-second clip selected](docs/screenshots/light.png)](docs/screenshots/light.png) | [![Kitclip on Windows in Dark with the same clip selected](docs/screenshots/dark.png)](docs/screenshots/dark.png) |
| [<img src="docs/screenshots/android-light.png" width="226" alt="Android in Light with the clip selected from 00:35 to 02:05">](docs/screenshots/android-light.png) | [<img src="docs/screenshots/android-dark.png" width="226" alt="Android in Dark with the same timeline selection">](docs/screenshots/android-dark.png) |

<details>
<summary>See Catppuccin Mocha on Windows and Android</summary>

<a href="docs/screenshots/mocha.png"><img src="docs/screenshots/mocha.png" width="73%" alt="Kitclip for Windows in Catppuccin Mocha"></a>
<a href="docs/screenshots/android-mocha.png"><img src="docs/screenshots/android-mocha.png" width="25%" alt="Kitclip for Android in Catppuccin Mocha"></a>

</details>

## Get started

**Windows** · Extract the entire archive to a writable folder and open **Kitclip.exe**. Keep the folder together. To upgrade, extract to a new folder and copy your previous `data` folder across to keep your settings.

**Android preview** · Install the APK on a 64-bit ARM phone running Android 10 or later. Share a recording, paste links or use the folder button to open a local file. Pick a format, drag the handles and keep Kitclip open until saving finishes. Change **Save to** to use a different folder. The preview was tested on an emulator. Devices using 16 KB memory pages may have compatibility issues. [Android details](android/README.md)

## Editing and downloading

### Local videos

On Android, tap the folder icon beside Paste or choose Kitclip from a video’s Share menu. On Windows, drag a video into Kitclip, click **Open file**, or press **Ctrl+O**. The installed Windows copy also appears in Explorer under **Open with → Kitclip** after registration. The portable app can open a video passed as a command-line argument. Local video processing runs offline through the bundled FFmpeg tools.

Drag the markers or edit the times, preview the selection and click **Save clip**. **Precise** re-encodes the selection for accurate cuts. **Lossless** copies compressed video and audio without re-encoding, so the clip can begin at an earlier keyframe. Use **Advanced options** for a custom name or container. The source stays untouched, and duplicate files get numbered automatically.

For a fixed installation, `scripts/Register-OpenWith.ps1 -Executable <path-to-Kitclip.exe>` adds the current user's Explorer entries without changing default players. The portable app makes no registry changes on launch.

### MiniMax H3 preset

After loading a local file or a link, select **H3** in the options panel. Choose **0°, 90°, 180° or 270°** to rotate clockwise from the original display orientation. The preview turns immediately. The exported frames include the rotation, so players and H3 see the same orientation. Adjust the markers and check the duration and frame count before choosing **Save H3 clip**. Turning H3 off restores your original range and format choices. Kitclip prepares the target video locally and leaves the character swap to your workflow.

- Under **Rotate**, select **5s**, **6s**, **7s** or **8s** to lock the duration. Drag anywhere on the timeline to move the whole selection. Click the selected length again to unlock the markers. The labels show rounded seconds. Exports use the nearest compatible lengths of 124, 141, 175 or 192 frames respectively. A length is unavailable if it would exceed the source duration.
- The timeline snaps to **56–345 frames** at 24 fps (about 2.33–14.38 seconds). These are the lengths in the [MiniMax H3 reference window](https://github.com/MiniMax-AI/MiniMax-H3/blob/main/README.md) that satisfy [ComfyUI’s frame-count rule](https://github.com/Comfy-Org/ComfyUI/blob/master/comfy_extras/nodes_minimax_h3.py). Longer selections start with the longest usable clip. Move either marker to adjust it.
- The picture fits a 720p limit with canvas dimensions in multiples of 32. Full HD landscape becomes 1248 × 704, portrait becomes 704 × 1248, and square footage fits 704 × 704. Small borders preserve framing. Kitclip keeps the original playback speed.
- The output is an H.264 MP4 with a `_H3` suffix, CRF 16, YUV 4:2:0 and stereo AAC at 32 kHz when audio is present. Load it at 24 fps and use the displayed frame count for the matching H3 length.

### Online media

1. Click **Paste link** or press **Ctrl+V**. Paste one link, several links separated by spaces or new lines, or a playlist. Review the queue and size estimates before selecting **Download all**. Press **Ctrl+L** to edit the link.
2. Choose **Video**, **Audio** or **Transcript** and check **Save to**. Video lists the source resolutions, including 4320p (8K) where available.
3. Keep the full timeline selected for the entire recording. For a clip, drag the two markers or type times in seconds, `mm:ss.xx` or `hh:mm:ss.xx`. **Reset** restores the full range.
4. Click **Download**. Use **Show in folder** to find the result. Existing files are kept and duplicate names receive a number.

Use **Tab** to move between controls. With a marker focused, arrow keys adjust it by 0.01 seconds. Hold **Shift** for one-second steps. **Space** activates the focused control or plays an available preview.

The gear or **F1** opens Settings. **Dark** is the default. Light, Dark and Catppuccin Mocha each have their own fox colors. The portable app saves your theme and destination in `data/settings.json` beside the executable.

## Theme switch and downloader updates

Click or drag the switch beside the gear to move between Light and your chosen dark theme. Choose Dark or Mocha in Settings. The button carries the active icon.

On Windows, Kitclip checks GitHub by default for stable yt-dlp releases once a day while the app is open. Update requests contain no media links. Kitclip verifies the publisher's signed checksums, checks the downloaded file and installs it when the downloader is idle. Only the copy in Kitclip's `bin` folder changes. In Settings you can turn off automatic checks or installation, opt into Nightly, check manually or roll back to the previous version. Rolling back pauses automatic installation.

If the site stops returning usable media information, **Update and Retry** checks for a verified update and repeats the failed operation once, including when the downloader is already current. A failed update leaves your selection available. For a download failure, **Retry download** skips the update check.

On Android, yt-dlp ships inside the signed app. **Update and Retry** checks for a newer Kitclip package. If you install an update, reopen the app within 30 minutes to resume. If the app is current, it retries immediately.

## Advanced options

Open **Advanced options** below Quality. Scroll inside the panel and press **Esc** or click the back arrow to return. Changes apply immediately for this session. The panel's **Reset** button leaves the clip range intact.

- Set a file name and choose automatic video output, MP4 or MKV. Audio options include MP3, FLAC and WAV.
- **Precise** re-encodes for accurate video cuts. **Fast** copies streams and may start at an earlier keyframe. Frame rate and audio encoding can affect the final length.
- Optional metadata may include the source link. Speed limits and retry counts apply to full downloads.

## Site support and privacy

Kitclip reads the clipboard when you paste. Inspecting a link contacts the source. The app uses [yt-dlp's extractors](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md), including YouTube, Facebook, Instagram, TikTok and X. It ignores external yt-dlp configuration and does not import browser cookies. Specific posts may require sign-in or be unavailable. Save only media you have permission to use.

The queue handles one full file at a time. Cancel keeps completed files. Sizes marked ≈ are estimates and unavailable sizes are excluded from the total. For a clip, paste a single video. Hover the timeline on Windows or drag a handle on Android to preview the marked frame. **Most replayed** centers your selection on the source’s replay peak when available. A full selection starts with up to 30 seconds.

Kitclip uses storyboard images when supplied. For short videos it can fetch a temporary video file of up to 40 MiB as soon as you paste a link. This lets the timeline, playback and exact frame previews share a local file. A preview can also supply a precise cut if it matches the full-quality selection. Switching sources or closing the app releases the temporary file. Hover frames stay in memory for the current video.

On Windows, Kitclip can use an installed Node.js runtime for link extraction and the bundled QuickJS runtime for portable use. Eligible high-resolution video cuts can use NVIDIA hardware encoding with CPU fallback. Android can use MediaCodec on supported hardware for high-resolution local cuts. Output file sizes can differ by encoder. H3 keeps its fixed frame and encoding settings.

**Transcript** produces a plain text file. **Audio → Remove vocals** produces a 192 kbps instrumental MP3. Kitclip downloads a verified Whisper Tiny (117 MB) or Spleeter (36 MB) model on first use. Windows also downloads the [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) runtime (16 MB). Android includes the runtime in the APK. The tools process audio locally. Speech recognition and vocal separation are approximate. Review the result, particularly around pauses or overlapping voices.

Live and upcoming streams are unsupported. Trimming requires a known duration. Preview availability and sound depend on the streams the source provides. A download may work even when a preview is unavailable.

## Development

The [Android build](android/README.md) shares its link parsing, time markers, H3 frame rules and sizing with Windows through Rust. See the [Android component notices](android/NOTICES.md) for source links and licenses.

The Windows app draws its own controls and window frame using Win32 and GDI+. It uses Windows fonts and native editing and folder selection. Rendering and input handling share the same layout.

On Windows x64 with Rust, MSVC build tools and the Windows SDK, run `./Build.ps1` in PowerShell to create `dist/Kitclip.exe`. This standalone build looks for tools in a sibling `bin` folder, then beside the executable, then on PATH. It saves preferences under `%LOCALAPPDATA%\Kitclip` and can import previous Clipline settings.

Run `./scripts/Portable.ps1` after building to create the portable folder and archive. Packaging uses curl and 7-Zip. The script pins [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12), [FFmpeg and FFprobe](https://www.gyan.dev/ffmpeg/builds/) and [QuickJS-NG](https://github.com/quickjs-ng/quickjs/releases/tag/v0.18.0). It checks download hashes, includes upstream notices and tests the archive. The `portable.flag` file selects portable preferences.

- `cargo test --release --locked -- --test-threads=1` checks links, preferences, hidden-window controls and rendered alignment at different display scales across all three themes.
- `node tests/media.cjs` uses a twelve-second local video to exercise previews, clipping, downloads and cancellation. It requires Node.js and the media tools for development.
- `cargo test --release --locked youtube_clip -- --ignored --nocapture` runs the optional online three-second clip test.
- `cargo test --release --locked shell_icon -- --ignored` regenerates the transparent Explorer icon from the same fox paths in `ui/kitclip.svg` that the window uses. Rebuild after updating it.
