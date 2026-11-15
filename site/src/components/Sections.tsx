import { useRef } from "react";
import { Link } from "@tanstack/react-router";
import { Accordion } from "@base-ui/react/accordion";
import { motion, useReducedMotion, useScroll, useTransform, type MotionValue } from "motion/react";
import { ArrowUpRight, Check, ChevronDown, Laptop, Link2, MessagesSquare, Server, ShieldCheck, Smartphone, type LucideIcon } from "lucide-react";
import { PLATFORMS, QUESTIONS, type Tone } from "../content";
import { SHAPE_ORDER, SWATCH_ORDER, type Look } from "../looks";
import { Avatar } from "./Avatar";
import { Reveal } from "./motion";
import { Contact, GetRtveli, Section, Soon, TONES } from "./ui";

const heading = "text-[clamp(2.5rem,6vw,4.25rem)] leading-[1.04] font-medium tracking-[-0.035em]";

// ── Price ──

export function Price() {
  const included = ["Every feature", "Runs on your own computer", "Uses the AI plans you already pay for", "MIT licensed"];
  return (
    <Section className="py-28 text-center sm:py-36">
      <Reveal>
        <h2 className="text-xl text-muted sm:text-2xl">Free and open source</h2>
        <p className="relative mx-auto mt-2 w-fit text-[clamp(9rem,30vw,19rem)] leading-none font-semibold tracking-[-0.06em]">
          <span aria-hidden="true" className="absolute inset-0 bg-gradient-to-b from-lilac to-amber bg-clip-text px-[0.06em] text-transparent opacity-70 blur-2xl">
            $0
          </span>
          <span className="relative bg-gradient-to-b from-white via-on-lilac to-amber bg-clip-text px-[0.06em] text-transparent">$0</span>
        </p>
        <ul className="mx-auto mt-10 flex max-w-4xl flex-wrap justify-center gap-x-8 gap-y-3 text-[15px] text-muted">
          {included.map((item) => (
            <li key={item} className="flex items-center gap-2">
              <Check size={16} className="text-accent" aria-hidden="true" />
              {item}
            </li>
          ))}
        </ul>
        <div className="mt-10 flex justify-center">
          <GetRtveli tag />
        </div>
      </Reveal>
    </Section>
  );
}

// ── For your team ──

const TEAM: { label: string; title: string; text: string; tone: Tone; icon: LucideIcon }[] = [
  {
    label: "One server",
    title: "Always on",
    text: "The same app without a window. Agents run on a machine that stays on, and everyone sees the same workspace.",
    tone: "lilac",
    icon: Server,
  },
  {
    label: "Invites",
    title: "A link each",
    text: "Owners invite teammates with a link of their own. It opens in a browser, in the desktop app or on a phone.",
    tone: "leaf",
    icon: Link2,
  },
  {
    label: "Shared channels",
    title: "People and agents",
    text: "Teammates write in the same channels as the agents, answer their questions and approvals, and run workflows.",
    tone: "amber",
    icon: MessagesSquare,
  },
  {
    label: "Owners and members",
    title: "Owners decide",
    text: "Making agents, channels and workflows stays with owners, and Activity lists who decided what.",
    tone: "sky",
    icon: ShieldCheck,
  },
];

export function Team() {
  const stack = useRef<HTMLDivElement>(null);
  const { scrollYProgress } = useScroll({ target: stack, offset: ["start start", "end end"] });
  return (
    <Section id="team" className="grid grid-cols-1 gap-12 py-16 lg:grid-cols-[5fr_7fr] lg:gap-16">
      <Reveal className="self-start lg:sticky lg:top-32">
        <h2 className={heading}>Rtveli for your team</h2>
        <p className="mt-6 text-xl leading-snug font-medium">Agents your whole team shares.</p>
        <p className="mt-3 max-w-md text-lg leading-relaxed text-muted">
          Run Rtveli on a server, and teammates join the agents in their channels from a browser, the desktop app or
          a phone.
        </p>
        <div className="mt-8 flex flex-wrap gap-3">
          <GetRtveli />
          <Contact />
        </div>
      </Reveal>

      <div ref={stack} className="space-y-5">
        {TEAM.map((card, index) => (
          <TeamCard key={card.label} {...card} index={index} progress={scrollYProgress} />
        ))}
      </div>
    </Section>
  );
}

/** Cards pile up as the page scrolls; the ones underneath step back a little. */
function TeamCard({
  label,
  title,
  text,
  tone,
  icon: Icon,
  index,
  progress,
}: (typeof TEAM)[number] & { index: number; progress: MotionValue<number> }) {
  const reduce = useReducedMotion();
  const behind = TEAM.length - 1 - index;
  const scale = useTransform(progress, [index / TEAM.length, 1], [1, reduce ? 1 : 1 - behind * 0.035]);
  return (
    <motion.article
      style={{ scale, top: `${6.5 + index * 1.25}rem` }}
      className={`sticky flex min-h-80 origin-top flex-col justify-between overflow-hidden rounded-card p-7 shadow-[0_-12px_32px_rgb(0_0_0/0.25)] sm:p-9 ${TONES[tone]}`}
    >
      <p className="flex items-center justify-between font-mono text-xs tracking-widest uppercase">
        <span className="rounded-full border border-dark/25 px-3 py-1">{label}</span>
        <span className="text-dark/60">
          0{index + 1} / 0{TEAM.length}
        </span>
      </p>
      <Icon size={132} strokeWidth={1.25} aria-hidden="true" className="absolute right-6 bottom-6 hidden text-dark/85 sm:block" />
      <div className="max-w-sm">
        <h3 className="text-4xl font-medium tracking-tight sm:text-5xl">{title}</h3>
        <p className="mt-3 text-[15px] leading-relaxed text-dark/75">{text}</p>
      </div>
    </motion.article>
  );
}

