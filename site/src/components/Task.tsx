import { useRef, type ReactNode } from "react";
import { motion, useInView, useReducedMotion, useScroll } from "motion/react";
import { User } from "lucide-react";
import { RUSA, Avatar, DATO } from "./Avatar";
import { Reveal } from "./motion";
import { AskPiece, BranchPiece, FallbackPiece, HandoffPiece, MergePiece, PermissionPiece } from "./pieces";
import { Kicker, Logo, Section } from "./ui";

const you = (
  <span className="flex size-10 items-center justify-center rounded-full bg-grape-fill text-white">
    <User size={20} aria-hidden="true" />
  </span>
);

// One task as the app's preview scenes tell it, in the order it happens. `who` is the face on the vine.
const STOPS: { who: ReactNode; label: string; title: string; text: string; piece: ReactNode }[] = [
  {
    who: you,
    label: "You",
    title: "You ask.",
    text: "Write in a channel and mention an agent, the way you'd ask a colleague. Mention several, or @all, and each takes its part.",
    piece: <AskPiece />,
  },
  {
    who: <Avatar {...RUSA} size={40} />,
    label: "Permission",
    title: "Rusa asks first.",
    text: "Before an agent runs a command or changes a file, it asks. Allow it once, always, or reject it. Rtveli keeps the rules you make, and Settings lists them.",
    piece: <PermissionPiece />,
  },
  {
    who: <Avatar {...RUSA} size={40} />,
    label: "Branch",
    title: "Rusa works on a branch of its own.",
    text: "Each agent has its own copy of the repository, so several can change it at once without touching each other's files, or yours. The steps fold into one line; the change shows in full.",
    piece: <BranchPiece />,
  },
  {
    who: <Avatar {...DATO} size={40} />,
    label: "Handoff",
    title: "The review goes to Dato.",
    text: "Agents hand work to each other with Rtveli's own team tools, and the branch goes with it. You see who has what, and what each is running.",
    piece: <HandoffPiece />,
  },
  {
    who: <Avatar {...RUSA} size={40} />,
    label: "Fallback",
    title: "A plan runs out, and the work goes on.",
    text: "Have a second plan? Agents carry on with it when the first hits its limit. Give an agent a fallback, and when every plan is at its limit it moves there by itself, with the conversation so far. Or move it yourself, at any time, even mid-task.",
    piece: <FallbackPiece />,
  },
  {
    who: you,
    label: "Review",
    title: "You look, then merge.",
    text: "Read what changed, file by file. Merge it into your branch, open a pull request, or discard it. Nothing reaches your branch until you say so.",
    piece: <MergePiece />,
  },
];

export function Task() {
  const vine = useRef<HTMLDivElement>(null);
  const reduce = useReducedMotion();
  // How far down the vine the reader is: it starts growing when its top is two thirds down
  // the screen, and is full when its end reaches the middle.
  const { scrollYProgress } = useScroll({ target: vine, offset: ["start 66%", "end 50%"] });

  return (
    <Section id="task" className="border-t border-rule py-24 sm:py-32">
      <Reveal>
        <Kicker>One task, start to finish</Kicker>
        <h2 className="display mt-5 max-w-3xl text-[clamp(2.25rem,5.2vw,4rem)]">What happens when you ask for something.</h2>
        <p className="mt-6 max-w-xl text-lg leading-relaxed text-muted">
          A test is failing. You ask one agent to fix it and another to review. This is that task, as it runs in Rtveli.
        </p>
      </Reveal>

      <div ref={vine} className="relative mt-20">
        {/* The vine: a pale line, and over it a green one that grows as the page scrolls. */}
        <div aria-hidden="true" className="absolute top-0 bottom-12 left-[19px] w-0.5 bg-rule" />
        <motion.div
          aria-hidden="true"
          style={{ scaleY: reduce ? 1 : scrollYProgress }}
          className="absolute top-0 bottom-12 left-[19px] w-0.5 origin-top bg-leaf"
        />

        <ol className="space-y-20 sm:space-y-28">
          {STOPS.map((stop, index) => (
            <Stop key={stop.label} index={index} {...stop} />
          ))}
        </ol>

        {/* The vine ends at the bot, the qvevri the harvest goes into. */}
        <div className="relative mt-20 pl-14 sm:mt-28 sm:pl-20">
          <span className="absolute top-1/2 left-5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-page p-1.5">
            <Logo size={56} />
          </span>
          <Reveal>
            <p className="display text-3xl sm:text-4xl">One task, done.</p>
            <p className="mt-3 max-w-xl text-lg leading-relaxed text-muted">
              The harvest is many of these at once: every agent on its own branch, each asking before it acts, all in
              the channels you're in.
            </p>
          </Reveal>
        </div>
      </div>
    </Section>
  );
}

function Stop({ who, label, title, text, piece, index }: (typeof STOPS)[number] & { index: number }) {
  const ref = useRef<HTMLLIElement>(null);
  const reached = useInView(ref, { once: true, margin: "0px 0px -40% 0px" });
  return (
    <li ref={ref} className="relative grid grid-cols-1 gap-8 pl-14 sm:pl-20 lg:grid-cols-[5fr_6fr] lg:gap-14">
      {/* The face on the vine: pale until the reader gets here. */}
      <span
        aria-hidden="true"
        className={`absolute top-0 left-5 -translate-x-1/2 rounded-full bg-page py-1.5 transition-[filter,opacity] duration-700 ${reached ? "" : "opacity-45 grayscale"}`}
      >
        {who}
      </span>
      <div className="lg:pt-1">
        <p className="font-mono text-xs tracking-[0.18em] text-amber-ink uppercase">
          {String(index + 1).padStart(2, "0")} · {label}
        </p>
        <h3 className="display mt-3 text-[clamp(1.75rem,3.4vw,2.5rem)]">{title}</h3>
        <p className="mt-4 max-w-md text-[17px] leading-relaxed text-muted">{text}</p>
      </div>
      <Reveal>{piece}</Reveal>
    </li>
  );
}
