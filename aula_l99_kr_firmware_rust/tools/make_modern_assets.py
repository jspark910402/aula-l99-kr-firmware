"""홈 메뉴와 바로가기 화면의 그림을 만든다. make_theme.py가 불러 쓴다.

사용: python make_modern_assets.py <stock-screen.zip> <NotoSansKR-VF.ttf> <출력 폴더>
메뉴의 선 그림은 원본 화면의 흰 픽셀에서 뽑고, 글자는 Noto Sans KR(OFL 1.1)로 그린다.
"""
import struct, sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
sys.path.insert(0, str(Path(__file__).parent)); from stock import prepared

data = prepared(sys.argv[1]); FONT = sys.argv[2]; OUT = sys.argv[3]
S = 4                                   # 초과 표본 배율
PANEL = (0, 0, 0, 255)               # 모두 17의 배수: ARGB4444에서 색이 그대로 유지된다
CARD, GLASS = (34, 34, 34, 255), (34, 34, 34, 221)
YELLOW, CYAN, MUTED, WHITE = (255, 204, 68), (68, 221, 221), (153, 153, 153), (255, 255, 255)
# make_theme.py가 색의 역할을 뽑을 때 쓴다(make_menu_patch.py와 같은 순서).
PASS = globals().get('PASS', 0); BLACK = (0, 0, 0); UNIT = ((255, 0, 0), (0, 255, 0), (0, 0, 255))
if PASS:
    YELLOW, card, _ = UNIT if PASS == 1 else (BLACK,) * 3
    _, _, back = UNIT if PASS == 2 else (BLACK,) * 3
    CARD, GLASS, PANEL = card + (255,), card + (221,), back + (255,)
    if PASS < 3: CYAN = MUTED = WHITE = BLACK


