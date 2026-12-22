"""테마 색을 입히는 자료(res/modern/theme.zip)를 만든다. 두 그림 도구를 색만 바꿔 여러 번 돌린다.

사용: python make_theme.py <stock-screen.zip> <NotoSansKR-VF.ttf> <theme.zip>
화면의 모든 색은 역할 6개(강조, 카드, 테두리, 구분선, 안쪽, 배경)와 고정색의 섞임이라, 역할별 비율을
한 번 구해 두면 어떤 테마든 곱해서 더하기만 하면 된다. 같은 비율은 한 번만 적고 번호로 가리킨다.
"""
import runpy, struct, sys, tempfile, zipfile
from pathlib import Path
from PIL import Image

layout, font, target = sys.argv[1:4]; here = Path(__file__).parent; temp = Path(tempfile.mkdtemp())
def run(tool, number, *args):
    sys.argv = [tool, layout, font, *map(str, args)]
    return runpy.run_path(str(here / tool), {'PASS': number, 'WANT_PREVIEW': True})


menus = [run('make_menu_patch.py', n, temp / 'menu.zip') for n in range(4)]
for n in range(4): (temp / str(n)).mkdir(); run('make_modern_assets.py', n, temp / str(n))
STEP = 5                                    # 비율을 51단계로 줄인다. 화면은 색마다 16~64단계뿐이다.
recipes = {}
def number(values): return recipes.setdefault(tuple(min(255, (v + STEP // 2) // STEP * STEP) for v in values), len(recipes))


def mixes(images):
    """세 번 그린 같은 그림에서 픽셀마다 (강조, 카드, 테두리, 구분선, 안쪽, 배경, 고정 R, G, B)."""
    a, b, c = (im.convert('RGBA') for im in images); assert a.size == b.size == c.size
    alpha = [im.getchannel('A').tobytes() for im in (a, b, c)]; assert alpha[0] == alpha[1] == alpha[2]
    return [(x[:3] + y[:3] + z[:3]) if x[3] else (0,) * 9 for x, y, z in zip(*(im.get_flattened_data() for im in (a, b, c)))]


base = menus[0]; data = base['data']; spans = []; seen = set()
keys = {base['row'](*k): ('pending', k) for k in base['pending']} | {r: ('packs', r) for r in base['packs']}
for r, (at, w, h, size) in sorted(base['placed'].items(), key=lambda v: v[1]):
    if at in seen: continue
    seen.add(at); group, key = keys[r]; colors = mixes([m[group][key] for m in menus[1:]])
    if size >> 24 == 2: spans.append((0, at, [number(c) for c in colors])); continue
    # 압축 그림은 색 번호는 두고 256색 표만 바꾼다. 한 번호로 합쳐진 색들은 평균을 쓴다.
    runs = data[at + 528:at + (size & 0xFFFFFF)]; index = [runs[j + 1] for j in range(0, len(runs), 2) for _ in range(runs[j] + 1)]
    sums = {}
    for i, c in zip(index, colors, strict=True): s = sums.setdefault(i, [0] * 10); s[9] += 1; s[:9] = [x + y for x, y in zip(s, c)]
    spans.append((1, at + 16, [number([v // sums[i][9] for v in sums[i][:9]]) if i in sums else number((0,) * 9) for i in range(256)]))
for at, _ in base['popups'].items(): spans.append((1, at, [number(c) for c in mixes([m['popups'][at] for m in menus[1:]])]))

images = {name: [m['previews'][name] for m in menus[1:]] for name in base['previews']}
for name in ('home_en', 'home_ko', 'entry', 'volume', 'panel', 'card', 'plus', 'web', 'file'):
    images[name] = [Image.open(temp / str(n) / f'{name}.png') for n in (1, 2, 3)]
members = {f'image/{name}': struct.pack('<HH', *ims[0].size) + ims[0].convert('RGBA').getchannel('A').tobytes()
           + struct.pack(f'<{ims[0].width * ims[0].height}H', *map(number, mixes(ims))) for name, ims in images.items()}
members['spans'] = b''.join(struct.pack('<III', kind, at, len(v)) + struct.pack(f'<{len(v)}H', *v) for kind, at, v in spans)
assert len(recipes) <= 65536, len(recipes)
members['recipes'] = b''.join(map(bytes, recipes))
with zipfile.ZipFile(target, 'w') as z:
    for name, body in members.items():
        info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)); info.compress_type = zipfile.ZIP_DEFLATED; z.writestr(info, body, compresslevel=9)
print(f'비율 {len(recipes):,}개, 구간 {len(spans)}개, 그림 {len(images)}개, {Path(target).stat().st_size:,}바이트')
assert (temp / 'menu.zip').read_bytes() == (here.parent / 'res/modern/menu.zip').read_bytes(), 'menu.zip을 먼저 다시 만드세요.'
