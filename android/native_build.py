"""Compile the shared Kitclip rules and their JNI entry points using Android clang."""
import os
from pathlib import Path
import subprocess
import sys
from fetch import BUILD

PROJECT = Path(__file__).resolve().parent
TARGETS = {'arm64-v8a': 'aarch64-linux-android', 'x86_64': 'x86_64-linux-android'}


def native(abi):
    target = TARGETS[abi]
    ndk = Path(os.environ.get('ANDROID_NDK_HOME', BUILD / 'android-ndk-r30'))
    clang = ndk / 'toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe'
    if not clang.is_file():
        raise RuntimeError('Set ANDROID_NDK_HOME to the Android NDK root.')
    env = os.environ.copy()
    env['CARGO_TARGET_' + target.upper().replace('-', '_') + '_LINKER'] = str(clang)
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join([
        '-Clink-arg=--target=' + target + '29', '-Clink-arg=-Wl,-z,max-page-size=16384',
        f'--remap-path-prefix={Path.home()}=/builder',
        f'--remap-path-prefix={PROJECT.parent}=.',
    ])
    subprocess.run(['cargo', 'build', '--release', '--locked', '--jobs', '1',
                    '--manifest-path', str(PROJECT / 'native/Cargo.toml'),
                    '--target-dir', str(BUILD / 'cargo'), '--target', target],
                   env=env, check=True)
    return BUILD / 'cargo' / target / 'release/libkitclip.so'


if __name__ == '__main__':
    for arch in sys.argv[1:]:
        print(native(arch))
