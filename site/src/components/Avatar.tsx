import { createElement } from "react";
import { EYE_LINE, SHAPES, eyeColor, swatchColor, type Look, type Shape } from "../looks";

// The app draws eyes 8.5% of the avatar wide, 20% tall and 14% apart, on a line that sits lower
// on shapes with a point at the top (lookAvatar in the web client's app.js). The same, in the
// shape's own 24-unit box.
const EYE = { width: 24 * 0.085, height: 24 * 0.2, gap: 24 * 0.14 };

const camel = (name: string) => name.replace(/-([a-z])/g, (_, letter: string) => letter.toUpperCase());

/** An agent's face: its shape in its colour, with two eyes. */
export function Avatar({ shape, color, size = 36, className }: Look & { size?: number; className?: string }) {
  const line = (EYE_LINE as Partial<Record<Shape, number>>)[shape] ?? 0.5;
  const left = 12 - EYE.gap / 2 - EYE.width;
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      aria-hidden="true"
      className={className}
      style={{ color: swatchColor(color), flex: "none" }}
    >
      {SHAPES[shape].map(([tag, attrs], index) =>
        createElement(tag, {
          key: index,
          ...Object.fromEntries(Object.entries(attrs).map(([name, value]) => [camel(name), value])),
        }),
      )}
      {[left, left + EYE.width + EYE.gap].map((x) => (
        <rect
          key={x}
          x={x}
          y={24 * line - EYE.height / 2}
          width={EYE.width}
          height={EYE.height}
          rx={EYE.width / 2}
          fill={eyeColor(color)}
        />
      ))}
    </svg>
  );
}

/** The two agents in the app's own screenshots: Rusa and Dato. */
export const RUSA: Look = { shape: "triangle", color: "sky" };
export const DATO: Look = { shape: "square", color: "orange" };
