"""Puts the game's core and a place into one page that needs nothing else, for a phone or any browser:

    cargo build --release --target wasm32-unknown-unknown
    python3 page/make.py PLACE OUT.html [MB of room a phone is asked for]
"""
import base64, os, sys

here = os.path.dirname(os.path.abspath(__file__))
core = os.path.join(os.environ.get('CARGO_TARGET_DIR', os.path.join(here, '..', 'target')), 'wasm32-unknown-unknown', 'release', 'walk.wasm')


def text(data):
    return base64.b64encode(data).decode()


page = open(os.path.join(here, 'index.html')).read()
for mark in ('@CORE@', '@PLACE@', '@ROOM@'):
    assert page.count(mark) == 1, mark
place = open(sys.argv[1], 'rb').read()
# the place in blocks of three megabytes: the page reads one at a time and lets it go
EACH = 3 << 20
blocks = ''.join(f'<script type="text/plain" class="place" data-bytes="{len(place)}">{text(place[i:i + EACH])}</script>\n' for i in range(0, len(place), EACH))
room = int(float(sys.argv[3]) * 1e6) if len(sys.argv) > 3 else 0
page = page.replace('@CORE@', text(open(core, 'rb').read())).replace('@PLACE@', blocks).replace('@ROOM@', str(room))
open(sys.argv[2], 'w').write(page)
print(f'{len(page) / 1e6:.1f} MB')
