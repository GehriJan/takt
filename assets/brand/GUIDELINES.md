# takt — Logo Guidelines

## 1. The logo
- **Idea**: *Taktstrich* — a minimal sheet-music start-repeat barline (`||:`) with quantized square repeat pips (literally *"loop the Takt"*), paired with bespoke modular lowercase `takt` lettering.
- **Versions**:
  - **Horizontal** (`720 × 256`) — primary mark for README headers, docs navbars, and wide banners.
  - **Stacked** (`400 × 360`) — for square cards, social previews, stickers, and centred splash blocks.
  - **Symbol-only** (`256 × 256`) — for favicons, app icons, avatars, and tight UI badges.
  - **Wordmark-only** (`480 × 200`) — when the `||:` symbol already appears nearby.
- **Files** (under `assets/brand/`):
  - `master/` — canonical vector masters (zero `<text>`, zero strokes, 100% outlined paths) for light and dark surfaces, plus `takt-symbol-small.svg` (16–32 px cut), `takt-favicon-tile.svg` (white rounded tile), and `takt-symbol-white-thinned.svg` (irradiation-compensated reversed white).
  - `variants/` — one-colour black, white, and brand-mono (`#E8501A`) SVGs + transparent PNGs (`512`, `800`, `1200` px) + white-background app icon (`takt-symbol-app-icon.svg`).
  - `web-icons/` — complete favicon/PWA set on white rounded tile (`favicon.ico`, `favicon.svg`, `favicon-16/32/48.png`, `apple-touch-icon.png`, `icon-192/512.png`, `maskable-512.png`, `site.webmanifest`, `head-snippet.html`).
  - `banners/` — ready-to-embed `960 × 280` GitHub README hero banners (`takt-banner-light.svg` and `takt-banner-dark.svg`).
  - `presentation/` — interactive HTML presentation board (`presentation-board.html`) with README, docs site, browser-tab, terminal, app-icon, and social mockups, plus `takt-kit-overview.png`.

---

## 2. Clear space
Keep a clear zone of at least **1 × `p`** around the logo on all sides, where **`p`** is the width of one square repeat pip (`44` units on the `256`-tall horizontal/symbol master). The zone scales proportionally with the logo — never use a fixed pixel distance.

---

## 3. Minimum size
| Version | Screen | Print | Notes |
|---|---|---|---|
| Horizontal lockup | `96 px` wide | `24 mm` wide | Below `96 px`, switch to symbol-only |
| Stacked lockup | `72 px` wide | `18 mm` wide | — |
| Wordmark only | `64 px` wide | `16 mm` wide | — |
| Symbol only | `16 px` square | `6 mm` square | Use `web-icons/favicon.svg` or `master/takt-symbol-small.svg` at `16–32 px` |

---

## 4. Colour

The mark splits cleanly into **two semantic roles**: architectural **Structure** (`||` barlines + `takt` wordmark) and **Pulse** (`:` square repeat pips).

| Surface | Role | Name | HEX | RGB | CMYK (approx.) | Pantone (approx.) | Contrast |
|---|---|---|---|---|---|---|---|
| Light (`#FFFFFF`) | Structure | Matte Charcoal | `#141414` | `20, 20, 20` | `0 / 0 / 0 / 95` | Black 6 C | `18.5 : 1` |
| Light (`#FFFFFF`) | Pulse | Braun Signal Orange | `#E8501A` | `232, 80, 26` | `0 / 78 / 95 / 0` | 1655 C | `3.6 : 1` |
| Dark (`#141414`) | Structure | Off-White | `#F5F4F0` | `245, 244, 240` | — | — | `16.9 : 1` |
| Dark (`#141414`) | Pulse | Bright Signal Orange | `#F05A22` | `240, 90, 34` | — | — | `5.5 : 1` |

**Approved logo / background pairs**:
- Light backgrounds (`#FFFFFF`, `#F5F4F0`): `*-light.svg`, `*-black.svg`, or `*-mono-e8501a.svg`.
- Dark backgrounds (`#141414`, near-black): `*-on-dark.svg` or `takt-symbol-white-thinned.svg` (thinned `−4%` to counter white-on-dark irradiation).
- App icons, docks, browser tabs, and busy backgrounds: `web-icons/favicon.svg` or `variants/takt-symbol-app-icon.svg` (white `#FFFFFF` rounded-square tile with `#141414` barlines and `#E8501A` repeat pips).

---

## 5. Quick drop-in snippets

### GitHub README (auto-switches Light / Dark)
```html
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/banners/takt-banner-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/banners/takt-banner-light.svg">
    <img alt="takt — sample-accurate TUI &amp; CLI metronome" src="assets/brand/banners/takt-banner-light.svg" width="640">
  </picture>
</p>
```

### Docs site favicons
Copy everything in `assets/brand/web-icons/` into your docs site's static/public root and paste `assets/brand/web-icons/head-snippet.html` into `<head>`.

---

## 6. Brand typography (beyond the logo)
The `takt` wordmark itself is **custom geometric path artwork** — never recreate it by typing a font. For documentation and web pages around the mark:
- **UI & headings**: *Inter* or *IBM Plex Sans* (SIL OFL) — clean neo-grotesque / German-Swiss clarity.
- **Code, BPM readouts & terminal blocks**: *JetBrains Mono* or *IBM Plex Mono* (SIL OFL).
- **Web fallback**: `system-ui, -apple-system, sans-serif` / `ui-monospace, SFMono-Regular, Menlo, monospace`.

---

## 7. Don'ts
- Don't uppercase or title-case the logo (`TAKT`, `Takt`) — the mark is always strictly lowercase `takt`.
- Don't stretch, squash, tilt, or add drop shadows, outlines, glows, or gradients.
- Don't recolour outside the approved palette or tint the two repeat pips different colours unless animating an active beat state in software UI.
- Don't rearrange or rescale the symbol relative to the wordmark inside a lockup.
- Don't place the uncontained light-mode mark on dark or busy backgrounds.

---

## 8. Handover & verification notes
- **Vector hygiene**: All master SVGs passed `svg_audit.py` with zero `<text>` elements, zero embedded rasters, zero filters, zero gradients, and zero strokes.
- **Visual verification**: Rendered and inspected via `rsvg-convert` at `16`, `32`, `48`, `512`, and `1200 px` on light and dark grounds.
- **Open items**: Run a trademark / reverse-image clearance check before registering commercially, and proof Pantone swatches on physical stock before print runs.
