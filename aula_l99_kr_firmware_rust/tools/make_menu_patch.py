"""설정·조명 등 하위 메뉴의 새 그림(res/modern/menu.zip)을 만든다. 프로그램 빌드에는 필요 없다.

사용: python make_menu_patch.py <stock-screen.zip> <NotoSansKR-VF.ttf> <menu.zip> [결과 화면 파일]
터치 영역은 바꾸지 않는다. 그림은 원래 저장 공간 안에서 바꾸고, 모자라면 화면 파일의
0으로 비어 있는 곳을 쓴다. 아이콘 전용 영역은 쓰지 않는다. 결과는 (주소, 길이, 원래 내용의 CRC32, 새 내용)의 목록이다.
"""
import struct, sys, zipfile, zlib
from math import cos, pi, sin
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
sys.path.insert(0, str(Path(__file__).parent)); from stock import prepared

original = prepared(sys.argv[1]); FONT = sys.argv[2]
EXTRA, EXTRA_END = 0xA4A000, 0xA80000        # modern.rs의 바로가기 배경 뒤, 전용 영역 앞의 빈 공간
PLAIN = 0xA7F000                              # 여기부터는 테마의 단색 배경(modern.rs의 PLAIN_AT) 자리로 비워 둔다
assert not any(original[EXTRA:EXTRA_END])
data = bytearray(original); U = struct.unpack_from
S = 4
# src/theme.rs의 기본 테마와 같은 색. 모두 17의 배수라 ARGB4444에서 그대로 유지된다.
PANEL, CARD, EDGE, DIM = (17, 17, 17), (34, 34, 34), (102, 102, 102), (51, 51, 51)
YELLOW, CYAN, GREEN, WHITE = (255, 204, 68), (68, 221, 221), (85, 221, 136), (255, 255, 255)
MUTED, DARK, BACK = (153, 153, 153), (17, 17, 17), (0, 0, 0)
# make_theme.py가 색의 역할을 뽑을 때 쓴다. 1·2는 역할마다 빨강·초록·파랑 하나씩, 3은 역할이 없는 색만 남긴다.
PASS = globals().get('PASS', 0); BLACK = (0, 0, 0); UNIT = ((255, 0, 0), (0, 255, 0), (0, 0, 255))
if PASS:
    YELLOW, CARD, EDGE = UNIT if PASS == 1 else (BLACK,) * 3
    DIM, PANEL, BACK = UNIT if PASS == 2 else (BLACK,) * 3
    if PASS < 3: CYAN = GREEN = WHITE = MUTED = DARK = BLACK
def plain(im): return tint(im, BLACK) if PASS in (1, 2) else im     # 테마와 상관없는 그림
TABLE, COUNT = U('<II', data, 0x30); BACKGROUNDS = U('<I', data, 0x20)[0]


# ── 원본 읽기와 그리기 ──────────────────────────────────
def raw565(v): return (v >> 11) * 255 // 31, (v >> 5 & 63) * 255 // 63, (v & 31) * 255 // 31, 255


def decode(at, w, h, kind):
    im = Image.new('RGBA', (w, h)); kind >>= 24
    if kind == 2:
        px = [((v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17, (v >> 12) * 17) for v in U('<%dH' % (w * h), original, at)]
    elif kind < 2:
        px = [raw565(v) for v in U('<%dH' % (w * h), original, at)]
    else:
        blocks = original[at + 6]; p = at + 12; heads = []; px = []
        for _ in range(blocks):
            heads.append((int.from_bytes(original[p:p + 3], 'little'), original[p + 3], [raw565(v) for v in U('<256H', original, p + 4)])); p += 516
        for size, mode, palette in heads:
            c = original[p:p + size]; p += size
            if mode: [px.extend([palette[c[j + 1]]] * (c[j] + 1)) for j in range(0, size - 1, 2)]
            else: px.extend(palette[i] for i in c)
    im.putdata(px); return im


def row(i, bank): return TABLE + (bank * COUNT + i) * 12
def icon(i, bank=0): return decode(*U('<IHHI', original, row(i, bank)))
def background(i): return decode(*U('<IHHI', original, BACKGROUNDS + i * 12))
def blank(w, h, color=(0, 0, 0, 0)): return Image.new('RGBA', (w, h), color)


def shape(im, box, r, fill, edge=None, width=1.2):
    """부드러운 둥근 사각형. box는 (x, y, 너비, 높이)."""
    x, y, w, h = box; layer = Image.new('RGBA', (w * S, h * S), (edge or fill)[:3] + (0,))
    ImageDraw.Draw(layer).rounded_rectangle((0, 0, w * S - 1, h * S - 1), r * S, fill=fill, outline=edge, width=round(width * S))
    im.alpha_composite(layer.resize((w, h), Image.LANCZOS), (x, y))


def font(size, weight):
    f = ImageFont.truetype(FONT, size); f.set_variation_by_axes([weight]); return f


def measure(s, size, weight=500): return round(font(size, weight).getlength(s)) + 2


def write(im, x, y, s, size, weight=500, color=WHITE, anchor='lm'):
    layer = Image.new('RGBA', im.size, color + (0,))
    ImageDraw.Draw(layer).text((x, y), s, font=font(size, weight), fill=color + (255,), anchor=anchor); im.alpha_composite(layer)


def glyph(tile, color):
    """단색 바탕 위 흰 그림의 농도를 알파로 바꾼다."""
    solid = [p[:3] for p in tile.get_flattened_data() if p[3] > 200]; base = max(set(solid), key=solid.count); span = max(1, sum(255 - c for c in base)); mask = Image.new('L', tile.size)
    mask.putdata([0 if p[3] < 200 else max(0, min(255, round(255 * sum(a - b for a, b in zip(p, base)) / span))) for p in tile.get_flattened_data()])
    mask = mask.point(lambda v: 0 if v < 24 else v)
    im = Image.new('RGBA', tile.size, color + (0,)); im.putalpha(mask); return im.crop(mask.getbbox())


def tint(im, color): out = Image.new('RGBA', im.size, color + (0,)); out.putalpha(im.getchannel('A')); return out
def scaled(im, size): k = size / max(im.size); return im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)
def center(im, g, x, y): im.alpha_composite(g, (round(x - g.width / 2), round(y - g.height / 2)))


