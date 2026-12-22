"""앱 아이콘(res/app.ico)을 그린다: 녹슨 쇠 색 톱니바퀴 안의 버튼 네 개. Rust 공식 로고는 쓰지 않는다.

사용: python make_app_icon.py <app.ico> [미리보기.png]
"""
import sys
from math import cos, pi, sin
from PIL import Image, ImageChops, ImageDraw

N = 1024


def gradient(top, bottom):
    strip = Image.new('RGB', (1, N))
    strip.putdata([tuple(round(a + (b - a) * y / (N - 1)) for a, b in zip(top, bottom)) for y in range(N)])
    return strip.resize((N, N))


def draw(small):
    """작은 크기는 톱니를 줄이고 굵게 그려 뭉개지지 않게 한다."""
    out = Image.new('RGBA', (N, N)); full = Image.new('L', (N, N)); ImageDraw.Draw(full).rounded_rectangle((16, 16, N - 17, N - 17), 220, fill=255)
    out.paste(gradient((44, 34, 38), (18, 15, 22)), (0, 0), full)
    if not small:
        rim = full.copy(); ImageDraw.Draw(rim).rounded_rectangle((26, 26, N - 27, N - 27), 210, fill=0); out.paste(gradient((150, 84, 52), (60, 38, 40)), (0, 0), rim)

    c = N / 2; teeth, outer, inner, bore = (10, 450, 360, 268) if small else (16, 432, 366, 286)
    gear = Image.new('L', (N, N)); d = ImageDraw.Draw(gear); points = []
    for t in range(teeth):
        for r, k in ((inner, -.30), (outer, -.19), (outer, .19), (inner, .30)):
            a = (t + k) * 2 * pi / teeth - pi / 2; points.append((c + r * cos(a), c + r * sin(a)))
    d.polygon(points, fill=255); d.ellipse((c - inner - 6, c - inner - 6, c + inner + 6, c + inner + 6), fill=255); d.ellipse((c - bore, c - bore, c + bore, c + bore), fill=0)
    if not small:
        for n in range(8):
            a = n * pi / 4 + pi / 8; x, y = c + 328 * cos(a), c + 328 * sin(a); d.ellipse((x - 13, y - 13, x + 13, y + 13), fill=0)
    if not small:
        shade = Image.new('L', (N, N)); shade.paste(gear.point(lambda v: v // 2), (0, 14)); out.paste((0, 0, 0), (0, 0), ImageChops.multiply(shade, full))
    out.paste(gradient((255, 138, 60), (190, 58, 18)), (0, 0), gear)

    size, gap = (170, 44) if small else (158, 34); start = c - size - gap / 2
    for n in range(4):
        x, y = start + n % 2 * (size + gap), start + n // 2 * (size + gap); key = Image.new('L', (N, N))
        ImageDraw.Draw(key).rounded_rectangle((x, y, x + size, y + size), 38, fill=255)
        out.paste(gradient((255, 236, 150), (255, 190, 50)) if n == 0 else gradient((255, 248, 240), (226, 206, 196)), (0, 0), key)
    return out


big, tiny = draw(False), draw(True); sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
images = [(tiny if s <= 32 else big).resize((s, s), Image.LANCZOS) for s in sizes]
images[-1].save(sys.argv[1], sizes=[(s, s) for s in sizes], append_images=images[:-1])
if len(sys.argv) > 2:
    sheet = Image.new('RGB', (700, 280), (32, 32, 36)); x = 10
    for im in images[::-1]: sheet.paste(im, (x, 12), im); x += im.width + 10
    sheet.paste(images[0].resize((128, 128), 0), (410, 150), images[0].resize((128, 128), 0)); sheet.paste(images[3].resize((128, 128), 0), (545, 150), images[3].resize((128, 128), 0)); sheet.save(sys.argv[2])
