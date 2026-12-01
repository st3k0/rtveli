import { createElement, useId } from "react";
import { EYE_LINE, SHADING, SHAPES, eyeColor, swatchColor, type Look, type Shape } from "../looks";

// The app draws eyes 8.5% of the avatar wide, 20% tall and 14% apart, on a line that sits lower
// on shapes with a point at the top (lookAvatar in the web client's app.js). The same, in the
// shape's own 24-unit box.
const EYE = { width: 24 * 0.085, height: 24 * 0.2, gap: 24 * 0.14 };

const camel = (name: string) => name.replace(/-([a-z])/g, (_, letter: string) => letter.toUpperCase());
const props = (attrs: Record<string, string | number>) =>
  Object.fromEntries(Object.entries(attrs).map(([name, value]) => [camel(name), value]));

/** One of SHADING's gradients, with its stops. */
function Gradient({ kind, id }: { kind: keyof typeof SHADING; id: string }) {
  const { stops, ...at } = SHADING[kind];
  return createElement(
    kind === "shade" ? "linearGradient" : "radialGradient",
    { id, ...at },
    stops.map(([offset, color, opacity]) => <stop key={offset} offset={offset} stopColor={String(color)} stopOpacity={opacity} />),
  );
}

/**
 * An agent's face: its shape in its colour, shaded as in the app, with two eyes that blink when
 * the pointer arrives (styles.css).
 */
export function Avatar({ shape, color, size = 36, className }: Look & { size?: number; className?: string }) {
  // Ids are per avatar: ids repeated across a page's inline SVGs break once the first one leaves
  // it. React's ids hold characters that `url(#…)` would need escaped.
  const id = `look${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const line = (EYE_LINE as Partial<Record<Shape, number>>)[shape] ?? 0.5;
  const left = 12 - EYE.gap / 2 - EYE.width;
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      aria-hidden="true"
      className={className ? `agent-face ${className}` : "agent-face"}
      style={{ color: swatchColor(color), flex: "none" }}
    >
      {/* The shape's parts drawn white make a mask, so where parts overlap (the flower, the
          cloud) nothing is shaded twice. */}
      <defs>
        <mask id={`${id}-m`}>
          {SHAPES[shape].map(([tag, attrs], index) =>
            createElement(tag, { key: index, ...props(attrs), fill: "#fff", ...("stroke" in attrs ? { stroke: "#fff" } : {}) }),
          )}
        </mask>
        <Gradient kind="shade" id={`${id}-shade`} />
        <Gradient kind="glow" id={`${id}-glow`} />
      </defs>
      <g mask={`url(#${id}-m)`}>
        <rect width={24} height={24} fill="currentColor" />
        <rect width={24} height={24} fill={`url(#${id}-shade)`} />
        <rect width={24} height={24} fill={`url(#${id}-glow)`} />
      </g>
      {[left, left + EYE.width + EYE.gap].map((x) => (
        <rect
          key={x}
          className="agent-eye"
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
