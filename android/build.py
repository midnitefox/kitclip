"""Build one Android architecture with the Android SDK. Release signing is explicit."""
import argparse
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile
import tarfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED

from fetch import BUILD, CACHE, YTDLP, YTDLP_VERSION, fetch
from native_build import PROJECT, TARGETS, native

SDK = Path(os.environ['ANDROID_HOME'])
JAVA = Path(os.environ['JAVA_HOME']) / 'bin'
TOOLS = SDK / 'build-tools' / '36.0.0'
API = SDK / 'platforms/android-36/android.jar'
AAPT = TOOLS / 'aapt2.exe'
JAVA_CMD = [JAVA / 'java.exe', '-Xmx384m', '-XX:ActiveProcessorCount=2']


def run(*cmd, **kwargs):
    subprocess.run([str(a) for a in cmd], check=True, **kwargs)


def assets(folder, abi, native_lib, speech):
    # Use the published executable payloads only. The app owns its UI and engine.
    with ZipFile(folder / 'unsigned.apk', 'a', ZIP_DEFLATED, compresslevel=3) as out:
        out.write(folder / 'classes.dex', 'classes.dex')
        members={'lib/libonnxruntime.so':'libonnxruntime.so',
                 'bin/sherpa-onnx-offline':'libspeech.so',
                 'bin/sherpa-onnx-offline-source-separation':'libseparate.so'}
        with tarfile.open(speech, 'r|bz2') as archive:
            for item in archive:
                rel=item.name.partition('/')[2]
                if item.isfile() and rel in members:
                    with archive.extractfile(item) as src, out.open(f'lib/{abi}/'+members.pop(rel),'w') as dst:
                        shutil.copyfileobj(src,dst)
        if members:
            raise RuntimeError("Missing Android audio tools")
        out.write(native_lib, f'lib/{abi}/libkitclip.so')
        out.write(CACHE / YTDLP, 'assets/yt-dlp')
        out.writestr('assets/engine-version', YTDLP_VERSION)
        out.write(PROJECT / 'NOTICES.md', 'assets/NOTICES.md')
        for license_file in sorted((PROJECT / 'licenses').glob('*.txt')):
            out.write(license_file, 'assets/licenses/' + license_file.name)
        for archive, name in [('library', 'python'), ('ffmpeg', 'ffmpeg')]:
            with ZipFile(CACHE / (archive + '.aar')) as aar:
                for member in aar.namelist():
                    if member.startswith(f'jni/{abi}/lib') and member.endswith('.so'):
                        base = Path(member).name
                        if base.endswith('.zip.so'):
                            nested = folder / (name + '.zip')
                            with aar.open(member) as src, nested.open('wb') as dst:
                                shutil.copyfileobj(src, dst)
                            out.write(nested, 'assets/' + nested.name, ZIP_STORED)
                            with ZipFile(nested) as libs:
                                links = {e.filename: libs.read(e).decode() for e in libs.infolist()
                                         if stat.S_ISLNK(e.external_attr >> 16)}
                            out.writestr('assets/' + name + '.json', json.dumps(links))
                        else:
                            out.writestr(f'lib/{abi}/{base}', aar.read(member))


def resources(tmp, testing):
    res = tmp / 'res'
    shutil.copytree(PROJECT / 'res', res)
    (res / 'drawable').mkdir()
    # Keep the fox paths identical to Windows.
    vector = ET.Element('vector', {'xmlns:android': 'http://schemas.android.com/apk/res/android',
                        'android:width': '48dp', 'android:height': '48dp',
                        'android:viewportWidth': '96', 'android:viewportHeight': '96'})
    for path in ET.parse(PROJECT.parent / 'ui/kitclip.svg').iter('{http://www.w3.org/2000/svg}path'):
        ET.SubElement(vector, 'path', {'android:fillColor': path.get('fill'),
                                      'android:pathData': path.get('d')})
    ET.ElementTree(vector).write(res / 'drawable/fox.xml')
    for theme, palette in [
        ('light', ['3f3f46','e4e4e7','18181b','3f3f46','a1a1aa','09090b']),
        ('mocha', ['b4befe','45475a','8874bd','b4befe','cdd6f4','11111b']),
    ]:
        for part, color in zip(vector, palette, strict=True):
            part.set('android:fillColor', '#' + color)
        ET.ElementTree(vector).write(res / f'drawable/fox_{theme}.xml')
    manifest = (PROJECT / 'AndroidManifest.xml').read_text()
    if testing:
        manifest = manifest.replace('<application ', '<application android:debuggable="true" ')
        manifest = manifest.replace('</manifest>', '<instrumentation android:name=".Smoke" '
                                    'android:targetPackage="io.github.midnitefox.kitclip"/></manifest>')
    (tmp / 'AndroidManifest.xml').write_text(manifest)
    run(AAPT, 'compile', '--dir', res, '-o', tmp / 'resources.zip')
    run(AAPT, 'link', '-I', API, '--manifest', tmp / 'AndroidManifest.xml', '--java', tmp,
        '-o', tmp / 'unsigned.apk', tmp / 'resources.zip')


