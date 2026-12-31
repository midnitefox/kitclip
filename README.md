# Kitclip

Trim a recording, save a playlist, export audio or make a transcript from a link or local video. Both apps include yt-dlp and FFmpeg.

**[Windows x64 · Portable](https://github.com/midnitefox/kitclip/releases/download/v1.2.4/Kitclip-Windows-x64.7z)**　 **[Android ARM64 · Preview](https://github.com/midnitefox/kitclip/releases/download/v1.2.4/Kitclip-Android-arm64-v8a-8.apk)**　 [Release notes and checksums](https://github.com/midnitefox/kitclip/releases/tag/v1.2.4)

| Light | Dark |
|:---:|:---:|
| [![Kitclip on Windows in Light with a 90-second clip and 17.1 MB estimate](docs/screenshots/light.png)](docs/screenshots/light.png) | [![Kitclip on Windows in Dark with the same clip selected](docs/screenshots/dark.png)](docs/screenshots/dark.png) |
| [<img src="docs/screenshots/android-light.png" width="226" alt="Android in Light with the clip selected from 00:35 to 02:05">](docs/screenshots/android-light.png) | [<img src="docs/screenshots/android-dark.png" width="226" alt="Android in Dark with audio levels and clip duration">](docs/screenshots/android-dark.png) |

<details>
<summary>See Catppuccin Mocha on Windows and Android</summary>

<a href="docs/screenshots/mocha.png"><img src="docs/screenshots/mocha.png" width="73%" alt="Kitclip for Windows in Catppuccin Mocha"></a>
<a href="docs/screenshots/android-mocha.png"><img src="docs/screenshots/android-mocha.png" width="25%" alt="Kitclip for Android in Catppuccin Mocha"></a>

</details>

## Get started

**Windows** · Extract the entire archive to a writable folder and open **Kitclip.exe**. Keep the folder together. If upgrading from v1.2.2 or earlier, extract to a new folder and copy your previous `data` folder across to keep your settings.

**Android preview** · Install the APK on a 64-bit ARM phone running Android 10 or later. Share a recording, paste links or use the folder button to open a local file. Pick a format, drag the handles and keep Kitclip open until saving finishes. Change **Save to** to use a different folder. The preview was tested on an emulator. Devices using 16 KB memory pages may have compatibility issues. [Android details](android/README.md)

## Editing and downloading

### Local videos

On Android, tap the folder icon beside Paste or choose Kitclip from a video’s Share menu. On Windows, drag a video into Kitclip, click **Open file**, or press **Ctrl+O**. The installed Windows copy also appears in Explorer under **Open with → Kitclip** after registration. The portable app can open a video passed as a command-line argument. Local video processing runs offline through the bundled FFmpeg tools.

Drag the markers or edit the times, preview the selection and click **Save clip**. **Precise** re-encodes the selection for accurate cuts. **Lossless** copies compressed video and audio without re-encoding, so the clip can begin at an earlier keyframe. Use **Advanced options** for a custom name or container. The source stays untouched, and duplicate files get numbered automatically.

For a fixed installation, `scripts/Register-OpenWith.ps1 -Executable <path-to-Kitclip.exe>` adds the current user's Explorer entries without changing default players. The portable app makes no registry changes on launch.

### Finding the right moment

Use the scene thumbnails to find the shot you want. The **Audio level** bars show where the sound gets louder or quieter. They reflect the average level over each interval, so a brief spike won't hide a quiet passage. The scale stays steady as you drag the handles.

On both platforms, **Clip duration** shows the length of your selection. When available, **Estimated file size** shows how much space the export may take at the chosen quality. Click or tap the preview to play, pause or resume. The playhead follows the current frame.

On Windows, hover over the filmstrip or drag a handle for a frame preview. On Android, drag a handle to inspect the cut. **Most replayed** jumps to a popular section if the site supplies that information.

Keep trimming while **Reading audio** is visible. If a track fails, Kitclip can try up to three formats in total, starting with a small one. If **Audio level unavailable** appears, choose **Retry** beside **Audio level**. Your start and end markers stay in place. You can still save the clip without a waveform.

Kitclip uses your local recording, a cached preview or a temporary audio track. Each temporary track is limited to 40 MiB and removed after analysis. Trying additional formats can use more data.

### Online media

1. Click **Paste link** or press **Ctrl+V**. Paste one link, several links separated by spaces or new lines, or a playlist. Review the queue and size estimates before selecting **Download all**. Press **Ctrl+L** to edit the link.
2. Choose **Video**, **Audio** or **Transcript** and check **Save to**. Video lists the source resolutions, including 4320p (8K) where available.
3. Keep the full timeline selected for the entire recording. For a clip, drag the two markers or type times in seconds, `mm:ss.xx` or `hh:mm:ss.xx`. **Reset** restores the full range.
4. Click **Download**. Use **Show in folder** to find the result. Existing files are kept and duplicate names receive a number.

Use **Tab** to move between controls. With a marker focused, arrow keys adjust it by 0.01 seconds. Hold **Shift** for one-second steps. **Space** activates the focused control or plays an available preview.

The gear or **F1** opens Settings. **Dark** is the default. Light, Dark and Catppuccin Mocha each have their own fox colors. The portable app saves your theme and destination in `data/settings.json` beside the executable.

## Appearance and updates

Click or drag the switch beside the gear to move between Light and your chosen dark theme. Choose Dark or Mocha in Settings. The button carries the active icon.

### Kitclip updates

Windows and Android check GitHub for a compatible Kitclip release once a day while the app is open. **Daily Kitclip update checks** is on by default in Settings. The check sends no media links. You choose when to install. If you’re on v1.2.2 or earlier, use the downloads above once to get the new updater.

- **Windows** — Select **Install update**. Kitclip verifies the signed download, backs up the current executable and restarts. Finish your clip first because restarting clears the selection and queue. The `data` and `bin` folders stay in place.
- **Android** — Tap **Update**. Kitclip checks the APK’s size, checksum, app ID, version and signer. Android may ask you to allow installs from Kitclip the first time. Confirm the update in Android.

### Downloader updates

On Windows, Kitclip also checks GitHub for stable yt-dlp releases once a day by default. Update requests contain no media links. Kitclip verifies the publisher's signed checksums, checks the downloaded file and installs it when the downloader is idle. Only the copy in Kitclip's `bin` folder changes. In Settings you can turn off automatic checks or installation, opt into Nightly, check manually or roll back to the previous version. Rolling back pauses automatic installation.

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

On Windows, Kitclip can use an installed Node.js runtime for link extraction and the bundled QuickJS runtime for portable use. Eligible high-resolution video cuts can use NVIDIA hardware encoding with CPU fallback. Android can use MediaCodec on supported hardware for high-resolution local cuts. Output file sizes can differ by encoder.

**Transcript** produces a plain text file. **Audio → Remove vocals** produces a 192 kbps instrumental MP3. Kitclip downloads a verified Whisper Tiny (117 MB) or Spleeter (36 MB) model on first use. Windows also downloads the [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) runtime (16 MB). Android includes the runtime in the APK. The tools process audio locally. Speech recognition and vocal separation are approximate. Review the result, particularly around pauses or overlapping voices.

Live and upcoming streams are unsupported. Trimming requires a known duration. Preview availability and sound depend on the streams the source provides. A download may work even when a preview is unavailable.

## Development

The [Android build](android/README.md) shares link parsing and timeline rules with Windows through Rust. See the [Android component notices](android/NOTICES.md) for source links and licenses.

The Windows app draws its own controls and window frame using Win32 and GDI+. It uses Windows fonts and native editing and folder selection. Rendering and input handling share the same layout.

On Windows x64 with Rust, MSVC build tools and the Windows SDK, run `./Build.ps1` in PowerShell to create `dist/Kitclip.exe`. This standalone build looks for tools in a sibling `bin` folder, then beside the executable, then on PATH. It saves preferences under `%LOCALAPPDATA%\Kitclip` and can import previous Clipline settings.

Run `./scripts/Portable.ps1` after building to create the portable folder and archive. Packaging uses curl and 7-Zip. The script pins [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12), [FFmpeg and FFprobe](https://www.gyan.dev/ffmpeg/builds/) and [QuickJS-NG](https://github.com/quickjs-ng/quickjs/releases/tag/v0.18.0). It checks download hashes, includes upstream notices and tests the archive. The `portable.flag` file selects portable preferences.

For an official Windows update, run `./scripts/Sign-Update.ps1 -OutputDirectory dist/v<version>` on the signing machine after packaging. Attach the resulting `.update` and `.update.sig` files to the same stable release as the archive. Kitclip checks the GitHub file digest and the signature over the platform, version tag and SHA-256 hash. Use the full archive for a first install or a change to the bundled tools.

- `cargo test --release --locked -- --test-threads=1` checks links, preferences, hidden-window controls and rendered alignment at different display scales across all three themes.
- `node tests/media.cjs` uses a twelve-second local video to exercise previews, clipping, downloads and cancellation. It requires Node.js and the media tools for development.
- `cargo test --release --locked youtube_clip -- --ignored --nocapture` runs the optional online three-second clip test.
- `cargo test --release --locked shell_icon -- --ignored` regenerates the transparent Explorer icon from the same fox paths in `ui/kitclip.svg` that the window uses. Rebuild after updating it.
