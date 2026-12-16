"""Fetch and verify the pinned Android media tools, one download at a time."""
import hashlib
from pathlib import Path
import subprocess

BUILD = Path(__file__).resolve().parents[1] / 'target' / 'android'
CACHE = BUILD / 'cache'
MAVEN = 'https://repo.maven.apache.org/maven2/io/github/junkfood02/youtubedl-android'
TOOLS = {
    'yt-dlp': ('https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06/yt-dlp',
               '72dc239eb5d7706361f166198753981d5353ef2d44672d0a5034a57ce595b26d'),
    'library.aar': (f'{MAVEN}/library/0.18.1/library-0.18.1.aar',
                    '579b5fb480892b1abc2b218c2089699d52759cc8d7ba256bf876453f0365faef'),
    'ffmpeg.aar': (f'{MAVEN}/ffmpeg/0.18.1/ffmpeg-0.18.1.aar',
                   '0a87ffa6cf912b0fe76c1a99b9107f543ee2f247935fae2c71f0822eb7bc5f49'),
}


def fetch():
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in TOOLS.items():
        dest = CACHE / name
        src = dest if dest.exists() else dest.with_suffix('.partial')
        if not dest.exists():
            subprocess.run(['curl.exe', '-fsSL', '--proto', '=https', '--proto-redir', '=https',
                            '--limit-rate', '5M', '--retry', '2', '--max-time', '300',
                            '-o', str(src), url], check=True)
        with src.open('rb') as fp:
            if hashlib.file_digest(fp, 'sha256').hexdigest() != digest:
                raise RuntimeError(f'Unexpected SHA-256 of {name}')
        if src != dest:
            src.replace(dest)
        print('Verified', name, flush=True)


if __name__ == '__main__':
    fetch()
