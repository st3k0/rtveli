# Rtveli's website

The pages that say what Rtveli is: a home page that follows one task from your message to the
merge, and a "Get Rtveli" page. Built with [TanStack Start](https://tanstack.com/start) (React,
Vite, TypeScript), styled with Tailwind, and written out as plain HTML at build time, so any static
host can serve it.

It wears the app's own dark theme, so it looks like the app it describes: the same greys and grape
accent as the web client, violet, amber and leaf, and serif headlines. Pieces of the app
(the hand-built pictures and the screenshots) sit on the page as cards, a step lighter than it.

## Run it

```sh
cd site
bun install
bun run dev         # http://localhost:4310, reloads as you edit
bun run dev:host    # the same, open to your network: a phone on the same Wi-Fi can open the
                    # "Network" address it prints
bun run build       # writes the finished site to site/dist/client, and type-checks
```

[Bun](https://bun.sh) installs the packages and runs the scripts; Vite itself runs on Node, 22.12
or later. To look at the finished site as a host would serve it:
`python3 -m http.server -d dist/client 4311`.

## Where things are

| File | Job |
| --- | --- |
| `src/routes/` | One file per page: `index.tsx` (home), `get.tsx`, and `$.tsx` for an address that is no page (written out as `404.html`); `__root.tsx` wraps them in the header and footer. |
| `src/components/` | The sections of the pages: `Hero.tsx` (the opening), `Task.tsx` (the vine and its six stops), `More.tsx` (the ruled list with its screenshot), `Sections.tsx` (what it runs on, price, team, questions, platforms). `pieces.tsx` holds the hand-built pieces of the app. |
| `src/content.ts` | Words and facts used in more than one place: the name's meaning, providers (and which have been tried with a real sign-in), the "what else" list, platforms, questions, and the contact address. |
| `src/styles.css` | Tailwind, the site's colours and typefaces as theme tokens, and the headline font. |
| `src/shots.json` | The screenshots the pages show, with their alt text and size. |
| `src/looks.ts` | The agents' shapes and colours. |
| `scripts/assets.mjs` | Runs whenever Vite starts, for `dev` and `build`; see below. |

## Pictures come from the app

The site keeps no pictures of its own in git.

- **Screenshots** are the app's reference shots in `docs/shots/`. `scripts/assets.mjs` copies the
  ones named in `src/shots.json` into `public/shots/`, and stops the build if one is missing or
  its size isn't the one written there. To show another shot, add it to `src/shots.json`. When a
  screen changes and its shot is rendered again, the site has the new one at its next build.
  Render a shot at the size `src/shots.json` gives it, halved for points: most are the default
  window, but `phones` is taller (`--snap docs/shots/phones.png --scene phones --size 1240x900`).
- **The logo** is copied from `assets/logo/`: the mark drawn for dark backgrounds, and the app icon
  for the tab.
- **Agents' avatars** are drawn by `src/components/Avatar.tsx` from `src/looks.ts`, where
  `SHAPES`, `SHADING`, `EYE_LINE` and `SWATCHES` are copies of the ones in
  `crates/rtveli-server/src/web/app.js`. The script compares them and stops the build, naming the
  one that differs, so an agent looks the same here as in the app.

The hand-built pieces in `pieces.tsx` use the app's own words (as in its screenshots). When the
app's words change, change them there.

The headline typeface is Fraunces (Open Font License), installed as the package
`@fontsource-variable/fraunces` and served from the site itself: the pages ask no other site for
anything.

## The Contact button

`CONTACT` in `src/content.ts` is `null`, so no Contact button shows. Set it to an address
(`"mailto:hello@example.com"`) or a link, and the button appears in the opening, the phone menu,
the team section, under the list of platforms, on the Get Rtveli page and in the footer.

## Put it online

The repository holds no host's settings; set these in the host's project settings:

| Setting | Value |
| --- | --- |
| Install command | `cd site && bun install --frozen-lockfile` |
| Build command | `cd site && bun run build` |
| Output folder | `site/dist/client` |
| Root folder | the repository's root (leave it empty) |

The build needs the whole repository, not only `site/`, because the pictures come from
`docs/shots/` and `assets/logo/`.

The build writes the Get Rtveli page as `get/index.html` and a `404.html`, which static hosts
serve at `/get` and for missing pages without extra settings.

On Vercel, choose "Other" as the framework preset, and turn on the override for each command and
the output folder in Build and Output Settings.
