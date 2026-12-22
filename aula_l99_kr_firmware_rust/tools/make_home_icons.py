"""홈 버튼의 선 그림(res/modern/home.png)을 만든다. 농도만 담은 44×44 그림 11개이고 색은 프로그램이 입힌다.

사용: python make_home_icons.py <stock-screen.zip> <home.png>
메뉴의 선 그림은 원본 화면의 흰 픽셀에서 뽑고, 마지막의 바로가기는 새로 그린다.
"""
import struct, sys
from pathlib import Path
from PIL import Image, ImageDraw
sys.path.insert(0, str(Path(__file__).parent)); from stock import prepared

SIZE, S = 44, 4
data = prepared(sys.argv[1]); table, = struct.unpack_from('<I', data, 0x30)
at, w, h, _ = struct.unpack_from('<IHHI', data, table)
menu = Image.new('RGBA', (w, h))
menu.putdata([((v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17, (v >> 12) * 17) for v in struct.unpack_from(f'<{w * h}H', data, at)])


def mask(tile):
    """단색 바탕 위 흰 그림의 농도."""
    base = tile.getpixel((tile.width // 2, 3))[:3]; span = sum(255 - c for c in base)
    im = Image.new('L', tile.size)
    im.putdata([0 if p[3] < 200 else max(0, min(255, round(255 * sum(a - b for a, b in zip(p, base)) / span))) for p in tile.get_flattened_data()])
    im = im.point(lambda v: 0 if v < 24 else v); return im.crop(im.getbbox())


grid = Image.new('L', (SIZE * S, SIZE * S)); d = ImageDraw.Draw(grid)
for y in range(3):
    for x in range(3): d.rounded_rectangle([v * S for v in (x * 15 + 2, y * 15 + 2, x * 15 + 12, y * 15 + 12)], radius=3 * S, outline=255, width=10)
strip = Image.new('L', (SIZE * 11, SIZE))
for i, art in enumerate([mask(menu.crop((5 + 74 * (i % 4), 100 * (i // 4), 55 + 74 * (i % 4), 100 * (i // 4) + 50))) for i in range(10)] + [grid]):
    k = SIZE / max(art.size); art = art.resize((max(1, round(art.width * k)), max(1, round(art.height * k))), Image.LANCZOS)
    strip.paste(art, (SIZE * i + (SIZE - art.width) // 2, (SIZE - art.height) // 2))
strip.save(sys.argv[2], optimize=True)
