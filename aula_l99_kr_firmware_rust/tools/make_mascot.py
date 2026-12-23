"""독거미 페리스를 그린다: 앱 아이콘(app.ico)과 켤 때 나오는 연출(mascot.gif).

페리스는 Karen Rustad Tölva가 CC0로 공개한 Rust의 비공식 마스코트다. 원본 그림은 쓰지 않고 새로 그렸다.
사용: python make_mascot.py <app.ico> <mascot.gif>
"""
import sys
from math import cos, hypot, pi, sin
from PIL import Image, ImageDraw

N = 1024
SHELL, EYE, SHINE = (236, 96, 42), (28, 18, 18), (255, 250, 244)
# 오른쪽 다리의 마디와 마디마다의 굵기. 왼쪽은 뒤집어 그린다.
LEGS = [([(590, 400), (668, 190), (880, 70)], (66, 62, 20)), ([(650, 430), (790, 262), (962, 232), (900, 395)], (66, 64, 60, 14)),
        ([(670, 500), (850, 425), (880, 520), (735, 775)], (64, 62, 58, 14)), ([(640, 580), (735, 575), (752, 650), (545, 985)], (60, 58, 56, 14))]
# 16픽셀에서는 다리를 여섯 개로 줄이고 칸에 맞춘다.
TINY_LEGS = [[(620, 400), (700, 180), (864, 96)], [(690, 440), (930, 300), (930, 470)], [(660, 560), (800, 640), (590, 960)]]


def mirror(points):
    return [(N - x, y) for x, y in points]


def both(draw, points, color):
    draw.polygon(points, fill=color); draw.polygon(mirror(points), fill=color)


def leg(points, widths):
    """마디에서 각지게 꺾이고 끝으로 갈수록 가늘어지는 다리."""
    left, right = [], []
    for i, (x, y) in enumerate(points):
        normals = []
        for a, b in ((i - 1, i), (i, i + 1)):
            if a >= 0 and b < len(points):
                dx, dy = points[b][0] - points[a][0], points[b][1] - points[a][1]; h = hypot(dx, dy) or 1; normals.append((-dy / h, dx / h))
        mx, my = (sum(v) for v in zip(*normals)); h = hypot(mx, my) or 1; mx, my = mx / h, my / h
        k = widths[i] / 2 / max(mx * normals[0][0] + my * normals[0][1], .55)
        left.append((x + mx * k, y + my * k)); right.append((x - mx * k, y - my * k))
    return left + right[::-1]


def shell(draw, color, rx, ry, spikes):
    """위는 페리스의 가시 돋친 등딱지, 아래는 방패처럼 모인다."""
    cx, cy = 512, 470; points = []
    for i in range(2 * spikes + 1):
        a = pi + pi * i / (2 * spikes); k = 1.2 if i % 2 else 1; points.append((cx + rx * k * cos(a), cy + ry * k * sin(a)))
    points += [(cx + rx, cy), (cx + rx * .86, cy + ry * .55), (cx, cy + ry + 40), (cx - rx * .86, cy + ry * .55), (cx - rx, cy)]
    draw.polygon(points, fill=color); draw.pieslice((cx - rx, cy - ry, cx + rx, cy + ry), 180, 360, fill=color)


def crab(size=256, spread=1, brow=1, lid=1, shine=1, light=1):
    """`spread` 다리를 편 정도, `brow` 눈썹을 내린 정도, `lid` 눈을 뜬 정도, `shine` 눈빛의 크기, `light` 몸의 밝기."""
    im = Image.new('RGBA', (N, N)); d = ImageDraw.Draw(im); dim = lambda c: tuple(round(v * light) for v in c) + (255,)
    if size <= 20:
        for points in TINY_LEGS: both(d, leg(points, (80, 76, 64)), SHELL)
        d.polygon([(256, 384), (320, 256), (704, 256), (768, 384), (768, 560), (512, 768), (256, 560)], fill=SHELL)
        for x, y in ((5, 6), (5, 7), (6, 7)):
            for c in (x, 15 - x): d.rectangle((c * 64, y * 64, c * 64 + 63, y * 64 + 63), fill=EYE)
        return im
    small = size <= 32
    for points, widths in LEGS:
        hx, hy = points[0]; folded = [(hx + (x - hx) * .3, hy + (y - hy) * .45) for x, y in points]
        points = [(a + (c - a) * spread, b + (e - b) * spread) for (a, b), (c, e) in zip(folded, points)]
        both(d, leg(points, [w * (1.22 if small else 1) for w in widths]), dim(SHELL))
    if small: shell(d, SHELL, 250, 195, 7)
    else: shell(d, (0, 0, 0, 0), 247, 197, 11); shell(d, dim(SHELL), 225, 175, 11)
    k = 1.24 if small else 1; ew, eh, ex, r = 58 * k, 70 * k * lid, 90 * k ** .85, 20 * k * shine
    for x in (512 - ex, 512 + ex):
        if lid > .3: d.ellipse((x - ew, 470 - eh, x + ew, 470 + eh), fill=dim(EYE))
        else: d.arc((x - ew, 420, x + ew, 500), 20, 160, fill=dim(EYE), width=22)
        if r > 1 and lid > .3: d.ellipse((x + 8 - r, 462 - r, x + 8 + r, 462 + r), fill=SHINE)
    if brow > 0:
        up = 90 * k * (1 - brow); edge = 512 + ex + ew + 8
        both(d, [(532, 470 - 6 * k - up), (edge, 470 - 58 * k - up * .4), (edge, 470 - 92 * k), (532, 470 - 92 * k)], dim(SHELL))
    return im


def ease(t, start, end):
    t = min(max((t - start) / (end - start), 0), 1); return t * t * (3 - 2 * t)


def scene(t):
    """76장 가운데 `t`번째 장. 눈빛, 등장, 깜빡임, 눈썹 순서다."""
    out = Image.new('RGB', (320, 480))
    if t >= 3:
        blink = max((1 - abs(t - c) / 2.5 for c in (13, 38)), default=0); lid = 1 - max(blink, 0)
        im = crab(spread=ease(t, 16, 30), brow=ease(t, 44, 49), lid=lid, shine=ease(t, 2, 8) * (1.35 - .35 * ease(t, 16, 28)), light=ease(t, 14, 28))
        im = im.resize((280, 280), Image.LANCZOS); drop = round(4 * sin(pi * ease(t, 44, 52))); out.paste(im, (20, 100 + drop), im)
    return out


if __name__ == '__main__':
    sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256); images = [crab(s).resize((s, s), Image.LANCZOS) for s in sizes]
    images[-1].save(sys.argv[1], sizes=[(s, s) for s in sizes], append_images=images[:-1])
    # 같은 장은 하나로 합치고 보이는 시간을 늘린다. 한 장은 40ms다.
    frames, times = [], []
    for im in map(scene, range(76)):
        if frames and im.tobytes() == frames[-1].tobytes(): times[-1] += 40
        else: frames.append(im); times.append(40)
    frames = [im.quantize(64, dither=Image.Dither.NONE) for im in frames]
    frames[0].save(sys.argv[2], save_all=True, append_images=frames[1:], duration=times, optimize=False, disposal=1)
    print(len(frames), sum(times) // 40)
