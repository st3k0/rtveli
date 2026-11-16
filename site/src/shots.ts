// The screenshots the site shows. They live in docs/shots; scripts/assets.mjs copies the ones
// named in shots.json into public/shots and fails if one is missing or its size is wrong here.
import shots from "./shots.json";

export type ShotName = keyof typeof shots;

export const shot = (name: ShotName) => ({ src: `/shots/${name}.png`, ...shots[name] });
