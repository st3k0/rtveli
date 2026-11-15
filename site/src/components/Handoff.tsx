import type { ReactNode } from "react";
import { User } from "lucide-react";
import { ADA, Avatar, LINUS } from "./Avatar";
import { Reveal, Step, useSequence } from "./motion";
import { Section } from "./ui";

const BEATS: { name: string; face: ReactNode; says: string }[] = [
  {
    name: "You",
    face: (
      <span className="flex size-16 items-center justify-center rounded-full bg-raised text-muted">
        <User size={28} aria-hidden="true" />
      </span>
    ),
    says: "@Ada the sign-in test fails. Fix it, then get Linus to review.",
  },
  { name: "Ada", face: <Avatar {...ADA} size={64} />, says: "Fixed, and handed the review to Linus." },
  { name: "Linus", face: <Avatar {...LINUS} size={64} />, says: "On it." },
];

/** A message goes from you to Ada, and from Ada to Linus. */
export function Handoff() {
  const { ref, showing } = useSequence<HTMLDivElement>(BEATS.length, 1100);
  return (
    <Section className="py-28 text-center sm:py-36">
      <Reveal>
        <h2 className="mx-auto max-w-3xl text-[clamp(2.5rem,6.5vw,4.5rem)] leading-[1.04] font-medium tracking-[-0.035em]">
          Your agents work together.
        </h2>
        <p className="mx-auto mt-6 max-w-xl text-lg leading-relaxed text-muted">
          Give each agent a name, instructions, a provider, a model and a folder. Put them in a channel, mention one, and
          they hand work to each other.
        </p>
      </Reveal>

      <div
        ref={ref}
        role="img"
        aria-label="You ask Ada to fix a failing test and get Linus to review. Ada fixes it and hands the review to Linus, who starts on it."
        className="mx-auto mt-16 flex max-w-4xl flex-col text-left sm:flex-row sm:items-end sm:justify-center"
      >
        {BEATS.map(({ name, face, says }, index) => (
          <div key={name} className="contents">
            {index > 0 && (
              <span className="relative ml-8 h-10 w-px border-l border-dashed border-white/25 sm:mb-14 sm:ml-0 sm:h-px sm:w-auto sm:flex-1 sm:border-t sm:border-l-0">
                <i
                  className="absolute -left-[3.5px] size-1.5 animate-travel-y rounded-full bg-amber sm:-top-[3.5px] sm:animate-travel-x"
                  style={{ animationDelay: `${(index - 1) * 1.3}s` }}
                />
              </span>
            )}
            <div className="flex items-center gap-4 sm:w-56 sm:flex-col-reverse sm:gap-4">
              <div className="flex w-16 flex-none flex-col items-center gap-1">
                {face}
                <span className="text-xs text-muted">{name}</span>
              </div>
              <Step show={index < showing} className="sm:flex sm:min-h-24 sm:items-end">
                <p className="rounded-2xl bg-raised px-4 py-2.5 text-sm leading-snug">{says}</p>
              </Step>
            </div>
          </div>
        ))}
      </div>

      <Reveal>
        <p className="mx-auto mt-16 max-w-xl text-[15px] leading-relaxed text-faint">
          <em className="text-muted">Rtveli</em> (rt-VEH-lee) is the Georgian grape harvest, when the whole village works
          together.
        </p>
      </Reveal>
    </Section>
  );
}
