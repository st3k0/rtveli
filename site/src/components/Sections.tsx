import { Fragment } from "react";
import { Link } from "@tanstack/react-router";
import { ArrowRight } from "lucide-react";
import { PLATFORMS, PROVIDERS, QUESTIONS } from "../content";
import { Reveal } from "./motion";
import { TeamPiece } from "./pieces";
import { Contact, GetRtveli, Kicker, Logo, Section, Soon } from "./ui";

const heading = "display mt-5 max-w-3xl text-[clamp(2.25rem,5.2vw,4rem)]";

// ── What it runs on ──

/** A grape beside a provider's name: filled when it has been tried with a real sign-in, hollow
 *  when it is wired up but hasn't been. */
function Grape({ filled }: { filled: boolean }) {
  return (
    <i
      aria-hidden="true"
      className={`mr-[0.28em] inline-block size-[0.36em] rounded-full border-[0.06em] border-grape align-middle ${filled ? "bg-grape" : ""}`}
    />
  );
}

const list = (names: string[]) =>
  names.map((name, index) => (
    <Fragment key={name}>
      {index > 0 && (index === names.length - 1 ? " and " : ", ")}
      <span className="whitespace-nowrap">{name}</span>
    </Fragment>
  ));

export function RunsOn() {
  const agents = PROVIDERS.filter(({ kind }) => kind !== "chat");
  const chat = PROVIDERS.filter(({ kind }) => kind === "chat").map(({ name }) => name);
  return (
    <Section id="runs-on" className="border-t border-rule py-24 sm:py-32">
      <Reveal>
        <Kicker>What it runs on</Kicker>
        <p className="display mt-6 max-w-5xl text-[clamp(1.75rem,4.2vw,3.25rem)] leading-[1.18]">
          Your agents run on{" "}
          {agents.map(({ name, kind }, index) => (
            <Fragment key={name}>
              {index > 0 && (index === agents.length - 1 ? " and " : ", ")}
              <span className="whitespace-nowrap">
                <Grape filled={kind === "tried"} />
                {name}
              </span>
            </Fragment>
          ))}
          . <span className="text-muted">For models that only chat, {list(chat)}.</span>
        </p>
        <div className="mt-10 flex flex-col gap-x-10 gap-y-3 text-[15px] text-muted sm:flex-row">
          <p>
            <Grape filled /> Tried with a real sign-in
          </p>
          <p>
            <Grape filled={false} /> Wired up, not yet tried with one
          </p>
        </div>
        <p className="mt-6 max-w-xl text-lg leading-relaxed text-muted">
          They use your own plans. Sign in once in a terminal, as you already do, and Rtveli tells you which are
          installed and signed in.
        </p>
      </Reveal>
    </Section>
  );
}

// ── Price ──

export function Price() {
  const included = ["Every feature", "Runs on your own computer", "Uses the AI plans you already pay for"];
  return (
    <Section className="border-t border-rule py-24 sm:py-32">
      {/* A bottle label: a frame inside a frame. */}
      <Reveal className="mx-auto max-w-md border-2 border-ink/40 p-1.5">
        <div className="border border-ink/40 bg-panel px-8 py-12 text-center">
          <Logo size={64} />
          <p className="mt-6 font-mono text-xs tracking-[0.18em] text-leaf uppercase">Price</p>
          <h2 className="display mt-3 text-4xl">Free and open source</h2>
          <p className="display mt-6 text-7xl text-grape">$0</p>
          <ul className="mt-8 border-t border-ink/20 text-[15px]">
            {included.map((item) => (
              <li key={item} className="border-b border-ink/20 py-3">
                {item}
              </li>
            ))}
          </ul>
          <p className="mt-6 font-mono text-xs tracking-[0.18em] text-muted uppercase">MIT licence</p>
        </div>
      </Reveal>
    </Section>
  );
}

// ── For your team ──

