import { Link } from "@tanstack/react-router";
import { ArrowDown } from "lucide-react";
import { NAME } from "../content";
import { Contact, GetRtveli, Section, textLink } from "./ui";

export function Hero() {
  return (
    <Section className="grid grid-cols-1 items-center gap-12 py-16 sm:py-24 lg:grid-cols-[7fr_4fr] lg:gap-16">
      <div>
        <p className="text-sm leading-relaxed text-muted">
          <span lang="ka" className="text-base text-ink">
            {NAME.georgian}
          </span>{" "}
          · {NAME.said} · {NAME.means}
        </p>

        <h1 className="display mt-7 text-[clamp(2.75rem,6.6vw,5.5rem)]">
          A team of AI agents, <em className="text-grape">working together</em> on your own computer.
        </h1>

        <p className="mt-8 max-w-xl text-lg leading-relaxed text-muted sm:text-xl">
          Give each agent a name, instructions and a folder. Put them in a channel and ask for something: they hand
          work to each other, on the AI plans you already have, and ask you before they act.
        </p>

        <div className="mt-10 flex flex-wrap items-center gap-x-6 gap-y-4">
          <GetRtveli />
          <Contact />
          <Link to="/" hash="task" className={`${textLink} inline-flex items-center gap-1.5 text-[15px]`}>
            Follow one task
            <ArrowDown size={16} aria-hidden="true" />
          </Link>
        </div>
      </div>

      <Bot />
    </Section>
  );
}

/** The logo, large, on a seal. Now and then the bot blinks: a lid the colour of its visor closes
 *  over each eye and opens again. The logo file itself is not copied here. */
function Bot() {
  // Where the logo's eyes are, as parts of its 1024-unit box (assets/logo/rtveli-logo-on-dark.svg).
  const eyes = [396, 564].map((x) => ({
    left: `${(x / 1024) * 100}%`,
    top: `${(414 / 1024) * 100}%`,
    width: `${(64 / 1024) * 100}%`,
    height: `${(80 / 1024) * 100}%`,
  }));
  return (
    <div aria-hidden="true" className="mx-auto w-full max-w-72 lg:max-w-none">
      <div className="rounded-full border border-rule p-3">
        <div className="relative rounded-full border border-rule bg-panel p-[13%]">
          <div className="relative">
            <img src="/logo.svg" alt="" width={1024} height={1024} className="block h-auto w-full" />
            {eyes.map((at, index) => (
              <i key={index} className="absolute origin-top animate-blink bg-[#1C1B1F] [scale:1_0]" style={at} />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
