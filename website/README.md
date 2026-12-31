# OpenGlance product website

A static, zero-dependency bilingual site introducing OpenGlance as a local-first, open-source macOS AI meeting assistant. It covers team syncs, client calls, technical reviews, and interviews (candidate practice and interviewer follow-ups) with illustrative, synthetic examples.

The public site is deployed on Vercel at `https://openglance.zczy318.com` from a minimal staged directory (`index.html`, `docs/brand/openglance.svg`, and the 10 screenshot assets).

## Local preview

Serve from the repository root so relative asset links to `docs/brand/` and `docs/screenshots/` resolve:

```sh
python3 -m http.server 8787 --bind 127.0.0.1
```

Open `http://127.0.0.1:8787/website/`.

## Asset reuse and deployment notes

- `website/index.html` reuses `../docs/brand/openglance.svg` and `../docs/screenshots/{start,live,recap,search,tasks}-{zh,en}.png` without duplicating binary assets.
- When deploying publicly, serve the repository root (or stage `docs/brand/` and `docs/screenshots/` alongside `website/` at build time).
- Website hosting and DNS are tracked in [Issue #120](https://github.com/andrewdeng318/OpenGlance/issues/120); signed macOS installer distribution remains separate in [Issue #98](https://github.com/andrewdeng318/OpenGlance/issues/98).
- The interactive scenario card uses static synthetic text only; it does not access the microphone or call any model.