def icon(i, bank=0):
    table, n = struct.unpack_from('<II', data, 0x30)
    at, w, h, _ = struct.unpack_from('<IHHI', data, table + (bank * n + i) * 12)
    im = Image.new('RGBA', (w, h))
    im.putdata([((v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17, (v >> 12) * 17)
                for v in struct.unpack_from('<%dH' % (w * h), data, at)])
    return im


def rounded(w, h, r, fill):
    im = Image.new('RGBA', (w * S, h * S), fill[:3] + (0,)); d = ImageDraw.Draw(im)
    d.rounded_rectangle((0, 0, w * S - 1, h * S - 1), radius=r * S, fill=fill)
    return im.resize((w, h), Image.LANCZOS)


def glyph(tile, color):
    """단색 바탕 위 흰 그림의 농도를 알파로 바꾼다."""
    base = tile.getpixel((tile.width // 2, 3))[:3]
    span = sum(255 - c for c in base)
    mask = Image.new('L', tile.size)
    mask.putdata([0 if p[3] < 200 else max(0, min(255, round(255 * sum(a - b for a, b in zip(p, base)) / span)))
                  for p in tile.get_flattened_data()])
    mask = mask.point(lambda v: 0 if v < 24 else v)
    im = Image.new('RGBA', tile.size, color + (0,)); im.putalpha(mask)
    return im.crop(mask.getbbox())


def fit(im, size):
    k = size / max(im.size)
    return im.resize((max(1, round(im.width * k)), max(1, round(im.height * k))), Image.LANCZOS)


def text(im, center, s, size, weight=500, color=WHITE, left=None):
    font = ImageFont.truetype(FONT, size); font.set_variation_by_axes([weight])
    d = ImageDraw.Draw(im); w = d.textlength(s, font=font)
    x = left if left is not None else center[0] - w / 2
    layer = Image.new('RGBA', im.size, color + (0,))
    ImageDraw.Draw(layer).text((round(x), center[1]), s, font=font, fill=color + (255,), anchor='lm')
    im.alpha_composite(layer)


def center(im, g, x, y): im.alpha_composite(g, (round(x - g.width / 2), round(y - g.height / 2)))


# ── 홈 메뉴 ─────────────────────────────────────────────
KO = ['설정', '화면', '조명', '애니메이션', '음악', '실시간', '사진', '숫자패드', '계산기', '터치패드']
EN = ['Setting', 'Screen', 'Light', 'Anim', 'Music', 'Data', 'Photo', 'Numpad', 'Calc', 'Touch']
source = icon(0)
glyphs = [fit(glyph(source.crop((5 + 74 * (i % 4), 100 * (i // 4), 55 + 74 * (i % 4), 100 * (i // 4) + 50)), YELLOW), 30)
          for i in range(10)]


def menu_card(g, label):
    im = rounded(60, 69, 16, GLASS); center(im, g, 30, 26); text(im, (30, 55), label, 11); return im


for name, bank, labels in (('home_en', 0, EN), ('home_ko', 1, KO)):
    im = Image.new('RGBA', icon(0, bank).size)
    for i, label in enumerate(labels):
        im.paste(menu_card(glyphs[i], label), (74 * (i % 4), 100 * (i // 4)))
    im.save(f'{OUT}/{name}.png')

grid = Image.new('RGBA', (30 * S, 30 * S), YELLOW + (0,)); d = ImageDraw.Draw(grid)
for y in (0, 1, 2):
    for x in (0, 1, 2):
        d.rounded_rectangle((x * 41 + 5, y * 41 + 5, x * 41 + 32, y * 41 + 32), radius=7, outline=YELLOW + (255,), width=7)
menu_card(grid.resize((30, 30), Image.LANCZOS), '바로가기').save(f'{OUT}/entry.png')

bar = icon(560); im = Image.new('RGBA', bar.size)
for cx in (38, 108, 178, 248):
    g = glyph(bar.crop((cx - 18, 15, cx + 18, 51)), YELLOW)
    card = rounded(52, 50, 16, GLASS); center(card, fit(g, 27), 26, 25)
    im.paste(card, (cx - 26, 8))
im.save(f'{OUT}/volume.png')

# ── 바로가기 페이지 ─────────────────────────────────────
panel = Image.new('RGBA', (320, 480), PANEL)
arrow = Image.new('RGBA', (10 * S, 16 * S), WHITE + (0,))
ImageDraw.Draw(arrow).line((8 * S, 2 * S, 2 * S, 8 * S, 8 * S, 14 * S), fill=WHITE + (255,), width=7, joint='curve')
panel.alpha_composite(arrow.resize((10, 16), Image.LANCZOS), (12, 48))
text(panel, (0, 56), '홈', 15, left=27); text(panel, (160, 56), '바로가기', 17, 700)
panel.save(f'{OUT}/panel.png')
rounded(92, 90, 18, CARD).save(f'{OUT}/card.png')


def line_icon(name, color, draw):
    im = Image.new('RGBA', (44 * S, 44 * S), color + (0,)); draw(ImageDraw.Draw(im), color + (255,))
    im.resize((44, 44), Image.LANCZOS).save(f'{OUT}/{name}.png')


def box(*v): return tuple(x * S for x in v)
def plus(d, c): d.line(box(22, 11, 22, 33), fill=c, width=9); d.line(box(11, 22, 33, 22), fill=c, width=9)
def globe(d, c):
    d.ellipse(box(6, 6, 38, 38), outline=c, width=9); d.ellipse(box(15, 6, 29, 38), outline=c, width=8)
    d.line(box(7, 22, 37, 22), fill=c, width=8)
def file(d, c):
    d.line([(x * S, y * S) for x, y in ((26, 5), (10, 5), (10, 39), (34, 39), (34, 13), (26, 5), (26, 13), (34, 13))], fill=c, width=9, joint='curve')
    for y in (21, 27, 33): d.line(box(16, y, 28, y), fill=c, width=7)
line_icon('plus', MUTED, plus); line_icon('web', CYAN, globe); line_icon('file', YELLOW, file)
