// Pieces of the app, drawn by hand. They keep the app's dark colours and its own words (as in
// docs/shots/team.png and permission.png), so they read as the app sitting on the page. When
// the app's words change, change them here.

import type { ReactNode } from "react";
import { ArrowRight, GitBranch, Link2 } from "lucide-react";
import type { Look } from "../looks";
import { RUSA, Avatar, DATO } from "./Avatar";

/** The frame every piece sits in. `label` says what the picture shows, for someone who can't
 *  see it. */
export function Piece({ label, children, className = "" }: { label: string; children: ReactNode; className?: string }) {
  return (
    <div role="img" aria-label={label} className={`print space-y-4 p-4 text-sm sm:p-5 ${className}`}>
      {children}
    </div>
  );
}

function Channel({ name, children }: { name: string; children?: ReactNode }) {
  return (
    <p className="flex items-center gap-2 border-b border-app-line pb-3 font-semibold">
      <span className="text-app-faint">#</span> {name}
      <span className="ml-auto flex items-center -space-x-1.5">{children}</span>
    </p>
  );
}

function Turn({ look, name, time, tag, children }: { look: Look; name: string; time: string; tag?: string; children: ReactNode }) {
  return (
    <div className="flex gap-3">
      <Avatar {...look} size={32} className="mt-0.5" />
      <div className="min-w-0 flex-1">
        <p className="flex items-baseline gap-2">
          <span className="font-semibold">{name}</span>
          <span className="text-xs text-app-faint">{time}</span>
          {tag && <span className="rounded bg-app-raised px-1.5 py-px text-[11px] text-app-muted">{tag}</span>}
        </p>
        <div className="mt-1 space-y-1.5 leading-snug">{children}</div>
      </div>
    </div>
  );
}

/** A person, as the app draws one: a round badge with an initial. */
function Person({ initial, color }: { initial: string; color: string }) {
  return (
    <span className="mt-0.5 flex size-8 flex-none items-center justify-center rounded-full text-[13px] font-semibold text-white" style={{ background: color }}>
      {initial}
    </span>
  );
}

function Mine({ children }: { children: ReactNode }) {
  return <p className="ml-auto w-fit max-w-[88%] rounded-2xl bg-app-raised px-3.5 py-2 leading-snug">{children}</p>;
}

function Event({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-center gap-3 text-xs text-app-faint before:h-px before:flex-1 before:bg-app-line after:h-px after:flex-1 after:bg-app-line">
      {children}
    </p>
  );
}

function StepRow({ label, state }: { label: ReactNode; state: string }) {
  return (
    <p className="flex items-center gap-2 rounded-lg border border-app-line bg-app-tone px-3 py-1.5 text-[13px]">
      <i className={`size-2 rounded-full ${state === "running" ? "bg-app-sky" : "border-[1.5px] border-app-faint"}`} />
      <span className="flex-1 truncate">{label}</span>
      <span className="text-xs text-app-faint">{state}</span>
    </p>
  );
}

const Code = ({ children }: { children: ReactNode }) => (
  <code className="rounded bg-app-raised px-1 py-px font-mono text-[0.9em]">{children}</code>
);

const chip = "rounded-lg px-3 py-1.5 text-[13px] font-medium whitespace-nowrap";

function Diff() {
  const line = "flex gap-3 px-3 py-0.5";
  return (
    <div className="overflow-hidden rounded-lg border border-app-line bg-app-tone font-mono text-xs leading-relaxed">
      <p className="flex items-center border-b border-app-line px-3 py-2 font-sans text-[13px]">
        src/booking.rs
        <span className="ml-auto font-mono text-add">+1</span>
        <span className="ml-2 font-mono text-remove">−1</span>
      </p>
      <pre className="overflow-x-auto py-2">
        <span className={line}>
          <i className="w-2 not-italic" /> {"fn fits(&self, t: &Tasting) -> bool {"}
        </span>
        <span className={`${line} bg-remove/15`}>
          <i className="w-2 text-remove not-italic">−</i> {"    t.ends_at < self.closes_at"}
        </span>
        <span className={`${line} bg-add/15`}>
          <i className="w-2 text-add not-italic">+</i> {"    t.ends_at <= self.closes_at"}
        </span>
        <span className={line}>
          <i className="w-2 not-italic" /> {"}"}
        </span>
      </pre>
    </div>
  );
}

function BranchLine() {
  return (
    <p className="flex items-center gap-2 text-[13px]">
      <GitBranch size={14} className="text-app-muted" aria-hidden="true" />
      <span className="font-mono">rtveli/rusa</span>
      <span className="font-mono text-add">+1</span>
      <span className="font-mono text-remove">−1</span>
    </p>
  );
}

// ── The six stops of the task ──

export function AskPiece() {
  return (
    <Piece label="In the #harvest channel, you write: @Rusa the booking test fails. Fix it, then get Dato to review.">
      <Channel name="harvest">
        <Avatar {...RUSA} size={22} />
        <Avatar {...DATO} size={22} />
      </Channel>
      <Mine>@Rusa the booking test fails. Fix it, then get Dato to review.</Mine>
      <p className="rounded-xl border border-app-line bg-app-tone px-3.5 py-2.5 text-app-faint">Message #harvest</p>
    </Piece>
  );
}

