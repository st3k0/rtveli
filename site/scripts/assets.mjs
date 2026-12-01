// Runs whenever Vite starts, for `dev` and `build` (vite.config.ts), or alone as `bun run assets`.
//
// The site keeps no pictures of its own in git: the screenshots are the app's reference shots in
// docs/shots and the logo is in assets/logo. This copies the ones the pages use into public/,
// and checks that the agents' looks drawn here are still the ones the app draws.

import { copyFileSync, existsSync, mkdirSync, openSync, readFileSync, readSync, closeSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const site = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(site, "..");
const problems = [];

// Screenshots: each one named in src/shots.json, at the size written there.
const shots = JSON.parse(readFileSync(join(site, "src/shots.json"), "utf8"));
mkdirSync(join(site, "public/shots"), { recursive: true });
for (const [name, { width, height }] of Object.entries(shots)) {
  const from = join(repo, "docs/shots", `${name}.png`);
  if (!existsSync(from)) {
    problems.push(`src/shots.json names "${name}", but docs/shots/${name}.png doesn't exist.`);
    continue;
  }
  // A PNG's width and height are the two big-endian numbers at bytes 16 and 20.
  const header = Buffer.alloc(24);
  const file = openSync(from, "r");
  readSync(file, header, 0, 24, 0);
  closeSync(file);
  const [w, h] = [header.readUInt32BE(16), header.readUInt32BE(20)];
  if (w !== width || h !== height) {
    problems.push(`docs/shots/${name}.png is ${w}×${h}, but src/shots.json says ${width}×${height}.`);
  }
  copyFileSync(from, join(site, "public/shots", `${name}.png`));
}

// The logo. The site is always dark, so it takes the drawings made for dark backgrounds: the full
// mark for the hero (whose blinking lids are placed by its 1024 box) and the small cut for the
// header, footer and the task's end. These aren't the server's files of the same names.
for (const [from, to] of [
  ["rtveli-logo-on-dark.svg", "logo.svg"],
  ["rtveli-logo-small-on-dark.svg", "logo-small.svg"],
  ["rtveli-app-icon.svg", "icon.svg"],
]) {
  copyFileSync(join(repo, "assets/logo", from), join(site, "public", to));
}

// Agents' looks: the shapes, their shading, eye lines and colours must match the web client's.
const app = readFileSync(join(repo, "crates/rtveli-server/src/web/app.js"), "utf8");
const here = readFileSync(join(site, "src/looks.ts"), "utf8");
const block = (source, name) => {
  const found = source.match(new RegExp(`const ${name} = (\\{[\\s\\S]*?\\});`));
  return found ? found[1].replace(/\s+/g, " ") : null;
};
for (const name of ["SHAPES", "SHADING", "EYE_LINE", "SWATCHES"]) {
  const theirs = block(app, name);
  const ours = block(here, name);
  if (!theirs) problems.push(`Couldn't find ${name} in crates/rtveli-server/src/web/app.js.`);
  else if (theirs !== ours) {
    problems.push(`${name} in site/src/looks.ts differs from crates/rtveli-server/src/web/app.js. Copy it across.`);
  }
}

if (problems.length) {
  for (const problem of problems) console.error(problem);
  process.exit(1);
}
