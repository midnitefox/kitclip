"""Run on the isolated Kitclip test emulator. No physical device is selected."""
import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
from threading import Thread

from fetch import BUILD

APP = 'io.github.midnitefox.kitclip'
BIN = Path(os.environ.get('KITCLIP_TOOLS', Path(os.environ['LOCALAPPDATA'])/'Programs/Kitclip/bin'))
VIDEO = BUILD / 'fixture-levels.mp4'
PORT = 'tcp:8769'
ADB = ['adb', '-s', 'emulator-5582']


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == '/playlist':
            data=('<rss version="2.0"><channel><title>Patterns</title>'+''.join(
                f'<item><title>Clip {i}</title><enclosure url="http://127.0.0.1:8769/fixture.mp4?id={i}" type="video/mp4" length="{VIDEO.stat().st_size}"/></item>'
                for i in [1,2])+'</channel></rss>').encode()
            self.send_response(200)
            self.send_header('Content-Type','application/rss+xml')
            self.send_header('Content-Length',str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return
        if self.path.split('?')[0] != '/fixture.mp4':
            self.send_error(404)
            return
        size = VIDEO.stat().st_size
        header = re.fullmatch(r'bytes=(\d+)-(\d*)', self.headers.get('Range', ''))
        begin, end = (int(header[1]), min(size-1, int(header[2] or size-1))) if header else (0, size-1)
        if begin > end:
            self.send_error(416)
            return
        self.send_response(206 if header else 200)
        self.send_header('Content-Type', 'video/mp4')
        self.send_header('Accept-Ranges', 'bytes')
        self.send_header('Content-Length', str(end-begin+1))
        if header:
            self.send_header('Content-Range', f'bytes {begin}-{end}/{size}')
        self.end_headers()
        with VIDEO.open('rb') as src:
            src.seek(begin)
            remaining = end-begin+1
            while remaining:
                block = src.read(min(remaining, 65536))
                if not block:
                    return
                try:
                    self.wfile.write(block)
                except (ConnectionResetError, BrokenPipeError, ConnectionAbortedError):
                    return
                remaining -= len(block)

    def do_HEAD(self):
        self.send_response(200)
        self.send_header('Content-Type', 'video/mp4')
        self.send_header('Content-Length', str(VIDEO.stat().st_size))
        self.end_headers()


def pull(name):
    path = BUILD / name
    with path.open('wb') as out:
        subprocess.run(ADB+['exec-out','run-as',APP,'cat','files/'+name],stdout=out,check=True)
    return path


def stage_fixture(path, name):
    data=path.read_bytes()
    subprocess.run(ADB+['shell','-T',f"run-as {APP} sh -c 'mkdir -p files && base64 -d > files/{name}'"],
                   input=base64.b64encode(data)+b'\n',check=True)
    actual=subprocess.check_output(ADB+['shell','run-as',APP,'sha256sum','files/'+name]).split()[0]
    if actual.decode()!=hashlib.sha256(data).hexdigest():
        raise RuntimeError('Emulator fixture changed during transfer')


def installer_fixture():
    """A tiny, code-free newer package, signed only by the emulator's test key."""
    import tempfile
    import xml.etree.ElementTree as ET
    import build
    with tempfile.TemporaryDirectory(dir=BUILD) as folder:
        tmp=Path(folder)
        manifest=ET.parse(build.PROJECT/'AndroidManifest.xml').getroot()
        code=int(manifest.attrib['{http://schemas.android.com/apk/res/android}versionCode'])
        (tmp/'AndroidManifest.xml').write_text(f'''<manifest xmlns:android="http://schemas.android.com/apk/res/android"
            package="{APP}" android:versionCode="{code+1}">
            <uses-sdk android:minSdkVersion="29" android:targetSdkVersion="36"/>
            <application android:hasCode="false" android:label="Kitclip test"/>
        </manifest>''')
        build.run(build.AAPT,'link','-I',build.API,'--manifest',tmp/'AndroidManifest.xml','-o',tmp/'aligned.apk')
        build.sign(tmp,tmp/'fixture.apk',None)
        stage_fixture(tmp/'fixture.apk','installer-fixture.apk')


def check(scenario):
    if subprocess.check_output(ADB+['emu','avd','name']).splitlines()[0] != b'kitclip36':
        raise RuntimeError('Select the isolated kitclip36 emulator on port 5582.')
    if not VIDEO.exists():
        subprocess.run([BIN/'ffmpeg.exe','-v','error','-filter_threads','1',
                        '-f','lavfi','-i','testsrc2=size=320x180:rate=25','-f','lavfi','-i',
                        'sine=frequency=523:sample_rate=44100','-t','21','-threads','1',
                        '-af',"volume='0.03+5*abs(sin(2.1*t)*sin(5.6*t)*cos(49.1*t))':eval=frame",
                        '-c:v','libx264','-preset','veryfast','-c:a','aac','-movflags','+faststart',VIDEO],check=True)
    apk=BUILD/'Kitclip-x86_64-test.apk'
    if not apk.exists():
        raise RuntimeError('Build the x86_64 --test APK first.')
    subprocess.run(ADB+['install','--no-incremental','-r',apk],check=True,timeout=90)
    if scenario=='installer':
        installer_fixture()
    if scenario=='readme':
        stage_fixture(BUILD.parent/'sample.png','demo.png')
    if scenario=='tools':
        speech=BUILD/'speech.wav'
        if not speech.is_file():
            raise RuntimeError('Provide the synthetic speech fixture described in android/README.md')
        stage_fixture(speech,'speech.wav')
    with ThreadingHTTPServer(('127.0.0.1',8769),Fixture) as server:
        Thread(target=server.serve_forever,daemon=True).start()
        subprocess.run(ADB+['reverse',PORT,PORT],check=True)
        try:
            result=subprocess.check_output(ADB+['shell','am','instrument','-w','-e','scenario',scenario,
                                                APP+'/.Smoke'],timeout=600 if scenario=='tools' else 300).decode(errors='replace')
            print(result[:800])
            if 'INSTRUMENTATION_CODE: -1' not in result:
                raise RuntimeError('Android self-test failed')
        finally:
            subprocess.run(ADB+['reverse','--remove',PORT],check=True)
            server.shutdown()
    if scenario in ('full','ui','readme'):
        for name in ('Dark','Light','Mocha'):
            pull(name+'.png')
    if scenario=='full':
        for name,seconds in [('full.mp4',21),('clip.mp4',15),('audio.mp3',15)]:
            data=json.loads(subprocess.check_output([BIN/'ffprobe.exe','-v','error','-show_entries',
                             'stream=codec_name,codec_type,start_time,duration:format=duration','-of','json',pull(name)]))
            length=float(data['format']['duration'])
            streams=data['streams']
            types=sorted(s['codec_type'] for s in streams)
            print(name,length,types)
            if abs(length-seconds)>.15 or types!=(['audio'] if name.endswith('mp3') else ['audio','video']):
                raise RuntimeError('Unexpected duration or tracks')
            if len(streams)==2 and abs(float(streams[0]['start_time'])-float(streams[1]['start_time']))>.10:
                raise RuntimeError('Audio and video timestamps diverged')


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('scenario',nargs='?',choices=['full','ui','youtube','readme','features','tools','installer'],default='full')
    check(parser.parse_args().scenario)