export function PermissionPiece() {
  return (
    <Piece label="Rusa says it will run the tests, and asks to run cargo test. The choices are Allow once, Always allow and Reject.">
      <Turn look={RUSA} name="Rusa" time="10:22">
        <p>I'll run the tests first.</p>
        <StepRow label="Run `cargo test`" state="pending" />
      </Turn>
      <div className="overflow-hidden rounded-xl border border-amber/45 bg-app-tone">
        <p className="flex items-center gap-2 bg-amber/15 px-3 py-2 text-xs font-medium">
          <Avatar {...RUSA} size={16} />
          Rusa asks to
        </p>
        <p className="px-3 pt-3 font-mono text-[13px]">Run `cargo test`</p>
        <p className="flex flex-wrap gap-2 p-3">
          <span className={`${chip} bg-app-accent text-white`}>Allow once</span>
          <span className={`${chip} bg-app-raised`}>Always allow</span>
          <span className={`${chip} bg-app-raised`}>Reject</span>
        </p>
      </div>
    </Piece>
  );
}

export function BranchPiece() {
  return (
    <Piece label="Rusa's reply: three steps folded into one line, then the change to src/booking.rs, one line removed and one added, on the branch rtveli/rusa.">
      <BranchLine />
      <Turn look={RUSA} name="Rusa" time="10:22">
        <StepRow label="3 steps" state="done" />
        <Diff />
        <p>
          The check used <Code>&lt;</Code> where it needed <Code>&lt;=</Code>.
        </p>
      </Turn>
    </Piece>
  );
}

export function HandoffPiece() {
  return (
    <Piece label="Rusa handed a task to Dato: review the fix and run the tests. Dato is running cargo test and says: On it.">
      <Event>Rusa handed a task to Dato</Event>
      <p className="rounded-xl bg-app-tone px-3.5 py-3 leading-snug">
        Review the booking fix in <Code>src/booking.rs</Code>. Run <Code>cargo test</Code> and reply with your verdict.
      </p>
      <Turn look={DATO} name="Dato" time="10:22">
        <StepRow label="Run `cargo test`" state="running" />
        <p>On it.</p>
      </Turn>
    </Piece>
  );
}

export function FallbackPiece() {
  return (
    <Piece label="Rusa is working on Claude Code when its plan runs out. Rusa moves to Codex, the fallback, and carries on.">
      <p className="flex flex-wrap items-center gap-2.5 border-b border-app-line pb-3">
        <Avatar {...RUSA} size={22} />
        <span className="font-semibold">Rusa</span>
        <span className="ml-auto flex items-center gap-2 text-[13px]">
          <span className="rounded-lg border border-app-line px-2.5 py-1 text-app-faint line-through">Claude Code</span>
          <ArrowRight size={14} className="text-app-faint" aria-hidden="true" />
          <span className="rounded-lg border border-lilac/60 bg-lilac/10 px-2.5 py-1">Codex</span>
        </span>
      </p>
      <Event>Claude Code's plan ran out. Rusa moved to Codex.</Event>
      <Turn look={RUSA} name="Rusa" time="10:31" tag="Codex">
        <p>Carrying on where I stopped.</p>
      </Turn>
    </Piece>
  );
}

export function MergePiece() {
  return (
    <Piece label="The changes on Rusa's branch: one file, src/booking.rs. The choices are Merge, Open a pull request and Discard.">
      <BranchLine />
      <Turn look={DATO} name="Dato" time="10:34">
        <p>The tests pass, and the fix is right. Ready to merge.</p>
      </Turn>
      <p className="flex flex-wrap gap-2 border-t border-app-line pt-4">
        <span className={`${chip} bg-app-accent text-white`}>Merge</span>
        <span className={`${chip} bg-app-raised`}>Open a pull request</span>
        <span className={`${chip} bg-app-raised`}>Discard</span>
      </p>
    </Piece>
  );
}

// ── For your team ──

/** A channel on a server: a teammate and an agent, and the link that brought the teammate in.
 *  Mirian and Lela are the names the README uses for an owner and an invited teammate. */
export function TeamPiece() {
  return (
    <Piece label="On a server, in the #harvest channel, a teammate called Lela asks Rusa whether the fix can ship, and Rusa answers. Below, the invite link the owner made for Lela.">
      <Channel name="harvest">
        <span className="pl-3 text-xs font-normal text-app-faint">Mirian · Lela · Rusa · Dato</span>
      </Channel>
      <div className="flex gap-3">
        <Person initial="N" color="#16a34a" />
        <div>
          <p className="flex items-baseline gap-2">
            <span className="font-semibold">Lela</span>
            <span className="text-xs text-app-faint">11:02</span>
          </p>
          <p className="mt-1 leading-snug">@Rusa can the booking fix ship today?</p>
        </div>
      </div>
      <Turn look={RUSA} name="Rusa" time="11:02">
        <p>Yes. Dato reviewed it, and the tests pass.</p>
      </Turn>
      <p className="flex items-center gap-2.5 rounded-xl bg-app-tone px-3.5 py-2.5 text-[13px]">
        <Link2 size={15} className="text-app-muted" aria-hidden="true" />
        <span className="text-app-muted">Lela's link</span>
        <span className="truncate font-mono text-xs text-app-faint">rtveli.example.com/#token=…</span>
      </p>
    </Piece>
  );
}
