import { useState } from "react";
import { MORE } from "../content";
import { shot, type ShotName } from "../shots";
import { Reveal } from "./motion";
import { Kicker, Section } from "./ui";

// Where to look in each screenshot, so it reads at the size it's shown: how many times wider
// than its frame the picture is drawn, and how much of its width and height is cut off at the
// left and the top.
const CROPS: Record<ShotName, { zoom: number; x: number; y: number }> = {
  workflow: { zoom: 1.75, x: 0.265, y: 0.06 },
  plan: { zoom: 2, x: 0.265, y: 0.07 },
  steps: { zoom: 1.75, x: 0.265, y: 0.08 },
  usage: { zoom: 2.1, x: 0.265, y: 0.085 },
  phones: { zoom: 1.9, x: 0.27, y: 0.34 },
  queue: { zoom: 1.75, x: 0.265, y: 0.43 },
  team: { zoom: 1, x: 0, y: 0 },
};

/** The rest of what Rtveli does: a ruled list. On a wide screen one framed screenshot stays in
 *  view and shows the row being pointed at; on a narrow one each row carries its own. */
export function More() {
  const [active, setActive] = useState(0);
  return (
    <Section id="more" className="border-t border-rule py-24 sm:py-32">
      <Reveal>
        <Kicker>What else</Kicker>
        <h2 className="display mt-5 max-w-3xl text-[clamp(2.25rem,5.2vw,4rem)]">And when there's more than one task.</h2>
      </Reveal>

      <div className="mt-14 grid grid-cols-1 gap-12 lg:grid-cols-[5fr_6fr] lg:gap-16">
        <ol className="border-t border-rule">
          {MORE.map(({ title, text, shot: name }, index) => (
            <li key={title} className="border-b border-rule">
              <button
                type="button"
                aria-pressed={active === index}
                onMouseEnter={() => setActive(index)}
                onFocus={() => setActive(index)}
                onClick={() => setActive(index)}
                className="group flex w-full cursor-default gap-5 py-6 text-left lg:cursor-pointer"
              >
                <span
                  className={`display w-9 flex-none pt-1 text-xl transition-colors ${active === index ? "text-faint lg:text-grape" : "text-faint"}`}
                >
                  {String(index + 1).padStart(2, "0")}
                </span>
                <span>
                  <span className={`display block text-2xl transition-colors sm:text-[1.75rem] ${active === index ? "lg:text-grape" : ""}`}>
                    {title}
                  </span>
                  <span className="mt-2 block max-w-md text-[16px] leading-relaxed text-muted">{text}</span>
                </span>
              </button>
              <div className="pb-7 pl-14 lg:hidden">
                <Picture name={name} />
              </div>
            </li>
          ))}
        </ol>

        <div className="hidden lg:block">
          <div className="sticky top-24">
            <Picture name={MORE[active].shot} eager />
            <p className="mt-4 text-sm leading-relaxed text-muted">{shot(MORE[active].shot).alt}.</p>
          </div>
        </div>
      </div>
    </Section>
  );
}

function Picture({ name, eager = false }: { name: ShotName; eager?: boolean }) {
  const { src, alt, width, height } = shot(name);
  const { zoom, x, y } = CROPS[name];
  return (
    <div className="print aspect-[2480/1520] overflow-hidden">
      <img
        key={name}
        src={src}
        alt={alt}
        width={width}
        height={height}
        loading={eager ? "eager" : "lazy"}
        className="h-auto max-w-none"
        style={{
          width: `${zoom * 100}%`,
          // Margins in percent are measured against the frame's width, top ones included.
          marginLeft: `${-x * zoom * 100}%`,
          marginTop: `${-y * zoom * (height / width) * 100}%`,
        }}
      />
    </div>
  );
}
