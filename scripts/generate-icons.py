#!/usr/bin/env python3
"""Generate the 0xTerm "Null Void" icon set (PNG, SVG, ICO, ICNS) with no deps.

The mark is an "empty-set aperture": a cream zero ring cut by a signal-red
diagonal blade on a deep ink tile. All shapes are rendered analytically with
signed-distance functions so the result is deterministic and resolution
independent; the vector masters in this directory carry the same geometry.
"""
from __future__ import annotations

import math
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"

INK_TOP = (16, 20, 28)
INK_BOTTOM = (6, 9, 15)
EDGE = (42, 51, 65)
RING_HI = (255, 255, 255)
RING_LO = (200, 212, 226)
SIGNAL_HI = (255, 77, 103)
SIGNAL = (255, 48, 79)
SIGNAL_LO = (185, 28, 56)
TILE = (10, 13, 19)


def mix(a, b, t):
    t = max(0.0, min(1.0, t))
    return tuple(int(round(a[i] + (b[i] - a[i]) * t)) for i in range(3))


def rounded_rect_sdf(x, y, cx, cy, hw, hh, radius):
    qx = abs(x - cx) - (hw - radius)
    qy = abs(y - cy) - (hh - radius)
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - radius


def segment_distance(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    denom = vx * vx + vy * vy
    t = 0.0 if denom == 0 else max(0.0, min(1.0, (wx * vx + wy * vy) / denom))
    return math.hypot(px - (ax + t * vx), py - (ay + t * vy))


def coverage(distance):
    # Analytic antialiasing over one pixel centred at the sample point.
    return max(0.0, min(1.0, 0.5 - distance))


def blend(dst, src, alpha):
    return tuple(dst[i] * (1 - alpha) + src[i] * alpha for i in range(3))


def raster(size=1024, small=False):
    pixels = bytearray(size * size * 4)
    px_scale = 1024.0 / size
    # Geometry: (ring radius, ring half stroke, slash half width, slash inset)
    if small:
        ring_r, ring_h, slash_hw, slash_a, slash_b = 252.0, 78.0, 68.0, 190.0, 834.0
        tile_inset, tile_r, border = 0.0, 232.0, False
        gap_hw = slash_hw + 36.0
    else:
        ring_r, ring_h, slash_hw, slash_a, slash_b = 252.0, 58.0, 54.0, 232.0, 792.0
        tile_inset, tile_r, border = 24.0, 210.0, True
        gap_hw = slash_hw + 42.0
    sa, sb = slash_a, slash_b
    for py in range(size):
        y = (py + 0.5) * px_scale
        for px in range(size):
            x = (px + 0.5) * px_scale
            tile_d = rounded_rect_sdf(
                x, y, 512.0, 512.0, 512.0 - tile_inset, 512.0 - tile_inset, tile_r
            )
            alpha = coverage(tile_d)
            if alpha <= 0:
                continue
            # Deep ink tile with a subtle diagonal gradient and signal glow.
            color = mix(INK_TOP, INK_BOTTOM, (x + y) / 2048.0)
            if not small:
                glow = max(
                    0.0, 1.0 - math.hypot(x - 706.0, y - 700.0) / 520.0
                ) ** 2
                color = blend(color, SIGNAL_LO, glow * 0.20)
                border_d = abs(
                    rounded_rect_sdf(x, y, 512.0, 512.0, 462.0, 462.0, 198.0)
                ) - 7.0
                b = coverage(border_d)
                if b > 0:
                    color = blend(color, EDGE, b)
            # Zero ring, masked by a diagonal channel so the red blade floats.
            ring_d = abs(math.hypot(x - 512.0, y - 512.0) - ring_r) - ring_h
            gap_d = segment_distance(x, y, sa, 1024.0 - sa, sb, 1024.0 - sb) - gap_hw
            ring_shape = max(ring_d, -gap_d)
            r_cov = coverage(ring_shape)
            if r_cov > 0:
                ring_col = mix(RING_HI, RING_LO, (x + y) / 2048.0)
                color = blend(color, ring_col, r_cov)
            # Signal-red blade through the void.
            slash_d = (
                segment_distance(x, y, sa, 1024.0 - sa, sb, 1024.0 - sb) - slash_hw
            )
            s_cov = coverage(slash_d)
            if s_cov > 0:
                t = ((x - sa) + ((1024.0 - sa) - y)) / (2.0 * (sb - sa))
                blade = mix(SIGNAL_LO, SIGNAL_HI, 0.35 + 0.65 * t)
                color = blend(color, blade, s_cov)
            o = (py * size + px) * 4
            pixels[o : o + 4] = bytes(
                (
                    int(round(color[0])),
                    int(round(color[1])),
                    int(round(color[2])),
                    int(round(alpha * 255)),
                )
            )
    return bytes(pixels)


def chunk(kind, data):
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    )


