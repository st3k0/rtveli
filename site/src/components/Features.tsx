import type { ReactNode } from "react";
import { ArrowRight, Bot, Clock, GitBranch, HardDrive, MessageSquare, Settings, SquareKanban } from "lucide-react";
import { PROVIDERS } from "../content";
import type { Look } from "../looks";
import { shot, type ShotName } from "../shots";
import { ADA, Avatar, LINUS } from "./Avatar";
import { Reveal, Step, useSequence } from "./motion";
import { Section } from "./ui";

export function Features() {
  return (
    <Section id="what" className="py-12">
      <Reveal>
        <h2 className="text-[clamp(2.5rem,6vw,4.25rem)] leading-[1.04] font-medium tracking-[-0.035em]">What Rtveli does</h2>
        <p className="mt-5 max-w-xl text-lg leading-relaxed text-muted">
          One app for a team of AI agents that works on your computer or your team's server, on the plans you already have.
        </p>
      </Reveal>

      <div className="mt-12 grid grid-cols-1 gap-4 lg:grid-cols-12">
        <Card className="lg:col-span-7" title="Agents work as a team" picture={<TeamChat />}>
          Put agents in a channel and mention them. They hand work to each other, and replies stream in under each
          agent's avatar, with its steps folded into one line.
        </Card>
        <Card className="lg:col-span-5" title="Use the plans you have" picture={<ProviderRows />} flush>
          Agents run on your own Claude Code, Codex or Gemini sign-in, on OpenCode, Cursor, Grok Build, Cline or
          Hermes, or on Ollama and any OpenAI-compatible API.
        </Card>

        <Card className="lg:col-span-5" title="You stay in charge" picture={<Permission />}>
          An agent asks before it does something. Allow it once, always allow it, or reject it. Rtveli remembers the
          rules you make.
        </Card>
        <Card className="lg:col-span-7" title="Workflows" picture={<Workflow />}>
          Save steps for agents with approval gates, and run them by hand or on a schedule: every Monday at 9:00,
          write the weekly report.
        </Card>

        <Card className="lg:col-span-7" title="Change the provider, keep the agent" picture={<ProviderMove />}>
          Move an agent to another provider at any time, even mid-task, and it carries on. Give it a fallback, and it
          moves there by itself when its plan hits a limit.
        </Card>
        <Card className="lg:col-span-5" title="A branch for each agent" picture={<Branch />}>
          An agent works on a branch of its own, so several can change one repository at once. Review what it changed,
          then merge it, open a pull request or discard it.
        </Card>

        <Card className="lg:col-span-7" title="A lead that splits the work" picture={<Shot name="plan" zoom={2} x={0.265} y={0.07} />} flush>
          Name one agent a channel's lead. It does small things itself and splits bigger ones into tasks for the
          others, and the plan shows under your message as the work moves.
        </Card>
        <Stored className="lg:col-span-5" />

        <Card className="lg:col-span-6" title="What agents spend" picture={<Shot name="usage" zoom={2.1} x={0.265} y={0.085} />} flush>
          Each turn shows its tokens and cost. Cap an agent's spending in a day, or the workspace's in a month, and an
          agent at its cap waits.
        </Card>
        <Card className="lg:col-span-6" title="On your phone" picture={<Shot name="phones" zoom={1.9} x={0.27} y={0.34} />} flush>
          Switch on "Let phones connect", scan the code, and your iPhone or iPad opens the workspace on your computer.
        </Card>
      </div>
    </Section>
  );
}

/** A card of the grid: a picture, then a heading and two or three lines. `flush` lets the
 *  picture run to the edges of its frame. */
function Card({
  title,
  picture,
  children,
  className = "",
  flush = false,
}: {
  title: string;
  picture: ReactNode;
  children: ReactNode;
  className?: string;
  flush?: boolean;
}) {
  return (
    <Reveal className={`flex flex-col rounded-card border border-line bg-card p-3 ${className}`}>
      <div
        className={`flex min-h-64 flex-1 flex-col justify-center overflow-hidden rounded-2xl border border-line bg-page ${flush ? "" : "p-4 sm:p-6"}`}
      >
        {picture}
      </div>
      <div className="p-4 pt-6 sm:p-5 sm:pt-7">
        <h3 className="text-2xl font-medium tracking-tight">{title}</h3>
        <p className="mt-2.5 text-[15px] leading-relaxed text-muted">{children}</p>
      </div>
    </Reveal>
  );
}