// ── Questions ──

export function Questions() {
  return (
    <Section id="questions" className="grid grid-cols-1 gap-10 py-24 lg:grid-cols-[4fr_8fr] lg:gap-16">
      <Reveal className="self-start">
        <h2 className={heading}>Questions</h2>
        <p className="mt-5 max-w-xs text-lg leading-relaxed text-muted">Short answers about price, plans, agents and your data.</p>
        <Contact className="mt-6" />
      </Reveal>

      <Reveal>
        <Accordion.Root hiddenUntilFound className="border-t border-line">
          {QUESTIONS.map(({ question, answer }) => (
            <Accordion.Item key={question} className="border-b border-line">
              <Accordion.Header>
                <Accordion.Trigger className="group flex w-full items-center justify-between gap-6 py-5 text-left text-lg font-medium select-none hover:text-white">
                  {question}
                  <ChevronDown
                    size={18}
                    aria-hidden="true"
                    className="shrink-0 text-muted transition-transform duration-200 group-data-panel-open:rotate-180"
                  />
                </Accordion.Trigger>
              </Accordion.Header>
              <Accordion.Panel className="h-(--accordion-panel-height) overflow-hidden transition-[height] duration-200 ease-out data-ending-style:h-0 data-starting-style:h-0">
                <p className="max-w-2xl pb-6 text-[15px] leading-relaxed text-muted">{answer}</p>
              </Accordion.Panel>
            </Accordion.Item>
          ))}
        </Accordion.Root>
      </Reveal>
    </Section>
  );
}

// ── Get Rtveli ──

const PLATFORM_ICONS: Record<(typeof PLATFORMS)[number]["id"], LucideIcon> = { mac: Laptop, phone: Smartphone, server: Server };

/** The three things Rtveli comes as. On the home page each card leads to the Get Rtveli page;
 *  there (`detailed`) each lists what it needs. */
export function Platforms({ detailed = false }: { detailed?: boolean }) {
  return (
    <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
      {PLATFORMS.map(({ id, name, tone, line, rows }, index) => {
        const Icon = PLATFORM_ICONS[id];
        const body = (
          <>
            <p className="flex items-start justify-between">
              <Icon size={52} strokeWidth={1.4} aria-hidden="true" />
              <Soon dark />
            </p>
            <div className={detailed ? "pt-10" : "mt-auto pt-12"}>
              <h3 className="text-3xl font-medium tracking-tight sm:text-4xl">{name}</h3>
              <p className="mt-2 text-[15px] leading-relaxed text-dark/75">{line}</p>
              {detailed ? (
                <dl className="mt-6 text-sm">
                  {rows.map(([label, value]) => (
                    <div key={label} className="grid grid-cols-[5.5rem_1fr] gap-3 border-t border-dark/15 py-2.5">
                      <dt className="text-dark/60">{label}</dt>
                      <dd className="font-medium">{value}</dd>
                    </div>
                  ))}
                </dl>
              ) : (
                <p className="mt-5 flex items-center gap-1 text-sm font-medium">
                  What it needs
                  <ArrowUpRight size={16} aria-hidden="true" />
                </p>
              )}
            </div>
          </>
        );
        const frame = `flex h-full flex-col rounded-card p-7 ${detailed ? "" : "min-h-80 transition-[filter] hover:brightness-105"} ${TONES[tone]}`;
        return (
          <Reveal key={id} delay={index * 80}>
            {detailed ? (
              <article id={id} className={frame}>
                {body}
              </article>
            ) : (
              <Link to="/get" hash={id} className={frame}>
                {body}
              </Link>
            )}
          </Reveal>
        );
      })}
    </div>
  );
}

export function GetSection() {
  return (
    <Section id="get" className="py-16">
      <Reveal>
        <h2 className={heading}>Get Rtveli</h2>
        <p className="mt-5 mb-12 max-w-xl text-lg leading-relaxed text-muted">
          Rtveli isn't out yet. It will come as a desktop app for your Mac, an app for your iPhone and iPad, and a
          server for your team.
        </p>
      </Reveal>
      <Platforms />
    </Section>
  );
}

// ── Closing ──

// Every shape, each in a colour, the way the app gives a new agent its look.
const FACES: Look[] = Array.from({ length: 36 }, (_, n) => ({
  shape: SHAPE_ORDER[n % SHAPE_ORDER.length],
  color: SWATCH_ORDER[(n * 5) % SWATCH_ORDER.length],
}));

export function Closing() {
  const rows = [FACES.slice(0, 18), FACES.slice(18)];
  return (
    <div className="relative overflow-hidden pt-24">
      <Section className="relative z-10 text-center">
        <Reveal>
          <h2 className="mx-auto max-w-3xl text-[clamp(2.75rem,7vw,5rem)] leading-[1.02] font-medium tracking-[-0.04em]">
            Gather your team.
          </h2>
          <p className="mx-auto mt-6 max-w-xl text-lg leading-relaxed text-muted">
            Give each agent a name and a job, put them in a channel, and watch the work move between them, on your own
            computer and your own plans.
          </p>
          <div className="mt-10 flex flex-wrap justify-center gap-3">
            <GetRtveli tag />
            <Contact />
          </div>
        </Reveal>
      </Section>

      <div aria-hidden="true" className="fade-x mt-20 space-y-5 pb-16">
        {rows.map((row, index) => (
          <div key={index} className={`flex w-max ${index ? "animate-drift-back" : "animate-drift"}`}>
            {[0, 1].map((copy) => (
              <div key={copy} className="flex gap-5 pr-5">
                {row.map((look, n) => (
                  <Avatar key={n} {...look} size={84} />
                ))}
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