def png_bytes(size, rgba):
    stride = size * 4 + 1
    raw = bytearray(stride * size)
    for row in range(size):
        raw[row * stride] = 0
        raw[row * stride + 1 : (row + 1) * stride] = rgba[row * size * 4 : (row + 1) * size * 4]
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def box_downsample(master, master_size, target):
    if target == master_size:
        return bytes(master)
    factor = master_size // target
    out = bytearray(target * target * 4)
    area = factor * factor
    for y in range(target):
        for x in range(target):
            r = g = b = a = 0
            for dy in range(factor):
                base = ((y * factor + dy) * master_size + x * factor) * 4
                for dx in range(factor):
                    i = base + dx * 4
                    r += master[i]
                    g += master[i + 1]
                    b += master[i + 2]
                    a += master[i + 3]
            o = (y * target + x) * 4
            out[o : o + 4] = bytes((r // area, g // area, b // area, a // area))
    return bytes(out)


def svg_master(small=False):
    if small:
        return """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <linearGradient id="ring" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#C8D4E2"/>
    </linearGradient>
    <linearGradient id="blade" x1="1" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#FF4D67"/>
      <stop offset="0.5" stop-color="#FF304F"/>
      <stop offset="1" stop-color="#B91C38"/>
    </linearGradient>
    <mask id="cut">
      <rect width="1024" height="1024" fill="#fff"/>
      <line x1="190" y1="834" x2="834" y2="190" stroke="#000" stroke-width="208" stroke-linecap="round"/>
    </mask>
  </defs>
  <rect width="1024" height="1024" rx="232" fill="#0A0D13"/>
  <circle cx="512" cy="512" r="252" fill="none" stroke="url(#ring)" stroke-width="156" mask="url(#cut)"/>
  <line x1="190" y1="834" x2="834" y2="190" stroke="url(#blade)" stroke-width="136" stroke-linecap="round"/>
</svg>
"""
    return """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#10141C"/>
      <stop offset="1" stop-color="#06090F"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.69" cy="0.68" r="0.51">
      <stop offset="0" stop-color="#B91C38" stop-opacity="0.20"/>
      <stop offset="1" stop-color="#B91C38" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="ring" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#C8D4E2"/>
    </linearGradient>
    <linearGradient id="blade" x1="1" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#FF4D67"/>
      <stop offset="0.5" stop-color="#FF304F"/>
      <stop offset="1" stop-color="#B91C38"/>
    </linearGradient>
    <mask id="cut">
      <rect width="1024" height="1024" fill="#fff"/>
      <line x1="232" y1="792" x2="792" y2="232" stroke="#000" stroke-width="192" stroke-linecap="round"/>
    </mask>
  </defs>
  <rect x="24" y="24" width="976" height="976" rx="210" fill="url(#tile)"/>
  <rect x="24" y="24" width="976" height="976" rx="210" fill="url(#glow)"/>
  <rect x="38" y="38" width="948" height="948" rx="198" fill="none" stroke="#2A3341" stroke-width="14"/>
  <circle cx="512" cy="512" r="252" fill="none" stroke="url(#ring)" stroke-width="116" mask="url(#cut)"/>
  <line x1="232" y1="792" x2="792" y2="232" stroke="url(#blade)" stroke-width="108" stroke-linecap="round"/>
</svg>
"""


def write_ico(path, images):
    entries = []
    payload = bytearray()
    offset = 6 + 16 * len(images)
    for size, data in images:
        entries.append(
            struct.pack(
                "<BBBBHHII",
                0 if size >= 256 else size,
                0 if size >= 256 else size,
                0,
                0,
                1,
                32,
                len(data),
                offset,
            )
        )
        payload.extend(data)
        offset += len(data)
    header = struct.pack("<HHH", 0, 1, len(images))
    path.write_bytes(header + b"".join(entries) + payload)


def write_icns(path, chunks):
    body = bytearray()
    for kind, data in chunks:
        body.extend(kind)
        body.extend(struct.pack(">I", len(data) + 8))
        body.extend(data)
    path.write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    master = raster(1024, small=False)
    small = raster(1024, small=True)
    pngs = {}
    for size in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        src = small if size <= 32 else master
        data = png_bytes(size, box_downsample(src, 1024, size))
        pngs[size] = data
        (OUT / f"0xterm-{size}.png").write_bytes(data)
    (OUT / "0xterm.svg").write_text(svg_master(False), encoding="utf-8")
    (OUT / "0xterm-small.svg").write_text(svg_master(True), encoding="utf-8")
    write_ico(
        OUT / "0xterm.ico",
        [(size, pngs[size]) for size in (16, 24, 32, 48, 64, 128, 256)],
    )
    write_icns(
        OUT / "0xterm.icns",
        [
            (b"icp4", pngs[16]),
            (b"icp5", pngs[32]),
            (b"icp6", pngs[64]),
            (b"ic07", pngs[128]),
            (b"ic08", pngs[256]),
            (b"ic09", pngs[512]),
            (b"ic10", pngs[1024]),
            (b"ic11", pngs[32]),
            (b"ic12", pngs[64]),
            (b"ic13", pngs[256]),
            (b"ic14", pngs[512]),
        ],
    )
    print(f"Wrote icons to {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    sys.exit(main())
