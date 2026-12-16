# Kitclip for Android

[Download the signed ARM64 preview](https://github.com/midnitefox/kitclip/releases/download/v1.1/Kitclip-Android-arm64-v8a-3.apk) · [Third-party notices and sources](NOTICES.md)

Kitclip runs locally on the phone. It accepts shared text or a pasted link, inspects one recording, and saves an MP4 or MP3 through Android's Downloads collection. Use the handles or tap the times to trim. Tap the theme switch or slide its button. The button shows the current mode. The smaller outline at the other end shows the available mode. Use Settings to choose Dark or Catppuccin Mocha for the moon side. The clipboard icon pastes a link. Advanced options lets you name the file and switch between precise and fast cuts for video clips.

The shared Rust rules in `src/clip.rs` drive link recognition, timestamps and marker constraints on both platforms. The Android SDK provides the activity, text editing, drawing, share intents and file access. Java calls Rust through JNI. There is no WebView. The media processes are packaged in the APK and need no companion app.

## Build on Windows

Use JDK 17, Android SDK platform 36 and build tools 36.0.0, NDK r30, Python 3.12, curl, Rust and the Rust targets `aarch64-linux-android` and `x86_64-linux-android`. Configure `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME` for that shell. The build also recognizes a development NDK under `target/android/android-ndk-r30`. Use Python, Cargo and adb on PATH.

From the repository root, run `python -B android/build.py`. The resulting `target/android/Kitclip-arm64-v8a-dev.apk` targets 64-bit ARM on Android 10 or later. Each APK has just one architecture. Signing uses a disposable development key under the ignored target directory. Never use that identity for distribution.

The build verifies pinned downloads of [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12) and [the Android Python, QuickJS and FFmpeg packages](https://github.com/yausername/youtubedl-android/releases/tag/0.18.1). Only the native tools and their runtime files are taken from the Android archives. A first inspection unpacks libraries into app-private storage. Updates require a rebuilt APK.

For a public build, pass `--release-alias` followed by the existing signing certificate alias in the Windows personal certificate store. This mode signs via Windows-MY and cannot be combined with `--test`. Future upgrades must use the same signing identity. The development build has a different signature and cannot be upgraded in place to the public preview.

## Downloader updates

Settings shows the packaged yt-dlp version. **Check for updates** checks the public Kitclip releases on GitHub. **Update and Retry** appears when the downloader fails to read a source. It repeats the failed operation once if no newer app is available. If there is a release, Kitclip opens the official release page. Install the signed APK and reopen the app within 30 minutes. Android handles installation and checks the signing identity.

While waiting for an upgrade requested with **Update and Retry**, the app saves the link and clip options in private preferences excluded from backup. It clears the request on reopening, including if the installation was skipped or the retry expired. It only retries after a version increase and checks that the selected format and time range are still available. Release checks send no media links.

Publish stable APKs under the name `Kitclip-Android-<abi>-<versionCode>.apk`, with the numeric version code from the manifest. The app checks the 20 most recent releases for its architecture. Development packages are excluded.

## Test

Run `cargo test --locked --manifest-path android/native/Cargo.toml` for the shared rules. Run the Windows tests separately with `cargo test --release --locked -- --test-threads=1`.

Build `python -B android/build.py --abi x86_64 --test` for an isolated Android SDK emulator named `kitclip36` on port 5582. The test APK includes instrumentation and is debuggable. Keep it on the test emulator. Set `KITCLIP_TOOLS` to the directory with Windows FFmpeg and FFprobe if Kitclip is installed somewhere other than its standard per-user location.

- `python -B android/check.py` installs the test APK and serves generated media over a temporary loopback connection. The test exports the full video, a precise clip and an MP3 through MediaStore, checks tracks and times, exercises the share intent and moves the timeline handles. Test content is removed from the public Downloads collection. Rendered screens and sample exports stay under `target/android`.
- `python -B android/check.py readme` renders the same sample clip as the Windows README in all three themes.
- `python -B android/check.py ui` checks the link, timeline, theme controls and retry button with the generated sample.
- `python -B android/check.py youtube` contacts YouTube to test a short section of the Blender Foundation film Big Buck Bunny. It does not import cookies.

## Current limits

This preview runs in the foreground. Keep the app open until saving finishes. In-app playback, notifications, persistent background transfers, custom output folders and the full Windows advanced panel are pending. The storage needed for a clip depends on the source and temporary conversion files. An export can download more than the requested section.

Tests used an Android emulator. A physical ARM64 phone still needs verification. Some bundled libraries use 4 KB alignment, which may affect phones using 16 KB memory pages.
