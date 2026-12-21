# 0xTerm icon — concept exploration and selection

Direction: **Junction / 0xTerm Wayfinding** (ink surfaces, signal teal,
signal coral, warm paper). Three distinct concepts were drawn as SVG and
rendered at 512/64/32/16 px in `concepts/` and `renders/`:

1. **A · Junction Prompt (selected)** — `a-junction-prompt.svg`. Bold
   teal terminal chevron, coral cursor block, and a deep-teal transit
   route with a paper station node threading underneath. It reads as
   "terminal" at first glance and "engineered route map" on inspection.
2. **B · Split Route** — `b-split-route.svg`. Two service-coloured
   diagonal strokes converge into a chevron with two paper stations.
   Distinctive but the diagonal split reads more like a generic letter K.
3. **C · Hex Cursor** — `c-hex-cursor.svg`. Prompt inside a hexagonal
   station plate with a teal keyline. Strong at large sizes but the
   hexagon adds visual weight and becomes noisy below 24 px.

**Selected: A · Junction Prompt.** It has the cleanest silhouette at
16 px, keeps the terminal chevron unmistakable, and carries the route /
station motif without extra containers. Small sizes (16/24/32 px) use
`0xterm-small.svg`, which removes the thin route line, widens the
chevron and enlarges the cursor so the mark stays crisp in the taskbar
and title bar. Large sizes use the full master `assets/icons/0xterm.svg`.

Palette: ink tile `#101B23 → #070B10`, chevron `#63F2E0 → #2AD4C0 →
#16B4A2`, cursor `#FF8468 → #FF6B4A`, route `#0B756C`, station node
`#F1ECE0`. Tile corner radius 220/1024 with transparent exterior.
See `contact-sheet.png` and `zoom-sheet.png` for the visual comparison.
