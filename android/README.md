# Kitclip for Android

[Download the signed ARM64 preview](https://github.com/midnitefox/kitclip/releases/download/v1.2.4/Kitclip-Android-arm64-v8a-8.apk) · [Third-party notices and sources](NOTICES.md)

Use the folder button to open a recording, share a video from another app, or paste one or more web links. Tap the preview to play, pause or resume the selection. Follow the playhead across the thumbnails and check the duration and estimated file size below. Drag the handles to see the marked frame or tap a time to enter it. **Most replayed** appears when the source supplies a replay graph. For a playlist, review estimated sizes and choose **Download all**. Finished files remain if the queue is canceled.

- **Video** exports MP4 or MKV. The waveform shows where the audio gets louder or quieter. You can keep trimming while Kitclip reads audio. It can try up to three formats and removes each temporary track after analysis. Each track can use up to 40 MiB of data. If the waveform is unavailable, tap the retry button in **Clip range** to try again with your selection intact.
- **Audio** supports MP3, WAV and FLAC. **Remove vocals** creates an instrumental MP3. **Transcript** saves a text file. The first use downloads a verified Spleeter (36 MB) or Whisper Tiny (117 MB) model. Processing stays on the phone.
- **Advanced options** includes file naming, format, cut mode, metadata and transfer controls. **Save to** defaults to **Downloads/Kitclip**. Use the system picker to select another writable folder.

A local recording is copied to private temporary storage for editing. For online previews the app can fetch storyboards or a temporary stream of up to 40 MiB. Changing sources or closing the app releases these files. QuickJS and the downloader are bundled. No clipboard read occurs until you paste.

The shared Rust rules in `src/clip.rs` drive link recognition, timestamps and marker constraints on both platforms. The Android SDK provides the activity, text editing, drawing, share intents and file access. Java calls Rust through JNI. There is no WebView. The media processes are packaged in the APK and need no companion app.

## Build on Windows

Use JDK 17, Android SDK platform 36 and build tools 36.0.0, NDK r30, Python 3.12, curl, Rust and the Rust targets `aarch64-linux-android` and `x86_64-linux-android`. Configure `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME` for that shell. The build also recognizes a development NDK under `target/android/android-ndk-r30`. Use Python, Cargo and adb on PATH.

From the repository root, run `python -B android/build.py`. The resulting `target/android/Kitclip-arm64-v8a-dev.apk` targets 64-bit ARM on Android 10 or later. Each APK has just one architecture. Signing uses a disposable development key under the ignored target directory. Never use that identity for distribution.

The build verifies pinned [sherpa-onnx Android tools](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.7), [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12) and [the Android Python, QuickJS and FFmpeg packages](https://github.com/yausername/youtubedl-android/releases/tag/0.18.1). Only the native tools and their runtime files are taken from the Android archives. A first inspection unpacks libraries into app-private storage. Updates require a rebuilt APK.

For a public build, pass `--release-alias` followed by the existing signing certificate alias in the Windows personal certificate store. This mode signs via Windows-MY and cannot be combined with `--test`. Future upgrades must use the same signing identity. The development build has a different signature and cannot be upgraded in place to the public preview.

## App and downloader updates

**Daily Kitclip update checks** is on by default. Turn it off in Settings to check manually. When a compatible release is available, tap **Update** to download the APK. Kitclip verifies its checksum, version, package name and signing identity. Android may ask you to enable **Allow from this source** for Kitclip. Return to Kitclip and confirm the update in Android.

Settings shows the packaged yt-dlp version. **Check for updates** checks the public Kitclip releases on GitHub. **Update and Retry** appears when the downloader fails to read a source. It repeats the failed operation once if no newer app is available. If an update is available, confirm installation in Android, then reopen Kitclip within 30 minutes to retry.

While waiting for an upgrade requested with **Update and Retry**, the app saves the link and clip options in private preferences excluded from backup. It clears the request on reopening, including if the installation was skipped or the retry expired. It only retries after a version increase and checks that the selected format and time range are still available. Release checks send no media links.

Publish stable APKs under the name `Kitclip-Android-<abi>-<versionCode>.apk`, with the numeric version code from the manifest. The app checks the 20 most recent releases for its architecture. Development packages are excluded.

## Test

Run `cargo test --locked --manifest-path android/native/Cargo.toml` for the shared rules. Run the Windows tests separately with `cargo test --release --locked -- --test-threads=1`.

Build `python -B android/build.py --abi x86_64 --test` for an isolated Android SDK emulator named `kitclip36` on port 5582. The test APK includes instrumentation and is debuggable. Keep it on the test emulator. Set `KITCLIP_TOOLS` to the directory with Windows FFmpeg and FFprobe if Kitclip is installed somewhere other than its standard per-user location.

- `python -B android/check.py installer` verifies a local test APK and the Android installer handoff. It stops before granting permission or installing the fixture.
- `python -B android/check.py` installs the test APK and serves generated media over a temporary loopback connection. The test exports the full video, a precise clip and an MP3 through MediaStore, checks tracks and times, exercises the share intent and moves the timeline handles. Test content is removed from the public Downloads collection. Rendered screens and sample exports stay under `target/android`.
- `python -B android/check.py readme` renders the same sample clip as the Windows README in all three themes.
- `python -B android/check.py ui` checks the link, timeline, theme controls and retry button with the generated sample.
- `python -B android/check.py features` verifies local import, playlist expansion and extra audio and video formats.
- `python -B android/check.py tools` downloads the models on first use. Supply a five-second synthetic English voice recording with the words “fox” and “forest” at `target/android/speech.wav` to check transcription and instrumental export.
- `python -B android/check.py youtube` contacts YouTube to test a short section of NASA’s recording of the sounds of Mars. It does not import cookies.

## Current limits

This preview runs in the foreground. Keep the app open until saving finishes. A batch stays in memory while the app is open. Playback and previews depend on the streams and codecs available on the device. The storage needed for a clip depends on the source and temporary conversion files. An export can download more than the requested section.

Tests used an Android emulator. A physical ARM64 phone still needs verification. Some bundled libraries use 4 KB alignment, which may affect phones using 16 KB memory pages.
