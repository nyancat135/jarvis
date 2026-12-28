#!/usr/bin/env python3
"""Generate crisp J.A.R.V.I.S. arc-reactor icons (PNG) with no dependencies.

Usage: python3 desktop/tools/make-icons.py
Writes desktop/assets/icon.png, tray.png, trayTemplate.png, trayTemplate@2x.png.
"""
import math
import os
import struct
import zlib

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "assets")
os.makedirs(OUT, exist_ok=True)

HEX = [(32.0, 4.0), (56.3, 18.0), (56.3, 46.0), (32.0, 60.0), (7.7, 46.0), (7.7, 18.0)]


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def point_in_poly(x, y, poly):
    inside = False
    n = len(poly)
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if ((yi > y) != (yj > y)) and (x < (xj - xi) * (y - yi) / (yj - yi) + xi):
            inside = not inside
        j = i
    return inside


def dist_to_segment(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    denom = vx * vx + vy * vy
    t = 0.0 if denom == 0 else clamp((wx * vx + wy * vy) / denom)
    dx, dy = px - (ax + t * vx), py - (ay + t * vy)
    return math.hypot(dx, dy)


def dist_to_poly(px, py, poly):
    best = 1e9
    n = len(poly)
    for i in range(n):
        ax, ay = poly[i]
        bx, by = poly[(i + 1) % n]
        best = min(best, dist_to_segment(px, py, ax, ay, bx, by))
    return best


def over(dst, src):
    """Straight-alpha source-over. dst and src are (r, g, b, a) floats."""
    sr, sg, sb, sa = src
    dr, dg, db, da = dst
    out_a = sa + da * (1 - sa)
    if out_a <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0)
    out_r = (sr * sa + dr * da * (1 - sa)) / out_a
    out_g = (sg * sa + dg * da * (1 - sa)) / out_a
    out_b = (sb * sa + db * da * (1 - sa)) / out_a
    return (out_r, out_g, out_b, out_a)


TICKS = [(32, 16.5, 32, 21), (32, 43, 32, 47.5), (16.5, 32, 21, 32), (43, 32, 47.5, 32)]


def sample_color(x, y, template=False):
    """Return RGBA for a point in 0..64 icon space."""
    col = (0.0, 0.0, 0.0, 0.0)
    cx, cy = 32.0, 32.0
    d_edge = dist_to_poly(x, y, HEX)
    inside = point_in_poly(x, y, HEX)
    r = math.hypot(x - cx, y - cy)
    ang = math.atan2(y - cy, x - cx)

    if template:
        black = (0.0, 0.0, 0.0, 1.0)
        if inside and d_edge > 2.2:
            if r < 7.2:
                col = over(col, black)
            if 11.0 <= r <= 15.2:
                col = over(col, black)
        if d_edge <= 3.4:
            col = over(col, black)
        for (ax, ay, bx, by) in TICKS:
            if dist_to_segment(x, y, ax, ay, bx, by) <= 1.7:
                col = over(col, black)
        return col

    # ── Full-colour version ──
    if inside:
        col = over(col, (0.024, 0.078, 0.125, 0.92))
        if r < 22:
            glow = clamp(1 - r / 22.0) * 0.22
            col = over(col, (0.12, 0.62, 0.78, glow))
    if inside or d_edge <= 2.1:
        if d_edge <= 2.1:
            col = over(col, (0.41, 0.91, 1.0, 0.62))
    ring = clamp(1.15 - abs(r - 13.0) / 0.9)
    if ring > 0:
        col = over(col, (0.41, 0.91, 1.0, 0.55 * ring))
    # Amber segmented ring: four arcs with gaps.
    arc = ((ang + math.pi) % (math.pi / 2)) / (math.pi / 2)
    if 0.08 <= arc <= 0.92:
        amber = clamp(1.25 - abs(r - 9.6) / 1.15)
        if amber > 0:
            col = over(col, (1.0, 0.706, 0.329, 0.9 * amber))
    # Core radial gradient: white to cyan to transparent edge.
    if r < 6.4:
        t = clamp(r / 6.4)
        if t < 0.38:
            u = t / 0.38
            c = (1.0 + (0.56 - 1.0) * u, 1.0 + (0.957 - 1.0) * u, 1.0, 1.0)
        else:
            u = (t - 0.38) / 0.62
            c = (0.56 + (0.133 - 0.56) * u, 0.957 + (0.78 - 0.957) * u, 1.0, 1.0 - u * 0.85)
        col = over(col, c)
    if r < 2.6:
        col = over(col, (1.0, 1.0, 1.0, clamp(1.0 - (r - 1.4) / 1.2)))
    for (ax, ay, bx, by) in TICKS:
        tick = clamp(1.0 - (dist_to_segment(x, y, ax, ay, bx, by) - 0.35) / 0.7)
        if tick > 0:
            col = over(col, (0.55, 0.94, 1.0, 0.65 * tick))
    return col


def render(size, template=False, ss=4):
    big = size * ss
    pixels = []
    for py in range(big):
        row = []
        for px in range(big):
            x = (px + 0.5) / big * 64.0
            y = (py + 0.5) / big * 64.0
            row.append(sample_color(x, y, template=template))
        pixels.append(row)
    out = bytearray()
    for y in range(size):
        out.append(0)  # PNG filter: none
        for x in range(size):
            r = g = b = a = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    cr, cg, cb, ca = pixels[y * ss + sy][x * ss + sx]
                    r += cr * ca
                    g += cg * ca
                    b += cb * ca
                    a += ca
            n = ss * ss
            a /= n
            if a > 1e-6:
                r = (r / n) / a
                g = (g / n) / a
                b = (b / n) / a
            else:
                r = g = b = 0.0
            out.extend((
                int(clamp(r) * 255 + 0.5),
                int(clamp(g) * 255 + 0.5),
                int(clamp(b) * 255 + 0.5),
                int(clamp(a) * 255 + 0.5),
            ))
    return bytes(out)


def write_png(path, size, raw):
    def chunk(kind, data):
        c = struct.pack(">I", len(data)) + kind + data
        return c + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    with open(path, "wb") as fh:
        fh.write(png)
    print("wrote", path, size, len(png), "bytes")


write_png(os.path.join(OUT, "icon.png"), 256, render(256))
write_png(os.path.join(OUT, "tray.png"), 32, render(32))
write_png(os.path.join(OUT, "trayTemplate.png"), 16, render(16, template=True))
write_png(os.path.join(OUT, "trayTemplate@2x.png"), 32, render(32, template=True))
