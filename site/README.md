# Rtveli's website

The pages that say what Rtveli is: a home page and a "Get Rtveli" page. Built with
[TanStack Start](https://tanstack.com/start) (React, Vite, TypeScript), styled with Tailwind, and
written out as plain HTML at build time, so any static host can serve it.

## Run it

```sh
cd site
npm install
npm run dev      # http://localhost:4310, reloads as you edit
npm run build    # writes the finished site to site/dist/client, and type-checks
```

Node 22.12 or later. To look at the finished site as a host would serve it:
`python3 -m http.server -d dist/client 4311`.

## Where things are

| File | Job |
| --- | --- |
| `src/routes/` | One file per page: `index.tsx` (home), `get.tsx`, and `$.tsx` for an address that is no page (written out as `404.html`); `__root.tsx` wraps them in the header and footer. |
| `src/components/` | The sections of the pages. `Features.tsx` holds the grid of cards and their hand-built pictures. |
| `src/content.ts` | Words used in more than one place: providers, platforms, questions, and the contact address. |
| `src/styles.css` | Tailwind and the site's colours, as theme tokens. |
| `src/shots.json` | The screenshots the pages show, with their alt text and size. |
| `src/looks.ts` | The agents' shapes and colours. |
| `scripts/assets.mjs` | Runs before `dev` and `build`; see below. |

## Pictures come from the app

The site keeps no pictures of its own in git.

- **Screenshots** are the app's reference shots in `docs/shots/`. `scripts/assets.mjs` copies the
  ones named in `src/shots.json` into `public/shots/`, and stops the build if one is missing or
  its size isn't the one written there. To show another shot, add it to `src/shots.json`. When a
  screen changes and its shot is rendered again, the site has the new one at its next build.
- **The logo** is copied from `assets/logo/`.
- **Agents' avatars** are drawn by `src/components/Avatar.tsx` from `src/looks.ts`, where
  `SHAPES`, `EYE_LINE` and `SWATCHES` are copies of the ones in
  `crates/rtveli-server/src/web/app.js`. The script compares them and stops the build, naming the
  one that differs, so an agent looks the same here as in the app.

The hand-built pictures in `Features.tsx` and `Handoff.tsx` use the app's own words (as in its
screenshots). When the app's words change, change them there.

## The Contact button

`CONTACT` in `src/content.ts` is `null`, so no Contact button shows. Set it to an address
(`"mailto:hello@example.com"`) or a link, and the button appears in the hero, the phone menu, the
team section, beside the questions, on the Get Rtveli page, in the closing section and in the
footer.

## Put it online

The repository's `vercel.json` already says how to install, build and serve the site.

**Vercel:** Add New → Project, import this repository, and accept the defaults. Every push to
`main` that touches `site/`, `docs/shots/`, `assets/logo/` or `vercel.json` deploys; others are
skipped.

**Netlify, Cloudflare Pages or another static host:** use these settings.

| Setting | Value |
| --- | --- |
| Install command | `npm --prefix site ci` |
| Build command | `npm --prefix site run build` |
| Output folder | `site/dist/client` |

The build needs the whole repository, not only `site/`, because the pictures come from
`docs/shots/` and `assets/logo/`.