const TEAM_FACTS = [
  { title: "One server", text: "The same app without a window, on a machine that stays on. Everyone sees the same workspace." },
  { title: "A link each", text: "Owners invite teammates with a link of their own. It opens in a browser, in the desktop app or on a phone." },
  { title: "Owners decide", text: "Making agents, channels and workflows stays with owners, and Activity lists who decided what." },
];

export function Team() {
  return (
    <Section id="team" className="border-t border-rule py-24 sm:py-32">
      <div className="grid grid-cols-1 items-center gap-12 lg:grid-cols-[5fr_6fr] lg:gap-16">
        <Reveal>
          <Kicker>For your team</Kicker>
          <h2 className={heading}>People and agents, in the same channels.</h2>
          <p className="mt-6 max-w-md text-lg leading-relaxed text-muted">
            Run Rtveli on a server, and your teammates write to the agents, answer their questions and approvals, and
            run workflows, each from their own browser, desktop app or phone.
          </p>
          <div className="mt-8 flex flex-wrap gap-3">
            <Contact />
          </div>
        </Reveal>
        <Reveal>
          <TeamPiece />
        </Reveal>
      </div>

      <dl className="mt-16 grid grid-cols-1 border-t border-rule md:grid-cols-3 md:divide-x md:divide-rule">
        {TEAM_FACTS.map(({ title, text }) => (
          <Reveal key={title} className="border-b border-rule py-7 md:border-b-0 md:px-8 md:first:pl-0 md:last:pr-0">
            <dt className="display text-2xl">{title}</dt>
            <dd className="mt-2 text-[16px] leading-relaxed text-muted">{text}</dd>
          </Reveal>
        ))}
      </dl>
    </Section>
  );
}

// ── Questions ──

/** All of them printed open, in two columns: nothing to click, and the browser's own search
 *  finds every answer. */
export function Questions() {
  return (
    <Section id="questions" className="border-t border-rule py-24 sm:py-32">
      <Reveal>
        <Kicker>Questions</Kicker>
        <h2 className={heading}>Short answers.</h2>
      </Reveal>
      <div className="mt-12 gap-x-16 md:columns-2">
        {QUESTIONS.map(({ question, answer }) => (
          <div key={question} className="mb-9 break-inside-avoid border-t border-rule pt-5">
            <h3 className="display text-[1.4rem] leading-snug">{question}</h3>
            <p className="mt-2.5 text-[16px] leading-relaxed text-muted">{answer}</p>
          </div>
        ))}
      </div>
    </Section>
  );
}

// ── Get Rtveli ──

/** What Rtveli comes as: three ruled rows, each leading to its part of the Get page. */
export function GetRows() {
  return (
    <Section id="get" className="border-t border-rule py-24 sm:py-32">
      <Reveal>
        <Kicker>Get Rtveli</Kicker>
        <h2 className={heading}>On your Mac today. On your phone soon.</h2>
      </Reveal>
      <ul className="mt-12 border-t border-ink/40">
        {PLATFORMS.map(({ id, name, line, soon }) => (
          <li key={id} className="border-b border-rule">
            <Link
              to="/get"
              hash={id}
              className="group grid grid-cols-[1fr_auto] items-center gap-x-8 gap-y-1 py-6 md:grid-cols-[18rem_1fr_auto]"
            >
              <span className="display text-3xl transition-colors group-hover:text-grape sm:text-4xl">{name}</span>
              <span className="col-start-1 row-start-2 text-[16px] leading-relaxed text-muted md:col-start-2 md:row-start-1">{line}</span>
              <span className="row-span-2 flex items-center gap-4 md:row-span-1">
                {soon && <Soon />}
                <ArrowRight size={20} aria-hidden="true" className="hidden text-faint transition-transform group-hover:translate-x-1 group-hover:text-grape sm:block" />
              </span>
            </Link>
          </li>
        ))}
      </ul>
      <div className="mt-10 flex flex-wrap gap-3">
        <GetRtveli />
        <Contact />
      </div>
    </Section>
  );
}
