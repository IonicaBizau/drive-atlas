"""Draws the DriveAtlas app icon (1024x1024 PNG) without external libraries."""
import struct, sys, zlib

N = 1024
SS = 3  # supersampling per axis


def rr_inside(x, y, x0, y0, x1, y1, r):
    """Point inside a rounded rectangle."""
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def lerp(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


BG0, BG1 = (79, 70, 229), (14, 165, 233)  # indigo → sky
WHITE = (255, 255, 255)
LEDS = [(52, 211, 153), (251, 191, 36), (244, 114, 182)]

M = 100  # macOS icon margin
drives = []
dw, dh, gap = 600, 150, 52
top = (N - (3 * dh + 2 * gap)) / 2
for i in range(3):
    y0 = top + i * (dh + gap)
    drives.append((N / 2 - dw / 2, y0, N / 2 + dw / 2, y0 + dh))


def sample(x, y):
    """Returns (r, g, b, a) at a point."""
    if not rr_inside(x, y, M, M, N - M, N - M, 185):
        return None
    t = ((x - M) + (y - M)) / (2 * (N - 2 * M))
    col = lerp(BG0, BG1, t)
    # soft top highlight
    if y < N * 0.45:
        k = (N * 0.45 - y) / (N * 0.45) * 0.10
        col = lerp(col, WHITE, k)
    for i, (x0, y0, x1, y1) in enumerate(drives):
        if rr_inside(x, y, x0, y0, x1, y1, 44):
            col = lerp(WHITE, (226, 232, 255), (y - y0) / (y1 - y0) * 0.6)
            # LED
            lx, ly = x1 - 78, (y0 + y1) / 2
            if (x - lx) ** 2 + (y - ly) ** 2 <= 22 ** 2:
                col = LEDS[i]
            # slots
            for k in range(4):
                sx = x0 + 70 + k * 46
                if sx <= x <= sx + 22 and ly - 32 <= y <= ly + 32:
                    col = lerp(col, BG0, 0.35)
            break
    return col


rows = []
for py in range(N):
    row = bytearray([0])
    for px in range(N):
        acc = [0.0, 0.0, 0.0]
        a = 0
        for sy in range(SS):
            for sx in range(SS):
                c = sample(px + (sx + 0.5) / SS, py + (sy + 0.5) / SS)
                if c:
                    a += 1
                    acc[0] += c[0]; acc[1] += c[1]; acc[2] += c[2]
        if a:
            row += bytes([int(acc[0] / a), int(acc[1] / a), int(acc[2] / a), int(255 * a / (SS * SS))])
        else:
            row += b"\0\0\0\0"
    rows.append(bytes(row))


def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)


png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
