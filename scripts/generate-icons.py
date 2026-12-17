#!/usr/bin/env python3
"""Generate the 0xTerm icon set (PNG, SVG, ICO, ICNS) with no dependencies."""
from __future__ import annotations

import math
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "icons"

MINT = (97, 222, 193)
MINT_LIGHT = (176, 245, 226)
BG_TOP = (11, 18, 32)
BG_BOTTOM = (24, 38, 68)


def mix(a, b, t):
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
    return tuple(int(round(dst[i] * (1 - alpha) + src[i] * alpha)) for i in range(3))


def raster(size=1024):
    pixels = bytearray(size * size * 4)
    scale = size / 1024.0
    for py in range(size):
        y = (py + 0.5) / scale
        for px in range(size):
            x = (px + 0.5) / scale
            # Background tile: rounded square with subtle vertical gradient.
            bg_d = rounded_rect_sdf(x, y, 512, 512, 492, 492, 196)
            alpha = coverage(bg_d)
            if alpha <= 0:
                continue
            color = mix(BG_TOP, BG_BOTTOM, y / 1024.0)
            # Faint inner plate gives the glyph more depth.
            plate_d = rounded_rect_sdf(x, y, 512, 512, 390, 334, 96)
            if plate_d < 0:
                color = mix(color, (34, 52, 86), coverage(-plate_d) * 0.45)
            # Mint border ring.
            ring_d = abs(rounded_rect_sdf(x, y, 512, 512, 462, 462, 180)) - 16
            ring = coverage(ring_d)
            if ring > 0:
                color = mix(color, MINT, ring)
            # Prompt chevron ">".
            chevron = min(
                segment_distance(x, y, 326, 322, 512, 512),
                segment_distance(x, y, 512, 512, 326, 702),
            ) - 48
            c = coverage(chevron)
            if c > 0:
                color = mix(color, MINT_LIGHT, c)
            # Cursor underscore "_".
            cursor_d = rounded_rect_sdf(x, y, 664, 676, 104, 28, 24)
            c = coverage(cursor_d)
            if c > 0:
                color = mix(color, MINT, c)
            idx = (py * size + px) * 4
            pixels[idx : idx + 4] = bytes((*color, int(round(alpha * 255))))
    return pixels


def png_bytes(size, pixels):
    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    raw = bytearray()
    stride = size * 4
    for row in range(size):
        raw.append(0)
        raw.extend(pixels[row * stride : (row + 1) * stride])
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
            out[o : o + 4] = bytes(
                (r // area, g // area, b // area, a // area)
            )
    return bytes(out)


def svg_text():
    return """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#0b1220"/>
      <stop offset="1" stop-color="#182644"/>
    </linearGradient>
  </defs>
  <rect x="20" y="20" width="984" height="984" rx="196" fill="url(#bg)"/>
  <rect x="122" y="178" width="780" height="668" rx="96" fill="#223456" opacity="0.45"/>
  <rect x="50" y="50" width="924" height="924" rx="180" fill="none" stroke="#61dec1" stroke-width="32"/>
  <path d="M326 322 L512 512 L326 702" fill="none" stroke="#b0f5e2" stroke-width="96" stroke-linecap="round" stroke-linejoin="round"/>
  <rect x="560" y="648" width="208" height="56" rx="24" fill="#61dec1"/>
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
    master_size = 1024
    master = raster(master_size)
    pngs = {}
    for size in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        data = png_bytes(size, box_downsample(master, master_size, size))
        pngs[size] = data
        (OUT / f"0xterm-{size}.png").write_bytes(data)
    (OUT / "0xterm.svg").write_text(svg_text(), encoding="utf-8")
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