def tick(im, x, y, size):
    """켜진 선택 표시."""
    shape(im, (x, y, size, size), size * .5, YELLOW)
    layer = Image.new('RGBA', (size * S, size * S), DARK + (0,)); k = size * S
    ImageDraw.Draw(layer).line([(k * .24, k * .52), (k * .43, k * .70), (k * .77, k * .32)], fill=DARK + (255,), width=round(k * .11), joint='curve')
    im.alpha_composite(layer.resize((size, size), Image.LANCZOS), (x, y))


def hollow(im, x, y, size): shape(im, (x, y, size, size), size * .5, PANEL, EDGE, 1.5)


# ── 화면 파일에 넣기 ────────────────────────────────────
pending = {}
def argb(im):
    # 투명한 곳의 색은 보이지 않으므로 0으로 두어 압축이 잘 되게 한다.
    p = [tuple((v + 8) // 17 for v in q) for q in im.get_flattened_data()]
    return struct.pack('<%dH' % len(p), *((a << 12 | r << 8 | g << 4 | b) if a else 0 for r, g, b, a in p))
def rgb(im): return [round(r * 31 / 255) << 11 | round(g * 63 / 255) << 5 | round(b * 31 / 255) for r, g, b, _ in im.get_flattened_data()]


def offset(i, bank): return U('<I', original, row(i, bank))[0]
def put_icon(i, bank, im): pending[i, bank] = im
def both(i, en, ko=None):
    put_icon(i, 0, en)
    if ko or offset(i, 0) != offset(i, 1): put_icon(i, 1, ko or en)


def span(at_row):
    """실제로 쓰는 구간. 쓰이지 않는 항목은 크기 값이 틀릴 수 있어 압축하지 않은 그림은 가로×세로로 센다."""
    at, w, h, size = U('<IHHI', original, at_row); kind = size >> 24
    return at, at + (size & 0xFFFFFF if kind == 3 or not size & 0xFFFFFF else w * h * 2)


def valid(r): _, w, h, size = U('<IHHI', original, r); return w <= 320 and h <= 480 and size >> 24 in (0, 1, 2, 3)   # 빈 번호에는 쓰레기 값이 있다.


def store():
    """바뀌는 그림들의 원래 공간과 빈 공간을 모아 새 그림을 큰 것부터 넣는다."""
    entries = [row(i, bank) for bank in (0, 1) for i in range(COUNT)] + [BACKGROUNDS + n * 12 for n in range(30)]
    owners = {}
    for r in entries:
        a, b = span(r)
        if b > a: owners.setdefault(a, []).append(r)
    new = {row(*r) for r in NEW}; want = {}
    for r, im in pending.items(): want[row(*r)] = (im.size, 2, argb(im))
    for r, im in packs.items(): want[r] = (im.size, 3, packed(im))
    old = [span(r) for r in want if r not in new]; changed = {a for a, _ in old}; free = [[EXTRA, PLAIN]] + [list(v) for v in set(old)]
    kept = [span(r) for at, group in owners.items() if at not in changed for r in group if valid(r)]
    assert not any(a < d and c < b for a, b in free for c, d in kept), '다른 그림과 겹침'
    merged = []
    for a, b in sorted(free):
        if merged and a <= merged[-1][1] + 3: merged[-1][1] = max(b, merged[-1][1])
        else: merged.append([a + 3 & ~3, b])
    total = sum(b - a for a, b in merged); need = sum(len(b) for b in {v[2] for v in want.values()}); print(f'필요 {need:,} / 공간 {total:,}')
    stored = {}; where = {}
    for r, (size, kind, body) in sorted(want.items(), key=lambda v: (-len(v[1][2]), v[0])):
        if (size, body) not in stored:
            hole = min((h for h in merged if h[1] - h[0] >= len(body)), key=lambda h: h[1] - h[0], default=None)
            assert hole, ('빈 공간 부족', hex(r), len(body), merged)
            data[hole[0]:hole[0] + len(body)] = body; stored[size, body] = hole[0]; hole[0] += len(body) + 3 & ~3
        where[r] = struct.pack('<IHHI', stored[size, body], *size, len(body) | kind << 24)
    for at in changed:      # 같은 그림을 가리키던 다른 번호도 새 그림을 따라간다.
        first = next(where[r] for r in owners[at] if r in where and r not in new)
        for r in owners[at]: where.setdefault(r, first)
    for r, entry in where.items(): data[r:r + 12] = entry
    placed.update({r: U('<IHHI', where[r]) for r in want})
    return sum(max(0, b - a) for a, b in merged)
placed = {}
NEW = {(88, 0), (88, 1)}


def packed(im):
    flat = Image.new('RGBA', im.size, BACK + (255,)); flat.alpha_composite(im); values = rgb(flat); colors = sorted(set(values))
    if len(colors) > 256:
        q = flat.convert('RGB').quantize(256, dither=Image.Dither.NONE); pal = q.getpalette()[:768]
        lookup = [round(pal[j] * 31 / 255) << 11 | round(pal[j + 1] * 63 / 255) << 5 | round(pal[j + 2] * 31 / 255) for j in range(0, len(pal), 3)]
        values = [lookup[v] for v in q.get_flattened_data()]; colors = sorted(set(values))
    index = {c: n for n, c in enumerate(colors)}; runs = bytearray(); j = 0
    while j < len(values):
        k = j
        while k < len(values) and k - j < 256 and values[k] == values[j]: k += 1
        runs += bytes((k - j - 1, index[values[j]])); j = k
    colors += [0] * (256 - len(colors)); body = bytes(runs)
    return b'LT' + struct.pack('<HHBBI', *im.size, 1, 3, 528 + len(body)) + len(body).to_bytes(3, 'little') + b'\1' + struct.pack('<256H', *colors) + body


packs = {}
def put_packed(at_row, im):
    at, w, h, kind = U('<IHHI', original, at_row)
    assert kind >> 24 == 3 and im.size == (w, h) and U('<I', original, at + 8)[0] + 1 & ~1 == kind & 0xFFFFFF, hex(at_row)
    packs[at_row] = im


def put_background(i, im): put_packed(BACKGROUNDS + i * 12, im)
popups = {}
def put_popup(i, im):
    at, w, h, kind = U('<IHHI', original, BACKGROUNDS + i * 12); assert kind >> 24 == 1 and im.size == (w, h)
    flat = blank(w, h, BACK + (255,)); flat.alpha_composite(im); popups[at] = flat; data[at:at + w * h * 2] = struct.pack('<%dH' % (w * h), *rgb(flat))


def widgets(page, first, kind=3):
    """그림 번호가 first인 요소의 x 좌표 주소."""
    at, size, _, _ = U('<IHIH', original, 0x21DD0 + page * 12); end = at + size; found = []
    while at < end:
        t, _, n = U('<HHB', original, at)
        if t == kind and (kind != 3 or U('<H', original, at + 11)[0] == first): found.append(at + 7)
        at += 5 + (n & 127)
    return found
def move(page, first, *places, kind=3):
    found = widgets(page, first, kind); assert len(found) == len(places), (page, first, len(found))
    for at, (x, y) in zip(found, places): struct.pack_into('<HH', data, at, x, y)
def places(page, first): return [U('<HH', original, at) for at in widgets(page, first)]


# ── 공통: 제목과 뒤로가기 ───────────────────────────────
def label(i, en, ko, size=14, weight=500, color=WHITE, align='l', h=None):
    w = max(measure(en, size, weight), measure(ko, size, weight)); h = h or round(size * 1.25); out = []
    for s in (en, ko):
        im = blank(w, h); write(im, 1 if align == 'l' else w / 2, h / 2, s, size, weight, color, 'lm' if align == 'l' else 'mm'); out.append(im)
    both(i, *out); return w, h


TITLES = {4: (567, 'Settings', '설정'), 5: (66, 'Connection', '연결 방식'), 8: (88, 'System', '운영체제'), 9: (91, 'Polling rate', '폴링레이트'),
          10: (107, 'Debounce', '디바운스 시간'), 11: (96, 'Date & Time', '날짜 및 시간'), 12: (97, 'Focus timer', '집중 타이머'), 13: (101, 'Sound', '소리 및 터치'),
          14: (104, 'Language', '언어 선택'), 15: (566, 'About', '기기 정보'), 16: (568, 'Screen', '화면 꾸미기'), 17: (120, 'Lighting', '조명 설정'),
          18: (206, 'Music', '음악 재생'), 19: (254, 'Live data', '실시간 정보'), 21: (318, 'Numpad', '숫자 키패드'), 22: (353, 'Calculator', '계산기'), 23: (354, 'Touchpad', '터치패드')}
# 원래 연결 방식 화면의 제목을 같이 쓰던 운영체제 화면에 쓰이지 않는 88번을 준다.
struct.pack_into('<H', data, widgets(8, 66)[0] + 4, 88)
for page, (i, en, ko) in TITLES.items():
    w, h = label(i, en, ko, 16, 700, align='c', h=19)
    move(page, 66 if page == 8 else i, (160 - w // 2, 47))


def back(w, s, size):
    im = blank(w, 50); arrow = Image.new('RGBA', (10 * S, 16 * S), WHITE + (0,))
    ImageDraw.Draw(arrow).line((8 * S, 2 * S, 2 * S, 8 * S, 8 * S, 14 * S), fill=WHITE + (255,), width=7, joint='curve')
    im.alpha_composite(arrow.resize((10, 16), Image.LANCZOS), (2, 20)); write(im, 17, 28, s, size); return im
both(64, back(57, 'Set', 14), back(57, '설정', 15)); both(119, back(53, 'Home', 12), back(53, '홈', 15))

# ── 설정 목록 ───────────────────────────────────────────
NAMES = (['Connection', 'System', 'Polling rate', 'Debounce', 'Date & Time', 'Focus timer', 'Sound', 'Language', 'About'],
         ['연결 방식', '운영체제', '폴링레이트', '디바운스 시간', '날짜 및 시간', '집중 타이머', '소리 및 터치', '언어 선택', '기기 정보'])
for bank in (0, 1):
    old = icon(65, bank); im = blank(*old.size, BACK + (255,)); shape(im, (0, 0, *old.size), 18, CARD); d = ImageDraw.Draw(im)
    for n, s in enumerate(NAMES[bank]):
        y = 6 + n * 42.25; middle = round(y + 15)
        center(im, scaled(glyph(old.crop((18, round(y) + 2, 44, round(y) + 28)), YELLOW), 21), 30, middle); write(im, 54, middle, s, 15)
        d.line([(272, middle - 5), (277, middle), (272, middle + 5)], fill=MUTED, width=2)
        if n < 8: d.line((16, round(y + 36), old.width - 17, round(y + 36)), fill=DIM)
    put_packed(row(65, bank), im)


# ── 고르는 목록(운영체제, 폴링레이트, 디바운스, 언어) ───
def choices(names, chosen):
    im = blank(292, 52 * len(names)); shape(im, (0, 0, *im.size), 16, CARD)
    for n, s in enumerate(names):
        y = 26 + 52 * n; write(im, 18, y, s, 15); (tick if n == chosen else hollow)(im, 253, y - 11, 22)
        if n: ImageDraw.Draw(im).line((16, 52 * n, 275, 52 * n), fill=DIM + (255,))
    return im
for n in (0, 1):
    both(89 + n, choices(['Windows', 'Mac'], n))
    both(102 + n, choices(['English', 'Korean'], n), choices(['영어', '한국어'], n))
for n in range(3): both(92 + n, choices(['High', 'Medium', 'Low'], n), choices(['높음', '보통', '낮음'], n))
for page, first in ((8, 89), (9, 92), (10, 92), (14, 102)): move(page, first, (14, 94))

# ── 연결 방식 ───────────────────────────────────────────
def badge(s, fill, color, art=None):
    im = blank(34, 26); shape(im, (0, 0, 34, 26), 9, fill)
    center(im, scaled(tint(art, color), 18), 17, 13) if art else write(im, 17, 13, s, 12, 700, color, 'mm'); return im
cable = glyph(icon(68), WHITE)
rows = [110, 175, 240, 306, 371]; bg = blank(320, 480, BACK + (255,))
for y, i, s, art in zip(rows, (68, 72, 74, 76, 78), ('', '2.4G', 'BT1', 'BT2', 'BT3'), (cable, None, None, None, None)):
    shape(bg, (14, y - 26, 292, 52), 16, CARD); hollow(bg, 269, y - 11, 22)
    bg.alpha_composite(badge(s, DIM, MUTED, art), (22, y - 13)); put_icon(i, 0, badge(s, YELLOW, DARK, art)); move(5, i, (22, y - 13))
write(bg, 68, rows[0], 'USB', 15); put_background(5, bg)
im = blank(22, 22); tick(im, 0, 0, 22); both(70, im); move(5, 70, *[(269, y - 11) for y in rows[::-1]])


def button(w, h, s, on, size=11):
    im = blank(w, h); shape(im, (0, 0, w, h), h / 2, YELLOW if on else DIM)
    write(im, w / 2, h / 2, s, size, 700 if on else 500, DARK if on else WHITE, 'mm'); return im
for i, on in ((86, False), (87, True)): both(i, button(52, 22, 'Pair', on, 12), button(52, 22, '페어링', on, 12))
for i, en, ko, color in ((80, 'Offline', '연결 안 됨', MUTED), (81, 'Pairing', '페어링 중', YELLOW), (82, 'Linking', '연결 중', CYAN), (83, 'Linked', '연결됨', GREEN)):
    out = []
    for s in (en, ko): im = blank(58, 15); write(im, 29, 7.5, s, 11, 500, color, 'mm'); out.append(im)
    both(i, *out)
move(5, 86, *[(72, y - 11) for y in rows[:0:-1]]); move(5, 80, *[(196, y - 7) for y in rows[:0:-1]])
move(5, None, *[(148, y - 14) for y in rows[:0:-1]], kind=5)

# ── 알림 창 ─────────────────────────────────────────────
for i, line in ((6, 80), (7, 114), (27, None)):
    w, h = background(i).size; im = blank(w, h); shape(im, (0, 0, w, h), 16, CARD)
    if line: ImageDraw.Draw(im).line((1, line, w - 2, line), fill=DIM + (255,))
    put_popup(i, im)
def notice(size, *lines):
    im = blank(*size)
    for y, s, px, color in lines: write(im, size[0] / 2, y, s, px, 700 if px > 13 else 500, color, 'mm')
    return im
both(85, notice((253, 124), (20, 'Connection failed', 17, WHITE), (50, 'Check the power and distance', 12, MUTED), (100, 'OK', 15, YELLOW)),
     notice((253, 124), (20, '연결 실패', 17, WHITE), (50, '기기 전원과 연결 거리를 확인하세요', 12, MUTED), (100, '확인', 15, YELLOW)))
both(84, notice((166, 85), (4 + 8, 'Connected', 17, WHITE), (76, 'OK', 15, YELLOW)), notice((166, 85), (4 + 8, '연결 성공', 17, WHITE), (76, '확인', 15, YELLOW)))
move(7, 84, (57, 62)); move(6, 85, (13, 7))
both(554, notice((170, 20), (10, 'Colour is fixed', 15, WHITE)), notice((170, 20), (10, '색상 변경 불가', 15, WHITE))); move(27, 554, (53, 20))

# ── 집중 타이머 ─────────────────────────────────────────
bg = blank(320, 480, BACK + (255,)); d = ImageDraw.Draw(bg)
for y, h, line in ((84, 187, 127), (301, 119, 343)): shape(bg, (14, y, 292, h), 16, CARD); d.line((24, line, 296, line), fill=DIM)
times = {36: '25 30 40 50 60 70 80 90 100 110 120'.split(), 37: '5 10 15 20 25 30'.split()}
for at in widgets(12, 100):
    variable, x, y = U('<3H', original, at - 2); n = U('<H', original, at + 8)[0]; column = n % 3; x = (31, 125, 219)[column]
    struct.pack_into('<HH', data, at, x, y); hollow(bg, x, y, 17); write(bg, x + 24, y + 8, times[variable][n] + ':00', 13)
put_background(12, bg)
im = blank(17, 17); tick(im, 0, 0, 17); both(100, im)
for i, en, ko, color in ((98, 'Focus', '집중 시간', YELLOW), (99, 'Break', '휴식 시간', CYAN)):
    art = scaled(glyph(icon(i).crop((2, 2, 28, 28)), color), 20); out = []
    for s in (en, ko): im = blank(120, 30); center(im, art, 14, 15); write(im, 32, 15, s, 15, 700, color); out.append(im)
    both(i, *out)
move(12, 98, (26, 91)); move(12, 99, (26, 307))

# ── 소리 및 터치 ────────────────────────────────────────
bg = blank(320, 480, BACK + (255,))
for y, h in ((84, 53), (145, 53), (282, 106)): shape(bg, (14, y, 292, h), 16, CARD)
spots = {0: (37, 304), 1: (140, 304), 2: (243, 304), 3: (37, 348)}
for at in widgets(13, 100):
    n = U('<H', original, at + 8)[0]; x, y = spots[n]; struct.pack_into('<HH', data, at, x, y); hollow(bg, x, y, 17)
    if n < 3: write(bg, x + 25, y + 8, 'ABC'[n], 15)
put_background(13, bg)
for i, on in ((198, False), (199, True)):
    im = blank(39, 23); shape(im, (0, 0, 39, 23), 11.5, YELLOW if on else DIM); shape(im, (19 if on else 3, 3, 17, 17), 8.5, DARK if on else MUTED); both(i, im)
move(13, 198, (250, 160), (250, 99))
for i, en, ko, y in ((204, 'Timer sound', '타이머 소리', 110), (202, 'Touch sound', '터치음', 171)): _, h = label(i, en, ko, 15); move(13, i, (30, y - h // 2))
_, h = label(201, 'Typing sound', '타건음', 13, color=MUTED); move(13, 201, (18, 264 - h // 2))
_, h = label(551, 'Off', '사용 안 함', 14); move(13, 551, (61, 356 - h // 2))

# ── 기기 정보 ───────────────────────────────────────────
bg = blank(320, 480, BACK + (255,)); shape(bg, (14, 84, 292, 104), 16, CARD); ImageDraw.Draw(bg).line((30, 136, 290, 136), fill=DIM); put_background(15, bg)
for i, en, ko, y in ((565, 'Model', '모델', 107), (564, 'Version', '버전', 157)): _, h = label(i, en, ko, 15); move(15, i, (30, y - h // 2))

# ── 요일 ────────────────────────────────────────────────
WEEK = '일월화수목금토'
for n, s in enumerate(WEEK):
    im = blank(70, 22); write(im, 35, 11, s + '요일', 17, 500, WHITE, 'mm'); put_icon(241 + n, 1, im)
    im = blank(100, 20); write(im, 50, 10, s + '요일', 16, 500, WHITE, 'mm'); put_icon(534 + n, 1, im)
im = blank(100, 20); write(im, 50, 10, 'Sunday', 16, 500, WHITE, 'mm'); put_icon(534, 0, im)   # 원본은 영어 화면의 일요일만 중국어다.

# ── 화면 꾸미기 ─────────────────────────────────────────
old = background(16); bg = blank(320, 480, BACK + (255,))
for y, h in ((103, 46), (179, 91), (301, 74), (405, 48)): shape(bg, (14, y, 292, h), 16, CARD)
for at in widgets(16, 112):
    x, y = U('<HH', original, at); y = 345 if y == 344 else y; struct.pack_into('<HH', data, at, x, y); hollow(bg, x, y, 20)
for x in (67, 154, 241):
    mask = Image.new('L', (30 * S, 30 * S)); ImageDraw.Draw(mask).rounded_rectangle((0, 0, 30 * S - 1, 30 * S - 1), 6 * S, fill=255)
    bg.paste(plain(old.crop((x, 188, x + 30, 218))), (x, 188), mask.resize((30, 30), Image.LANCZOS))
shape(bg, (65, 421, 184, 16), 8, DIM)
for x, r in ((49, 3.2), (267, 4.8)):
    sun = Image.new('RGBA', (28 * S, 28 * S), YELLOW + (0,)); d = ImageDraw.Draw(sun); c = 14 * S
    d.ellipse((c - r * S, c - r * S, c + r * S, c + r * S), outline=YELLOW + (255,), width=6)
    for n in range(8): a = n * pi / 4; d.line([(c + cos(a) * r * S * k, c + sin(a) * r * S * k) for k in (1.65, 2.3)], fill=YELLOW + (255,), width=6)
    center(bg, sun.resize((28, 28), Image.LANCZOS), x, 429)
put_background(16, bg); im = blank(20, 20); tick(im, 0, 0, 20); both(112, im)
for i, en, ko, y in ((116, 'Animation', '애니메이션', 90), (111, 'Background', '배경', 166), (109, 'Screen saver', '화면 보호기', 288), (110, 'Brightness', '밝기', 392)):
    _, h = label(i, en, ko, 13, color=MUTED); move(16, i, (18, y - h // 2))
for i, en, ko, spots in ((115, 'GIF', 'GIF', ((67, 126), (67, 322))), (118, 'Clock', '시계', ((241, 126), (241, 322))), (114, 'Screen off', '화면 끄기', ((67, 355),)),
                         (552, 'None', '안 함', ((241, 355),)), (553, 'Default', '기본', ((67, 245),)), (117, 'My photo', '내 사진', ((154, 245),))):
    _, h = label(i, en, ko, 14); move(16, i, *[(x, y - h // 2) for x, y in spots])

# ── 조명 ────────────────────────────────────────────────
bg = blank(320, 480, BACK + (255,)); d = ImageDraw.Draw(bg)
for y in (248, 361): d.line((14, y, 305, y), fill=DIM)
for y in (390, 419):
    shape(bg, (97, y - 10, 197, 20), 10, CARD); d.line((126, y, 265, y), fill=EDGE, width=2)
    d.line((109, y, 117, y), fill=WHITE, width=2); d.line((273, y, 281, y), fill=WHITE, width=2); d.line((277, y - 4, 277, y + 4), fill=WHITE, width=2)
put_background(17, bg)
EFFECTS = '물결 되돌림 퍼지기 흐름 반응 이중 반응 겹파동 잔물결 왕복 상시 켜짐 별빛 날아가기'.split(' ')
EFFECTS = ['물결', '되돌림', '퍼지기', '흐름', '반응', '이중 반응', '겹파동', '잔물결', '왕복', '상시 켜짐', '별빛', '날아가기',
           '누르면 켜짐', '누르면 꺼짐', '흰색 질주', '깜빡임', '색 순환', '색 파동', '다색 흐름', '조명 끄기']
for n, ko in enumerate(EFFECTS):
    for on in (0, 1):
        en = 'Off' if n == 19 else f'Effect {n + 1}'; both(139 + 2 * n + on, button(60, 19, en, on), button(60, 19, ko, on, 10 if len(ko) > 5 else 11))
    y = places(17, 139 + 2 * n)[0][1]; move(17, 139 + 2 * n, (16 + 76 * (n % 4), y))
SWATCHES = {179: None, 181: (255, 51, 51), 183: (255, 136, 17), 185: (255, 221, 0), 187: (34, 204, 68), 189: (34, 85, 255), 191: (170, 68, 255), 193: WHITE, 195: (0, 204, 255)}
for i, color in SWATCHES.items():
    disc = Image.new('RGBA', (21 * S, 21 * S)); d = ImageDraw.Draw(disc)
    if color: d.ellipse((0, 0, 21 * S - 1, 21 * S - 1), fill=color + (255,))
    else:
        for a in range(0, 360, 6): d.pieslice((0, 0, 21 * S - 1, 21 * S - 1), a, a + 7, fill='hsv(%d,85%%,100%%)' % a)
    disc = plain(disc.resize((21, 21), Image.LANCZOS))
    for on in (0, 1):
        im = blank(33, 29)
        if on: shape(im, (2, 0, 29, 29), 14.5, PANEL, YELLOW, 2.2)
        center(im, disc if on else disc.resize((19, 19), Image.LANCZOS), 16.5, 14.5); both(i + on, im)
for i, en, ko, y in ((121, 'Effect', '조명 효과', 91), (122, 'Colour', '조명 색상', 260)): _, h = label(i, en, ko, 13, color=MUTED); move(17, i, (18, y - h // 2))
for i, en, ko, y in ((123, 'Bright', '밝기', 390), (125, 'Speed', '속도', 419), (127, 'Way', '방향', 447)):
    for on in (0, 1): both(i + on, button(60, 22, en, on, 12), button(60, 22, ko, on, 12))
    move(17, i, (16, y - 11))
for i, en, ko, x in ((135, 'Left', '왼쪽', 100), (137, 'Right', '오른쪽', 205)):
    for on in (0, 1): both(i + on, button(87, 19, en, on), button(87, 19, ko, on))
    move(17, i, (x, 438))

# ── 음악 ────────────────────────────────────────────────
bar = icon(560); im = blank(247, 67)
for x, cx in ((35, 38), (123, 108), (211, 178)): shape(im, (x - 26, 8, 52, 50), 16, CARD); center(im, scaled(glyph(bar.crop((cx - 18, 15, cx + 18, 51)), YELLOW), 27), x, 33)
both(207, im)
for i in (208, 209, 210, 211): both(i, tint(icon(i), WHITE if i == 211 else YELLOW))

# ── 홈 화면의 타이머 막대 ───────────────────────────────
for i, color in ((561, YELLOW), (562, CYAN)):
    art = glyph(icon(i).crop((80, 8, 130, 58)), color); im = blank(287, 67); shape(im, (0, 0, 287, 67), 22, CARD); center(im, art, 104, 33); both(i, im)

# ── 실시간 정보 ─────────────────────────────────────────
bg = blank(320, 480, BACK + (255,)); d = ImageDraw.Draw(bg)
for box in ((26, 82, 267, 128), (93, 217, 130, 72), (26, 296, 131, 108), (163, 296, 130, 108)): shape(bg, box, 16, CARD)
d.line((40, 146, 279, 146), fill=DIM)
for x, s, color in ((91, 'CPU', YELLOW), (228, 'GPU', CYAN)):
    ring = Image.new('RGBA', (100 * S, 100 * S), color + (0,)); e = ImageDraw.Draw(ring)
    e.arc((2 * S, 2 * S, 98 * S, 98 * S), 158, 411, fill=color + (255,), width=5 * S)
    for a in (158, 411): cx, cy = (50 * S + 45.5 * S * f(a * pi / 180) for f in (cos, sin)); e.ellipse((cx - 2.5 * S, cy - 2.5 * S, cx + 2.5 * S, cy + 2.5 * S), fill=color + (255,))
    bg.alpha_composite(ring.resize((100, 100), Image.LANCZOS), (x - 50, 305)); write(bg, x, 386, s, 14, 700, WHITE, 'mm')
art = Image.new('RGBA', (24 * S, 60 * S), YELLOW + (0,)); e = ImageDraw.Draw(art)
e.line([(9 * S, 18 * S), (9 * S, 5 * S)], fill=YELLOW + (255,), width=6); e.arc((9 * S, 2 * S, 15 * S, 8 * S), 180, 360, fill=YELLOW + (255,), width=6); e.line([(15 * S, 5 * S), (15 * S, 18 * S)], fill=YELLOW + (255,), width=6)
e.arc((6 * S, 16 * S, 18 * S, 28 * S), -55, 235, fill=YELLOW + (255,), width=6); e.ellipse((9.5 * S, 19.5 * S, 14.5 * S, 24.5 * S), fill=YELLOW + (255,)); e.line([(12 * S, 9 * S), (12 * S, 20 * S)], fill=YELLOW + (255,), width=5)
e.arc((5 * S, 42 * S, 19 * S, 56 * S), -35, 215, fill=CYAN + (255,), width=6); e.line([(6.3 * S, 45 * S), (12 * S, 34 * S), (17.7 * S, 45 * S)], fill=CYAN + (255,), width=6, joint='curve')
bg.alpha_composite(art.resize((24, 60), Image.LANCZOS), (102, 223)); put_background(19, bg)

# ── 숫자 키패드와 계산기 ────────────────────────────────
KEYS = ['Num', '/', '*', '−', '7', '8', '9', '+', '4', '5', '6', '1', '2', '3', '0', '.', 'Enter']
for n, s in enumerate(KEYS):
    for on in (0, 1):
        w, h = icon(319 + 2 * n).size; im = blank(w, h); shape(im, (0, 0, w, h), 16, YELLOW if on else CARD)
        write(im, w / 2, h / 2, s, 16 if len(s) > 1 else 25, 500, DARK if on else YELLOW if s in '/*−+' or s == 'Enter' else WHITE, 'mm'); both(319 + 2 * n + on, im)
CALC = ['C', '÷', '×', '', '7', '8', '9', '+', '4', '5', '6', '−', '1', '2', '3', '0', '.', '=']
erase = icon(406)
for n, s in enumerate(CALC):
    accent = s == '='; tool = n < 3 or s in ('', '+', '−')
    for on in (0, 1):
        w, h = icon(400 + 2 * n + on).size; im = blank(w, h); hot = accent != bool(on)
        shape(im, (0, 0, w, h), min(w, h) / 2, YELLOW if hot else DIM if tool else CARD); color = DARK if hot else YELLOW if tool or accent else WHITE
        center(im, tint(glyph(erase, DARK), color), w / 2, h / 2) if not s else write(im, w / 2 if s != '0' else 31, h / 2, s, 27, 500, color, 'mm'); both(400 + 2 * n + on, im)

# ── 터치패드 ────────────────────────────────────────────
big = Image.new('RGBA', (204 * 2, 204 * 2), CARD + (0,)); d = ImageDraw.Draw(big)
d.ellipse((0, 0, 407, 407), fill=CARD + (255,)); d.ellipse((50, 50, 357, 357), fill=PANEL + (255,))
d.arc((24, 24, 383, 383), -75, 78, fill=YELLOW + (255,), width=7); d.polygon([(224, 28), (256, 10), (250, 46)], fill=YELLOW + (255,))
bg = blank(320, 480, BACK + (255,)); bg.alpha_composite(big.resize((204, 204), Image.LANCZOS), (58, 104))
for x, s in ((8, 'L'), (164, 'R')): shape(bg, (x, 336, 148, 136), 18, CARD); write(bg, x + 74, 404, s, 24, 500, MUTED, 'mm')
put_background(23, bg)

# ── 편집기의 테마 미리보기 ──────────────────────────────
def preview(page):
    """키보드가 그리는 순서대로 한 화면을 그린다. 글자·숫자처럼 기기가 채우는 것은 비워 둔다."""
    im = blank(320, 480, BACK + (255,)); shown = {139: 140, 179: 180, 123: 124, 135: 136}
    if BACKGROUNDS + page * 12 in packs: im.alpha_composite(packs[BACKGROUNDS + page * 12])
    def paste(i, x, y):
        i = shown.get(i, i); art = pending.get((i, 1)) or pending.get((i, 0)) or packs.get(row(i, 1)) or plain(icon(i, 1)); im.alpha_composite(art, (x, y))
    at, size, touch, touch_size = U('<IHIH', original, 0x21DD0 + page * 12); end = at + size
    while at < end:
        t, _, n = U('<HHB', data, at)
        if t == 3: _, x, y, i, *_ = U('<7H', data, at + 5); paste(i, x, y)
        at += 5 + (n & 127)
    at, end = touch, touch + touch_size
    while at < end:
        t, n = U('<HB', data, at)
        if t & 0x3FFF == 1 and U('<H', data, at + 13)[0] < COUNT: v = U('<8H', data, at + 3); paste(v[5], v[0], v[1])
        at += 3 + (n & 127)
    return im
if PASS or globals().get('WANT_PREVIEW'): previews = {name: preview(p) for name, p in (('settings', 4), ('lighting', 17), ('calculator', 22), ('music', 18), ('live', 19))}

# ── 바뀐 구간만 저장 ────────────────────────────────────
if not PASS: left = store()
runs = []; step = 64
for at in range(0, 0 if PASS else EXTRA_END, step):
    if data[at:at + step] != original[at:at + step]:
        if runs and runs[-1][1] == at: runs[-1][1] = at + step
        else: runs.append([at, at + step])
out = b''.join(struct.pack('<III', a, b - a, zlib.crc32(original[a:b])) + data[a:b] for a, b in runs)
assert data[PLAIN:] == original[PLAIN:]
if not PASS:
    info = zipfile.ZipInfo('menu.bin', (2026, 1, 1, 0, 0, 0)); info.compress_type = zipfile.ZIP_DEFLATED
    with zipfile.ZipFile(sys.argv[3], 'w') as z: z.writestr(info, out, compresslevel=9)
    left_over = [i for i in range(569) if original[row(i, 1):row(i, 1) + 12] != original[row(i, 0):row(i, 0) + 12] and (i, 1) not in pending and row(i, 1) not in packs]
    print('다시 그리지 않은 중국어 쪽 그림:', left_over)
    print(f'구간 {len(runs)}개, {len(out):,}바이트, 남은 공간 {left:,}바이트')
    if len(sys.argv) > 4: open(sys.argv[4], 'wb').write(data)
