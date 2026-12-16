# NEXUS logo: "Rotor"

The mark is an N made of two identical halves, one light and one dark, each turned
180° into the other on a blue disc. An N can't be mirrored left to right (it turns
into И), but it looks the same upside down, so the light and dark themes are exact
reflections of each other through the centre. Chosen by the owner on 2026-12-08
(concept N4 in `concepts/`).

## Colours

| Token        | Hex       | Use                                   |
|--------------|-----------|---------------------------------------|
| Mirror blue  | `#2F7DFF` | the disc; the brand accent            |
| Paper        | `#F2F3F6` | light half                            |
| Ink          | `#14161D` | dark half                             |
| Blue on dark | `#4C8DFF` | glyph half on dark backgrounds only   |

## Which file goes where

| File (`svg/`)              | Background             | Use                                         |
|----------------------------|------------------------|---------------------------------------------|
| `nexus-logo.svg`           | any (light or dark)    | master: app icon, setup, about, README      |
| `nexus-logo-small.svg`     | any                    | 16–48 px: tray, favicon, taskbar            |
| `nexus-glyph-on-light.svg` | white / light UI       | bare N, no disc (blue + ink halves)         |
| `nexus-glyph-on-dark.svg`  | black / dark UI        | bare N, no disc (paper + blue halves)       |
| `nexus-mono-black.svg`     | light, one-colour      | print, stamps, embossing                    |
| `nexus-mono-white.svg`     | dark, one-colour       | Windows monochrome tray, overlays on photos |

The blue disc works on both white and black, so use the master unless there is a reason not to.
The bare glyphs are for places where a disc looks heavy, such as inline next to text.

**Small sizes:** at 48 px and below, use `nexus-logo-small.svg` (or its PNGs). It has
heavier stems and a wider centre gap so the two halves still read as two at 16 px.

## Minimum size

- Master disc: 48 px (use the small cut below that).
- Small cut: 16 px.
- Bare glyph: 20 px tall.

## Clear space

Keep empty space around the disc equal to **one quarter of its diameter** on every side
(a 128 px disc gets 32 px). Don't put text or other marks inside that space.

## Don't

- Don't recolour the halves or swap which half is light. The light half is the top-left one.
- Don't put the master on a blue background close to `#2F7DFF`; use the mono white version there.
- Don't rotate, stretch, outline or add shadows to the mark (the intro animation's glow is the exception).

## PNG exports (`png/`)

Same names and sizes as `src-tauri/icons/`: `32x32`, `64x64`, `128x128`, `128x128@2x`,
`icon.png` (512), the `Square*Logo` set, `StoreLogo` and `tray.png` (32). Also `icon-1024.png`,
`16x16`, `24x24`, `48x48`, and `extras/` (glyphs, mono, monochrome tray icons).
All are transparent PNGs. Sizes of 48 px and below come from the small cut.

**The app's real icons in `src-tauri/icons/` have not been replaced.** When the owner approves,
run `npx tauri icon design/logo/png/icon-1024.png` from the repo to regenerate every icon,
including `icon.ico` and `icon.icns`. Then copy `png/tray.png` over the generated tray icon, because
the tray needs the small cut.

## Intro animation (`animation/`)

A 6-second cinematic intro for the installer and first-run setup:

1. A blue ring traces the disc outline.
2. The disc blooms from the centre.
3. The two halves fly in spinning, always exact point reflections of each other, and lock with a small overshoot.
4. A shockwave and a glint run across the disc.
5. The logo rises, a mirror line draws across, and "NEXUS" sharpens into place above its own reflection.

| File                              | What                                                    |
|-----------------------------------|---------------------------------------------------------|
| `nexus-intro.html`                | live SVG version; plays on load, `?theme=light`         |
| `nexus-intro-dark.mp4` / `.webm`  | 1920×1080, 60 fps, 6 s, dark background                 |
| `nexus-intro-light.mp4` / `.webm` | same, light background                                  |
| `nexus-intro-*-poster.png`        | final frame, for a still or a `<video poster>`          |

The setup screen (`frontend/setup.html`, React) can play the WebM in a `<video autoplay muted playsinline>`
or reuse the live HTML version. The live version also honours reduced motion: with that setting
on, it shows the final frame. The NSIS installer can't play video; its `header.bmp` / `sidebar.bmp`
can be redrawn from `png/icon-1024.png`. None of this is wired into the app yet.

## Rebuilding

`tools/cdp-render.mjs` drives the installed Microsoft Edge in headless mode (no npm packages):

```powershell
node design/logo/tools/cdp-render.mjs icons design/logo/png
```

```powershell
node design/logo/tools/cdp-render.mjs frames dark 60 <frames-folder>
```

Then encode the frames with ffmpeg:
`ffmpeg -framerate 60 -i <frames-folder>/f%04d.png -c:v libx264 -crf 16 -pix_fmt yuv420p out.mp4`.
PNG sizes are listed in `tools/icon-jobs.json`.