def compile_app(tmp, testing):
    sources = list((PROJECT / 'src').glob('*.java')) + list(tmp.rglob('R.java'))
    if testing:
        sources += list((PROJECT / 'tests').glob('*.java'))
    classes = tmp / 'classes'
    classes.mkdir()
    run(JAVA / 'javac.exe', '-J-XX:ActiveProcessorCount=2', '-encoding', 'UTF-8',
        '-g:none', '--release', '8', '-classpath', API, '-d', classes, *sources)
    run(JAVA / 'jar.exe', 'cf', tmp / 'classes.jar', '-C', classes, '.')
    run(*JAVA_CMD, '-cp', TOOLS / 'lib/d8.jar', 'com.android.tools.r8.D8', '--release',
        '--min-api', '29', '--thread-count', '1', '--lib', API, '--output', tmp, tmp / 'classes.jar')


def sign(tmp, dest, release_alias):
    if release_alias:
        # Keep the release key in the Windows user's personal certificate store.
        # No keystore or password is copied into the build directory.
        signer = JAVA_CMD + ['-jar', TOOLS / 'lib/apksigner.jar']
        run(*signer, 'sign', '--ks', 'NONE', '--ks-type', 'Windows-MY',
            '--ks-key-alias', release_alias, '--ks-pass', 'pass:', '--v4-signing-enabled', 'false',
            '--out', dest, tmp / 'aligned.apk')
        run(*signer, 'verify', dest)
        return
    # Dedicated local debug identity. Never use this keystore to publish releases.
    debug = BUILD / 'local-debug.jks'
    if not debug.exists():
        run(JAVA / 'keytool.exe', '-genkeypair', '-keystore', debug, '-alias', 'androiddebugkey',
            '-keyalg', 'RSA', '-keysize', '2048', '-validity', '3650', '-dname', 'CN=Android Debug',
            '-storetype', 'PKCS12', input=b'android\nandroid\n')
    signer = JAVA_CMD + ['-jar', TOOLS / 'lib/apksigner.jar']
    run(*signer, 'sign', '--ks', debug, '--ks-pass', 'stdin', '--out', dest, tmp / 'aligned.apk',
        input=b'android\n')
    run(*signer, 'verify', dest)


def build(abi, testing, release_alias=None):
    speech=fetch(abi)
    native_lib = native(abi)
    name = 'Kitclip-' + abi + ('-test' if testing else '-dev') + '.apk'
    if release_alias:
        manifest = ET.parse(PROJECT / 'AndroidManifest.xml').getroot()
        code = int(manifest.attrib['{http://schemas.android.com/apk/res/android}versionCode'])
        name = f'Kitclip-Android-{abi}-{code}.apk'
    dest = BUILD / name
    with tempfile.TemporaryDirectory(dir=BUILD) as work:
        tmp = Path(work)
        resources(tmp, testing)
        compile_app(tmp, testing)
        assets(tmp, abi, native_lib, speech)
        run(TOOLS / 'zipalign.exe', '-P', '16', '4', tmp / 'unsigned.apk', tmp / 'aligned.apk')
        sign(tmp, dest, release_alias)
    print(dest, dest.stat().st_size, 'bytes')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--abi', choices=TARGETS, default='arm64-v8a')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--test', action='store_true')
    mode.add_argument('--release-alias', help='Sign a public APK using this Windows-MY certificate alias')
    args = parser.parse_args()
    if args.release_alias is not None and not args.release_alias.strip():
        parser.error('Release signing requires a certificate alias')
    build(args.abi, args.test, args.release_alias)