/** A real screenshot, enlarged so the part that matters reads at the card's size. `zoom` is how
 *  many times wider than its frame the picture is drawn; `x` and `y` are how much of its width
 *  and height is cut off at the left and the top. */
function Shot({ name, zoom, x, y }: { name: ShotName; zoom: number; x: number; y: number }) {
  const { src, alt, width, height } = shot(name);
  return (
    <div className="aspect-[16/10] w-full overflow-hidden">
      <img
        src={src}
        alt={alt}
        width={width}
        height={height}
        loading="lazy"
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

// ── The hand-built pictures. Their words are the app's own, as in its screenshots. ──

function Turn({ look, name, time, tag, children }: { look: Look; name: string; time: string; tag?: string; children: ReactNode }) {
  return (
    <div className="flex gap-3">
      <Avatar {...look} size={32} className="mt-0.5" />
      <div className="min-w-0 flex-1">
        <p className="flex items-baseline gap-2 text-sm">
          <span className="font-semibold">{name}</span>
          <span className="text-xs text-faint">{time}</span>
          {tag && <span className="rounded bg-raised px-1.5 py-px text-[11px] text-muted">{tag}</span>}
        </p>
        <div className="mt-1 space-y-1.5 text-sm leading-snug">{children}</div>
      </div>
    </div>
  );
}

function Mine({ children }: { children: ReactNode }) {
  return <p className="ml-auto w-fit max-w-[85%] rounded-2xl bg-raised px-3.5 py-2 text-sm leading-snug">{children}</p>;
}

function Event({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-center gap-3 text-xs text-faint before:h-px before:flex-1 before:bg-line after:h-px after:flex-1 after:bg-line">
      {children}
    </p>
  );
}

function StepRow({ label, state }: { label: ReactNode; state: string }) {
  return (
    <p className="flex items-center gap-2 rounded-lg bg-card px-3 py-1.5 text-[13px]">
      <i className={`size-1.5 rounded-full ${state === "running" ? "bg-sky" : "bg-faint"}`} />
      <span className="flex-1 truncate">{label}</span>
      <span className="text-xs text-faint">{state}</span>
    </p>
  );
}

const Code = ({ children }: { children: ReactNode }) => (
  <code className="rounded bg-raised px-1 py-px font-mono text-[0.9em]">{children}</code>
);

function TeamChat() {
  const { ref, showing } = useSequence<HTMLDivElement>(4);
  return (
    <div
      ref={ref}
      role="img"
      aria-label="In the #launch channel, you ask Ada to fix a failing test. Ada fixes it and hands the review to Linus, who runs the tests."
      className="space-y-4"
    >
      <p className="flex items-center gap-2 border-b border-line pb-3 text-sm font-semibold">
        <span className="text-faint">#</span> launch
        <span className="ml-auto flex -space-x-1.5">
          <Avatar {...ADA} size={22} />
          <Avatar {...LINUS} size={22} />
        </span>
      </p>
      <Step show={showing > 0}>
        <Mine>@Ada the sign-in test fails. Fix it, then get Linus to review.</Mine>
      </Step>
      <Step show={showing > 1}>
        <Turn look={ADA} name="Ada" time="10:22">
          <p>Fixed, and handed the review to Linus.</p>
        </Turn>
      </Step>
      <Step show={showing > 2}>
        <Event>Ada handed a task to Linus</Event>
      </Step>
      <Step show={showing > 3}>
        <Turn look={LINUS} name="Linus" time="10:22">
          <StepRow label="Run `cargo test`" state="running" />
          <p>On it.</p>
        </Turn>
      </Step>
    </div>
  );
}

function ProviderRows() {
  const rows = [PROVIDERS.slice(0, 5), PROVIDERS.slice(5)];
  return (
    <div aria-label={`Works with ${PROVIDERS.join(", ")}`} role="img" className="fade-x space-y-3 py-6">
      {rows.map((row, index) => (
        <div key={index} className={`flex w-max ${index ? "animate-drift-back" : "animate-drift"}`}>
          {/* Repeated, so the row can slide by half its width and look endless. */}
          {[0, 1, 2, 3].map((copy) => (
            <ul key={copy} className="flex gap-3 pr-3">
              {row.map((name) => (
                <li key={name} className="rounded-full border border-line bg-card px-4 py-2 text-sm whitespace-nowrap">
                  {name}
                </li>
              ))}
            </ul>
          ))}
        </div>
      ))}
    </div>
  );
}

const chip = "rounded-lg px-3 py-1.5 text-[13px] font-medium whitespace-nowrap";

function Permission() {
  return (
    <div role="img" aria-label="Ada asks to run cargo test. The choices are Allow once, Always allow and Reject." className="space-y-3">
      <StepRow label="Run `cargo test`" state="pending" />
      <div className="rounded-xl border border-amber/70 bg-card p-4">
        <div className="flex gap-3">
          <Avatar {...ADA} size={32} />
          <div>
            <p className="text-xs text-muted">Ada asks to</p>
            <p className="mt-0.5 text-sm">Run `cargo test`</p>
          </div>
        </div>
        <p className="mt-4 flex flex-wrap gap-2">
          <span className={`${chip} bg-ink text-dark`}>Allow once</span>
          <span className={`${chip} bg-raised`}>Always allow</span>
          <span className={`${chip} bg-raised`}>Reject</span>
        </p>
      </div>
    </div>
  );
}

function Workflow() {
  const { ref, showing } = useSequence<HTMLDivElement>(4);
  const box = "rounded-xl border border-line bg-card px-4 py-3";
  const wire = <i className="mx-auto block h-4 w-px bg-line" />;
  return (
    <div
      ref={ref}
      role="img"
      aria-label="A workflow that starts on Mondays at 09:00: Ada writes the weekly report, Linus checks it, then it waits for your approval."
      className="mx-auto w-full max-w-sm text-sm"
    >
      <Step show={showing > 0}>
        <p className={`${box} flex items-center gap-2.5`}>
          <Clock size={15} className="text-amber" aria-hidden="true" />
          <span className="font-medium">Weekly report</span>
          <span className="ml-auto text-xs text-faint">Mondays at 09:00</span>
        </p>
      </Step>
      {wire}
      <Step show={showing > 1}>
        <p className={`${box} flex items-center gap-2.5`}>
          <Avatar {...ADA} size={22} />
          <span className="truncate">Write this week's report in `report.md`</span>
        </p>
      </Step>
      {wire}
      <Step show={showing > 2}>
        <p className={`${box} flex items-center gap-2.5`}>
          <Avatar {...LINUS} size={22} />
          <span className="truncate">Check the report against the git log</span>
        </p>
      </Step>
      {wire}
      <Step show={showing > 3}>
        <div className={`${box} border-amber/70`}>
          <p className="text-xs text-muted">Waits for your approval</p>
          <p className="mt-2.5 flex gap-2">
            <span className={`${chip} bg-ink text-dark`}>Approve</span>
            <span className={`${chip} bg-raised`}>Reject</span>
          </p>
        </div>
      </Step>
    </div>
  );
}

function ProviderMove() {
  const { ref, showing } = useSequence<HTMLDivElement>(3, 900);
  return (
    <div
      ref={ref}
      role="img"
      aria-label="Ada is working on Claude Code when its plan runs out. Ada moves to Codex, the fallback, and carries on."
      className="space-y-4"
    >
      <p className="flex flex-wrap items-center gap-2.5 border-b border-line pb-3 text-sm">
        <Avatar {...ADA} size={22} />
        <span className="font-semibold">Ada</span>
        <span className="ml-auto flex items-center gap-2 text-[13px]">
          <span className="rounded-lg border border-line px-2.5 py-1 text-faint line-through">Claude Code</span>
          <ArrowRight size={14} className="text-faint" aria-hidden="true" />
          <span className="rounded-lg border border-accent/60 bg-accent/10 px-2.5 py-1">Codex</span>
        </span>
      </p>
      <Step show={showing > 0}>
        <Turn look={ADA} name="Ada" time="9:58" tag="Claude Code">
          <p>
            The fix is in <Code>src/session.rs</Code>. Running the tests next.
          </p>
        </Turn>
      </Step>
      <Step show={showing > 1}>
        <Event>Claude Code's plan ran out. Ada moved to Codex.</Event>
      </Step>
      <Step show={showing > 2}>
        <Turn look={ADA} name="Ada" time="10:04" tag="Codex">
          <StepRow label="Run `cargo test`" state="done" />
          <p>Carrying on where I stopped. The tests pass.</p>
        </Turn>
      </Step>
    </div>
  );
}

function Branch() {
  const line = "flex gap-3 px-3 py-0.5";
  return (
    <div
      role="img"
      aria-label="Ada's branch, rtveli/ada, changed one line of src/session.rs. The choices are Merge, Open a pull request and Discard."
      className="space-y-3"
    >
      <p className="flex items-center gap-2 text-[13px]">
        <GitBranch size={14} className="text-muted" aria-hidden="true" />
        <span className="font-mono">rtveli/ada</span>
        <span className="font-mono text-add">+1</span>
        <span className="font-mono text-remove">−1</span>
      </p>
      <div className="overflow-hidden rounded-xl border border-line bg-card font-mono text-xs leading-relaxed">
        <p className="border-b border-line px-3 py-2 font-sans text-[13px]">src/session.rs</p>
        <pre className="overflow-x-auto py-2">
          <span className={line}>
            <i className="w-2 not-italic" /> {"fn expired(&self, now: u64) -> bool {"}
          </span>
          <span className={`${line} bg-remove/15`}>
            <i className="w-2 text-remove not-italic">−</i> {"    now > self.expires_at"}
          </span>
          <span className={`${line} bg-add/15`}>
            <i className="w-2 text-add not-italic">+</i> {"    now >= self.expires_at"}
          </span>
          <span className={line}>
            <i className="w-2 not-italic" /> {"}"}
          </span>
        </pre>
      </div>
      <p className="flex flex-wrap gap-2">
        <span className={`${chip} bg-ink text-dark`}>Merge</span>
        <span className={`${chip} bg-raised`}>Open a pull request</span>
        <span className={`${chip} bg-raised`}>Discard</span>
      </p>
    </div>
  );
}

/** The one card in colour: where everything is kept. */
function Stored({ className = "" }: { className?: string }) {
  const kept = [
    { icon: Bot, label: "Agents" },
    { icon: MessageSquare, label: "Chats" },
    { icon: SquareKanban, label: "Tasks" },
    { icon: Settings, label: "Settings" },
  ];
  return (
    <Reveal className={`flex flex-col justify-between gap-8 rounded-card bg-on-lilac p-7 text-dark sm:p-8 ${className}`}>
      <div className="ml-auto w-full max-w-64 rounded-2xl bg-white/55 p-2 shadow-lg shadow-grape/20">
        <p className="flex items-center justify-between px-3 py-2 text-sm font-medium">
          On this computer
          <HardDrive size={16} aria-hidden="true" />
        </p>
        <ul>
          {kept.map(({ icon: Icon, label }) => (
            <li key={label} className="flex items-center gap-2.5 border-t border-dark/10 px-3 py-2.5 text-sm">
              <Icon size={16} aria-hidden="true" />
              {label}
            </li>
          ))}
        </ul>
      </div>
      <div>
        <h3 className="text-2xl font-medium tracking-tight">Stored on your computer</h3>
        <p className="mt-2.5 text-[15px] leading-relaxed text-dark/75">
          Agents, chats, tasks and settings are kept in a database on the computer that runs Rtveli, so history and
          waiting approvals survive a restart.
        </p>
      </div>
    </Reveal>
  );
}
