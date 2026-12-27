# Kitclip Android preview 1.2

The APK includes third-party programs and runtime libraries. Their authors retain their copyrights and each component is available under its upstream terms. The included license texts are in [licenses](licenses/).

| Component | Source and notices |
| --- | --- |
| yt-dlp 2026.12.12 | [Release and source](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12), [license](licenses/yt-dlp.txt) and [third-party notices](licenses/yt-dlp-third-party.txt) |
| Android media packages | [youtubedl-android 0.18.1](https://github.com/yausername/youtubedl-android/tree/0.18.1), [GPL v3](licenses/GPL-3.0.txt), [FFmpeg build](https://github.com/yausername/youtubedl-android/blob/0.18.1/BUILD_FFMPEG.md) and [Python build](https://github.com/yausername/youtubedl-android/blob/0.18.1/BUILD_PYTHON.md) |
| FFmpeg and FFprobe 7.1.1 | [Source archive](https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz), [Android package recipes and patches](https://github.com/termux/termux-packages/tree/34b93cf9766/packages/ffmpeg), [FFmpeg licensing](licenses/FFmpeg.txt) and [GPL v3](licenses/GPL-3.0.txt) |
| CPython 3.12.11 | [Source](https://github.com/python/cpython/tree/v3.12.11), [Android package](https://github.com/termux/termux-packages/tree/ff2196aac05/packages/python), [license](licenses/Python.txt) |
| QuickJS 2025-04-26 | [Source archive](https://bellard.org/quickjs/quickjs-2025-04-26.tar.xz), [Android package](https://github.com/termux/termux-packages/tree/a9d151f03db/packages/quickjs), [license](licenses/QuickJS.txt) |
| sherpa-onnx 1.13.7 | [Android native release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/v1.13.7), [license](licenses/sherpa-onnx.txt) |
| ONNX Runtime 1.27.1 | [Source](https://github.com/microsoft/onnxruntime/tree/v1.27.1), [license](licenses/onnxruntime.txt), [third-party notices](licenses/onnxruntime-third-party.txt) |

Whisper Tiny and Spleeter two-stem model files are downloaded separately on first use from the [speech](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models) and [separation](https://github.com/k2-fsa/sherpa-onnx/releases/tag/source-separation-models) releases. SHA-256 pins are in [AudioTools.java](src/AudioTools.java).

Kitclip takes the native programs and runtime files unchanged from the [library](https://repo.maven.apache.org/maven2/io/github/junkfood02/youtubedl-android/library/0.18.1/) and [ffmpeg](https://repo.maven.apache.org/maven2/io/github/junkfood02/youtubedl-android/ffmpeg/0.18.1/) archives. The hashes in [fetch.py](fetch.py) identify the exact inputs. The Android package recipes above identify upstream source versions and patches for reference. [Termux packages](https://github.com/termux/termux-packages/tree/34b93cf9766/packages) also provides sources and build recipes for runtime dependencies.

[Kitclip source and packaging scripts](https://github.com/midnitefox/kitclip/tree/v1.2/android) are available with the release.
