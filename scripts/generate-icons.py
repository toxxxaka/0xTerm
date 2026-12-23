#!/usr/bin/env python3
"""Generate 0xTerm identity assets from original.png (owner reference).

Requires Pillow (available in the QA python env). Produces:
  assets/icons/0xterm-master.png (transparent head master)
  assets/icons/0xterm-{16..1024}.png, 0xterm.ico, 0xterm.icns, SVGs
  assets/branding/mascot.png, mascot-full.png, 0xterm-wordmark.{png,svg}
"""
from __future__ import annotations
import base64, io, math, struct, sys
from collections import deque
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "assets" / "icons"
BRAND = ROOT / "assets" / "branding"
SRC = ROOT / "original.png"

BLUE = (84, 139, 255)
PALE = (229, 234, 243)
NAVY_TOP = (30, 43, 68)
NAVY_BOTTOM = (10, 15, 25)


def unpremultiply_resize(im, size):
    """Resize RGBA with premultiplied alpha to avoid white/black edge halos."""
    w, h = im.size
    if (w, h) == (size, size):
        return im.copy()
    rgb = Image.new("RGB", (w, h))
    alpha = im.getchannel("A")
    px = im.load(); rp = rgb.load()
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            rp[x, y] = (r * a // 255, g * a // 255, b * a // 255)
    rgb_r = rgb.resize((size, size), Image.LANCZOS)
    a_r = alpha.resize((size, size), Image.LANCZOS)
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    op = out.load(); rr = rgb_r.load(); ar = a_r.load()
    for y in range(size):
        for x in range(size):
            a = ar[x, y]
            if a <= 0:
                continue
            r, g, b = rr[x, y]
            op[x, y] = (min(255, r * 255 // a), min(255, g * 255 // a), min(255, b * 255 // a), a)
    return out


def extract(crop, boost_rim=False):
    """High-quality matte against the white reference background.

    1. Flood-fill pure/near-white background connected to the border.
    2. Keep only the largest connected foreground component (drops isolated
       speckles/dust).
    3. For the 2-pixel boundary band around the silhouette, recover straight
       alpha by un-blending the known white matte (O = a*C + (1-a)*W) instead
       of retaining white-blended fringe pixels. Interior pixels (including the
       intentional light eyes) stay fully opaque and untouched.
    """
    im = crop.convert("RGB")
    w, h = im.size
    px = im.load()

    def dist_white(x, y):
        r, g, b = px[x, y]
        return max(255 - r, 255 - g, 255 - b)

    bg = bytearray(w * h)
    q = deque()
    for x in range(w):
        for y in (0, h - 1):
            if dist_white(x, y) <= 10 and not bg[y * w + x]:
                bg[y * w + x] = 1; q.append((x, y))
    for y in range(h):
        for x in (0, w - 1):
            if dist_white(x, y) <= 10 and not bg[y * w + x]:
                bg[y * w + x] = 1; q.append((x, y))
    while q:
        x, y = q.popleft()
        for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
            if 0 <= nx < w and 0 <= ny < h and not bg[ny * w + nx] and dist_white(nx, ny) <= 10:
                bg[ny * w + nx] = 1
                q.append((nx, ny))

    # Largest connected foreground component.
    seen = bytearray(w * h)
    best = []
    for y in range(h):
        for x in range(w):
            if bg[y * w + x] or seen[y * w + x]:
                continue
            comp = []
            dq = deque([(x, y)])
            seen[y * w + x] = 1
            while dq:
                cx, cy = dq.popleft()
                comp.append((cx, cy))
                for nx, ny in ((cx - 1, cy), (cx + 1, cy), (cx, cy - 1), (cx, cy + 1)):
                    if 0 <= nx < w and 0 <= ny < h and not bg[ny * w + nx] and not seen[ny * w + nx]:
                        seen[ny * w + nx] = 1
                        dq.append((nx, ny))
            if len(comp) > len(best):
                best = comp
    keep = bytearray(w * h)
    for x, y in best:
        keep[y * w + x] = 1

    # Boundary band = foreground pixels within 2 px of background/outside.
    band = bytearray(w * h)
    for y in range(h):
        for x in range(w):
            if not keep[y * w + x]:
                continue
            near = False
            for dy in (-2, -1, 0, 1, 2):
                for dx in (-2, -1, 0, 1, 2):
                    nx, ny = x + dx, y + dy
                    if nx < 0 or ny < 0 or nx >= w or ny >= h or not keep[ny * w + nx]:
                        near = True
                        break
                if near:
                    break
            if near:
                band[y * w + x] = 1

    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    op = out.load()
    for y in range(h):
        for x in range(w):
            i = y * w + x
            if not keep[i]:
                continue
            r, g, b = px[x, y]
            if not band[i]:
                op[x, y] = (r, g, b, 255)
                continue
            d = dist_white(x, y)
            a = max(0.0, min(1.0, d / 150.0))
            if a < 0.04:
                continue
            # Remove white matte contribution: C = (O - (1-a)*255) / a
            rr = int(max(0, min(255, (r - (1.0 - a) * 255.0) / a)))
            gg = int(max(0, min(255, (g - (1.0 - a) * 255.0) / a)))
            bb = int(max(0, min(255, (b - (1.0 - a) * 255.0) / a)))
            op[x, y] = (rr, gg, bb, int(round(a * 255)))
    bbox = out.getbbox()
    if bbox:
        out = out.crop(bbox)
    return out


def fit(im, size, pad_ratio=0.08, bg=None):
    target = int(size * (1 - 2 * pad_ratio))
    scale = min(target / im.width, target / im.height)
    nw, nh = max(1, int(im.width * scale)), max(1, int(im.height * scale))
    # premultiplied LANCZOS resize to avoid white/dark edge halos
    w, h = im.size
    rgb = Image.new("RGB", (w, h))
    alpha = im.getchannel("A")
    sp = im.load(); rp = rgb.load()
    for y in range(h):
        for x in range(w):
            r, g, b, a = sp[x, y]
            rp[x, y] = (r * a // 255, g * a // 255, b * a // 255)
    rgb_r = rgb.resize((nw, nh), Image.LANCZOS)
    a_r = alpha.resize((nw, nh), Image.LANCZOS)
    resized = Image.new("RGBA", (nw, nh), (0, 0, 0, 0))
    op = resized.load(); rr = rgb_r.load(); ar = a_r.load()
    for y in range(nh):
        for x in range(nw):
            a = ar[x, y]
            if a <= 0:
                continue
            r, g, b = rr[x, y]
            op[x, y] = (min(255, r * 255 // a), min(255, g * 255 // a), min(255, b * 255 // a), a)
    canvas = Image.new("RGBA", (size, size), bg or (0, 0, 0, 0))
    canvas.alpha_composite(resized, ((size - nw) // 2, (size - nh) // 2))
    return canvas


def squircle(size, top, bottom, border=(70, 108, 170, 190), radius_ratio=0.22):
    grad = Image.new("RGBA", (size, size))
    gp = grad.load()
    for y in range(size):
        t = y / max(1, size - 1)
        c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        for x in range(size):
            gp[x, y] = c
    mask = Image.new("L", (size, size), 0)
    md = ImageDraw.Draw(mask)
    r = int(size * radius_ratio)
    md.rounded_rectangle((0, 0, size - 1, size - 1), radius=r, fill=255)
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    out.paste(grad, (0, 0), mask)
    # subtle blue rim
    rim = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    rd = ImageDraw.Draw(rim)
    rd.rounded_rectangle((1, 1, size - 2, size - 2), radius=max(1, r - 1), outline=border,
                         width=max(1, size // 160))
    out.alpha_composite(rim)
    return out


def png_bytes(im):
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=True)
    return buf.getvalue()


def write_ico(path, images):
    entries, payload = [], bytearray()
    offset = 6 + 16 * len(images)
    for size, data in images:
        entries.append(struct.pack("<BBBBHHII", 0 if size >= 256 else size,
                                   0 if size >= 256 else size, 0, 0, 1, 32, len(data), offset))
        payload.extend(data); offset += len(data)
    path.write_bytes(struct.pack("<HHH", 0, 1, len(images)) + b"".join(entries) + payload)


def write_icns(path, chunks):
    body = bytearray()
    for kind, data in chunks:
        body.extend(kind); body.extend(struct.pack(">I", len(data) + 8)); body.extend(data)
    path.write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)


def tracked(draw, xy, text, font, fill, tracking):
    x, y = xy
    for ch in text:
        draw.text((x, y), ch, font=font, fill=fill)
        x += draw.textlength(ch, font=font) + tracking


def main():
    ICONS.mkdir(parents=True, exist_ok=True); BRAND.mkdir(parents=True, exist_ok=True)
    src = Image.open(SRC)
    left = extract(src.crop((200, 130, 830, 815)))
    right = extract(src.crop((1010, 90, 1600, 900)))
    # Ratio-preserving fit; heads are wider than tall.
    master = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    head = fit(left, 1024, 0.10)
    master.alpha_composite(head)
    master.save(ICONS / "0xterm-master.png", optimize=True)
    mascot_full = fit(right, 1024, 0.04)
    mascot_full.save(BRAND / "mascot-full.png", optimize=True)
    fit(right, 512, 0.04).save(BRAND / "mascot.png", optimize=True)
    fit(right, 256, 0.04).save(BRAND / "mascot-256.png", optimize=True)
    fit(right, 128, 0.035).save(BRAND / "mascot-128.png", optimize=True)
    fit(right, 64, 0.03).save(BRAND / "mascot-64.png", optimize=True)

    pngs = {}
    for size in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        small = size <= 32
        tile = squircle(size, NAVY_TOP, NAVY_BOTTOM,
                        border=(92, 140, 220, 210) if small else (78, 116, 178, 180))
        # Small sizes use the head itself larger and without a wide margin so
        # ears/eyes remain readable at taskbar scale.
        fg = fit(left, size, 0.04 if small else 0.13)
        tile.alpha_composite(fg)
        data = png_bytes(tile)
        pngs[size] = data
        (ICONS / f"0xterm-{size}.png").write_bytes(data)
    b64 = base64.b64encode((ICONS / "0xterm-1024.png").read_bytes()).decode()
    svg = ('<?xml version="1.0" encoding="UTF-8"?>\n'
           '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">\n'
           '  <!-- 0xTerm character-head icon generated from original.png by scripts/generate-icons.py -->\n'
           f'  <image width="1024" height="1024" href="data:image/png;base64,{b64}"/>\n</svg>\n')
    (ICONS / "0xterm.svg").write_text(svg, encoding="utf-8")
    (ICONS / "0xterm-small.svg").write_text(svg, encoding="utf-8")
    write_ico(ICONS / "0xterm.ico", [(s, pngs[s]) for s in (16, 24, 32, 48, 64, 128, 256)])
    write_icns(ICONS / "0xterm.icns", [(k, pngs[s]) for k, s in
        [(b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128), (b"ic08", 256),
         (b"ic09", 512), (b"ic10", 1024), (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512)]])

    # Coherent 0xTerm wordmark: one display face, identical baseline and
    # proportions; ASCII digit zero + lowercase x + capital T, no extra glyphs
    # or trailing circles.
    f_disp = ImageFont.truetype(str(ROOT / "assets/fonts/Carlito-Bold.ttf"), 150)
    W, H = 1024, 220
    wm = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(wm)
    base_y = 42
    x = 28
    def draw_text_part(text, fill, tracking=0.0):
        nonlocal x
        for ch in text:
            d.text((x, base_y), ch, font=f_disp, fill=fill)
            x += d.textlength(ch, font=f_disp) + tracking
    draw_text_part("0x", BLUE + (255,), -2.0)
    draw_text_part("Term", PALE + (255,), 0.5)
    bbox = wm.getbbox()
    if bbox:
        wm = wm.crop((0, max(0, bbox[1] - 12), min(W, bbox[2] + 28), min(H, bbox[3] + 12)))
        canvas = Image.new("RGBA", (W, 220), (0, 0, 0, 0))
        canvas.alpha_composite(wm, (0, (220 - wm.height) // 2))
        wm = canvas
    wm.save(BRAND / "0xterm-wordmark.png", optimize=True)
    svg = """<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 220" width="1024" height="220">
  <text x="28" y="178" font-family="Carlito, sans-serif" font-size="150" font-weight="700" letter-spacing="-2" fill="#548BFF">0x</text>
  <text x="252" y="178" font-family="Carlito, sans-serif" font-size="150" font-weight="700" letter-spacing="0.5" fill="#E5EAF3">Term</text>
</svg>
"""
    (BRAND / "0xterm-wordmark.svg").write_text(svg, encoding="utf-8")
    print("icons and branding generated")


if __name__ == "__main__":
    sys.exit(main())
