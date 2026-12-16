"""Fetch and verify the pinned Android media tools, one download at a time."""
import hashlib
from pathlib import Path
import subprocess

BUILD = Path(__file__).resolve().parents[1] / 'target' / 'android'
CACHE = BUILD / 'cache'
MAVEN = 'https://repo.maven.apache.org/maven2/io/github/junkfood02/youtubedl-android'
YTDLP_VERSION = '2026.12.12'
YTDLP = f'yt-dlp-{YTDLP_VERSION}'
TOOLS = {
    YTDLP: (f'https://github.com/yt-dlp/yt-dlp/releases/download/{YTDLP_VERSION}/yt-dlp',
            '64dc23fcd1838b1c085d20b4e60c63add7d8847f93348f58f28dc91ddf9a07cf'),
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
