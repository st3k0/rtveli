// How agents look: 12 shapes and 18 colours, the same as in the app.
//
// SHAPES, EYE_LINE and SWATCHES are copied from crates/rtveli-server/src/web/app.js and must
// stay the same as there, character for character: scripts/assets.mjs compares them before
// every build and says which one differs.

type Part = [tag: string, attrs: Record<string, string | number>];

const fill = (tag: string, attrs: Record<string, string | number>): Part => [tag, { fill: "currentColor", ...attrs }];
const rounded = (d: string, width: number): Part => ["path", { d, fill: "currentColor", stroke: "currentColor", "stroke-width": width, "stroke-linejoin": "round" }];
export const SHAPES = {
  round: [fill("circle", { cx: 12, cy: 12, r: 11 })],
  square: [fill("rect", { x: 1.5, y: 1.5, width: 21, height: 21, rx: 6.5 })],
  triangle: [rounded("M12 3.5L21.5 20H2.5Z", 4)],
  flower: [[7.5, 7.5], [16.5, 7.5], [7.5, 16.5], [16.5, 16.5]].map(([cx, cy]) => fill("circle", { cx, cy, r: 5.8 })).concat([fill("circle", { cx: 12, cy: 12, r: 6 })]),
  hexagon: [rounded("M12 2.5L20.5 7.25V16.75L12 21.5L3.5 16.75V7.25Z", 3)],
  pebble: [fill("ellipse", { cx: 12, cy: 13, rx: 11, ry: 9.5 })],
  gem: [rounded("M12 2.5L21.5 9.4L17.9 20.5H6.1L2.5 9.4Z", 3)],
  pill: [fill("rect", { x: 0.5, y: 5.5, width: 23, height: 13, rx: 6.5 })],
  diamond: [rounded("M12 2.5L21.5 12L12 21.5L2.5 12Z", 3)],
  cloud: [fill("circle", { cx: 7, cy: 14, r: 6.5 }), fill("circle", { cx: 17, cy: 14, r: 6.5 }), fill("circle", { cx: 12, cy: 9, r: 7 }), fill("rect", { x: 7, y: 13, width: 10, height: 7.5 })],
  shield: [rounded("M12 2.5L20.5 5.5V12C20.5 16.6 16.9 20.2 12 21.5C7.1 20.2 3.5 16.6 3.5 12V5.5Z", 2)],
  drop: [fill("path", { d: "M12 1.5C12 1.5 20.5 9.8 20.5 15A8.5 8.5 0 0 1 3.5 15C3.5 9.8 12 1.5 12 1.5Z" })],
};
export const EYE_LINE = { triangle: 0.62, drop: 0.62, cloud: 0.56, pebble: 0.56, gem: 0.55, shield: 0.45 };
export const SWATCHES = {
  violet: [62, 0.22, 290], red: [63, 0.24, 28], orange: [72, 0.17, 55], amber: [81, 0.16, 85], lime: [79, 0.2, 128],
  green: [73, 0.18, 155], teal: [69, 0.12, 182], sky: [77, 0.14, 230], blue: [64, 0.19, 255], navy: [45, 0.15, 265],
  indigo: [58, 0.23, 275], purple: [60, 0.25, 300], magenta: [65, 0.26, 340], pink: [77, 0.15, 355], wine: [48, 0.17, 12],
  brown: [52, 0.1, 55], sand: [85, 0.08, 80], gray: [70, 0, 0],
};

export type Shape = keyof typeof SHAPES;
export type Swatch = keyof typeof SWATCHES;
export type Look = { shape: Shape; color: Swatch };

export const SHAPE_ORDER = Object.keys(SHAPES) as Shape[];
export const SWATCH_ORDER = Object.keys(SWATCHES) as Swatch[];

export const swatchColor = (name: Swatch) => {
  const [l, c, h] = SWATCHES[name];
  return `oklch(${l}% ${c} ${h})`;
};

/** Light swatches get dark eyes, as in the app. */
export const eyeColor = (name: Swatch) => (["amber", "lime", "sand"].includes(name) ? "oklch(30% 0.02 80)" : "#fff");
