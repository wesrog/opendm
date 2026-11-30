#!/usr/bin/env python3
"""Draw the app and menu-bar icons (a simple monitor glyph) as PNGs.

No dependencies. Usage: python3 scripts/make_icons.py app/icons
"""
import struct
import sys
import zlib

SS = 4  # supersampling factor per axis


def rounded_rect(x, y, x0, y0, x1, y1, r):
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def glyph(x, y):
    """Monitor outline with a stand, in a 0..1 unit square."""
    screen = rounded_rect(x, y, 0.08, 0.14, 0.92, 0.70, 0.07)
    inner = rounded_rect(x, y, 0.17, 0.23, 0.83, 0.61, 0.02)
    neck = 0.44 <= x <= 0.56 and 0.70 <= y <= 0.80
    foot = rounded_rect(x, y, 0.28, 0.79, 0.72, 0.87, 0.04)
    return (screen and not inner) or neck or foot


def render(size, pixel):
    rows = []
    for py in range(size):
        row = bytearray([0])
        for px in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(SS):
                for sx in range(SS):
                    r, g, b, a = pixel((px + (sx + 0.5) / SS) / size, (py + (sy + 0.5) / SS) / size)
                    acc[0] += r * a
                    acc[1] += g * a
                    acc[2] += b * a
                    acc[3] += a
            n = SS * SS
            a = acc[3] / n
            rgb = [int(round(c / acc[3])) if acc[3] else 0 for c in acc[:3]]
            row += bytes(rgb + [int(round(a * 255))])
        rows.append(bytes(row))

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
        + chunk(b"IEND", b"")
    )


def tray(x, y):
    # Template image: macOS only uses the alpha channel.
    return (0, 0, 0, 1.0 if glyph(x, y) else 0.0)


def tray_light(x, y):
    # Linux panels are usually dark and don't recolor icons.
    return (236, 236, 236, 1.0 if glyph(x, y) else 0.0)


def app(x, y):
    if not rounded_rect(x, y, 0.06, 0.06, 0.94, 0.94, 0.20):
        return (0, 0, 0, 0.0)
    gx, gy = (x - 0.5) / 0.62 + 0.5, (y - 0.5) / 0.62 + 0.5
    if glyph(gx, gy):
        return (255, 255, 255, 1.0)
    return (30, 64, 175, 1.0)


out = sys.argv[1]
open(f"{out}/tray.png", "wb").write(render(44, tray))
open(f"{out}/tray-light.png", "wb").write(render(44, tray_light))
open(f"{out}/icon.png", "wb").write(render(512, app))
