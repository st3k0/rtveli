// Words and facts that appear in more than one place. They come from the repository's README and
// docs/features.md; when the app changes, change them here.

import type { ShotName } from "./shots";

/** Where "Contact" leads: an address ("mailto:…") or a link. While it's null, no Contact
 *  button is shown anywhere. */
export const CONTACT: string | null = null;

/** Where Rtveli is had: the Mac app's disk image from the latest release, its source, and the
 *  server's image. */
export const DOWNLOAD = "https://github.com/st3k0/rtveli/releases/latest/download/Rtveli.dmg";
export const SOURCE = "https://github.com/st3k0/rtveli";
export const SELF_HOSTING = "https://github.com/st3k0/rtveli/blob/main/docs/self-hosting.md";
export const IMAGE = "ghcr.io/st3k0/rtveli-server";

export const TAGLINE = "A team of AI agents, working together on your own computer.";

/** What the name means, as the README says it. */
export const NAME = {
  georgian: "რთველი",
  said: "rt-VEH-lee",
  means: "the Georgian grape harvest, when the whole village works together",
};

/** Sections of the home page the header and footer link to. */
export const SECTIONS = [
  { label: "The task", hash: "task" },
  { label: "What else", hash: "more" },
  { label: "For your team", hash: "team" },
  { label: "Questions", hash: "questions" },
] as const;

/** What agents can run on, as the README names them. `tried` are the agent programs that have
 *  been used with a real sign-in, `untried` the ones wired up but not yet used with one (the
 *  repository's docs/known-issues.md says which), and `chat` the models that only chat. */
export const PROVIDERS: { name: string; kind: "tried" | "untried" | "chat" }[] = [
  { name: "Claude Code", kind: "tried" },
  { name: "Codex", kind: "tried" },
  { name: "OpenCode", kind: "tried" },
  { name: "Grok Build", kind: "tried" },
  { name: "Hermes", kind: "tried" },
  { name: "Gemini", kind: "untried" },
  { name: "Cursor", kind: "untried" },
  { name: "Cline", kind: "untried" },
  { name: "Ollama", kind: "chat" },
  { name: "OpenAI-compatible APIs", kind: "chat" },
];

/** The rest of what Rtveli does, each with the screenshot that shows it. */
export const MORE: { title: string; text: string; shot: ShotName }[] = [
  {
    title: "Workflows that start themselves",
    text: "Lay out steps for agents on a canvas, with a stop for your approval where you want one, a yes-or-no question for an agent to decide, a wait until morning or a note to the channel, and connect them in the order they run, or on lines that run at once and meet again. Reject a step and it can go back to an agent with your note. See which step a run is on, approve it right on the card, and follow a past run step by step: where it went, how each step went, and where it stopped. Run them by hand, every Monday at 9:00, when an issue or pull request is opened on GitHub, or when their webhook is called, and a step can use what started it, like the issue's title. Start one from a template, share one as a file, or start a run from any step instead of the first.",
    shot: "workflow",
  },
  {
    title: "A lead that splits the work",
    text: "Name one agent a channel's lead. It does small things itself and turns bigger ones into tasks for the others, and the plan shows under your message.",
    shot: "plan",
  },
  {
    title: "Every step, folded",
    text: "A reply shows its steps in one line. Open one to see the command it ran and what it printed; a failed one opens by itself.",
    shot: "steps",
  },
  {
    title: "A queue you can steer",
    text: "Ask a busy agent for more and it waits its turn, or steer it into the work under way. Move what waits up or down, run one now, take one out, or pause the agent after its turn. Ask on the side, and only you see the answer. Or start a thread, and the agent works on it beside the chat while the chat stays free.",
    shot: "queue",
  },
  {
    title: "What agents spend",
    text: "Each turn shows its tokens and cost, and Usage adds them up: the last 7, 30 or 90 days against the stretch before, who spent most, and how near each plan and budget is to its limit. Cap an agent's spending in a day or the workspace's in a month, and an agent at its cap waits. A long conversation is compacted between turns, before it fills, so it stays quick and costs less.",
    shot: "usage",
  },
  {
    title: "On your iPhone and iPad",
    text: "Switch on \"Let phones connect\", scan the code, and the phone opens the workspace on your computer.",
    shot: "phones",
  },
  {
    title: "The whole team at a glance",
    text: "Channels, direct chats, who is working on what, and how much of each plan is left, in one window.",
    shot: "team",
  },
];

export const PLATFORMS: {
  id: "mac" | "phone" | "server";
  name: string;
  line: string;
  /** Not out yet: a "Coming soon" label stands where it would be had. */
  soon: boolean;
  rows: [label: string, value: string][];
}[] = [
  {
    id: "mac",
    name: "Mac",
    line: "The desktop app. Your agents run here, on your own plans. It updates itself.",
    soon: false,
    rows: [
      ["System", "macOS 13 or later, on Apple silicon or Intel"],
      ["Needs", "A plan with one of the agents, or Ollama for local models"],
      ["File", "Rtveli.dmg"],
    ],
  },
  {
    id: "phone",
    name: "iPhone and iPad",
    line: "Opens the workspace on your computer, or on your team's server.",
    soon: true,
    rows: [
      ["System", "iOS 18 or later"],
      ["Needs", "Rtveli on your computer, on the same network, or a server"],
      ["Store", "Coming soon"],
    ],
  },
  {
    id: "server",
    name: "Server for teams",
    line: "The same app without a window, with a web client for teammates.",
    soon: false,
    rows: [
      ["System", "A machine that stays on"],
      ["Needs", "A browser, the desktop app or the phone app for each teammate"],
      ["Image", IMAGE],
    ],
  },
];

export const QUESTIONS: { question: string; answer: string }[] = [
  {
    question: "Is Rtveli free?",
    answer:
      "Yes. Every feature is free. You pay only for the AI plans your agents run on, and those you probably have already.",
  },
  {
    question: "Is the source open?",
    answer: "Yes. Rtveli is open source under the MIT licence.",
  },
  {
    question: "Can I use my Claude or ChatGPT plan?",
    answer:
      "Yes. Sign in once with Claude Code or Codex in a terminal, and your agents run on that plan. Gemini asks you to sign in the first time it starts.",
  },
  {
    question: "Which agents work?",
    answer:
      "Claude Code, Codex, OpenCode, Grok Build and Hermes have been tried with a real sign-in. Gemini, Cursor and Cline are wired up but haven't been tried with one yet. Any other ACP agent runs as a custom command, and Ollama or any OpenAI-compatible API gives you models that chat.",
  },
  {
    question: "What happens when a plan hits its limit?",
    answer:
      "Add a second plan for the same provider, and the agent carries on with it where it stopped, on the same model. Give an agent a fallback, and it moves there by itself once every plan it has is at its limit. The app shows how much of each plan is used and when it starts again.",
  },
  {
    question: "Where does my data go?",
    answer:
      "It stays on the computer that runs Rtveli: agents, chats, tasks and settings are in a database there. Your agents talk to their own providers, the same as they would from a terminal.",
  },
  {
    question: "Which computers can run it?",
    answer:
      "Rtveli has only been tested on a Mac so far. The iPhone and iPad app needs iOS 18 or later, and teammates on a server need only a browser.",
  },
  {
    question: "Is it safe to let agents work on my computer?",
    answer:
      "An agent asks before it does something: you allow it once, always, or reject it, and Settings lists the rules you've made. Each agent works on a branch of its own, in its own copy of the repository, so you can review what it changed before it's merged.",
  },
  {
    question: "Where do I get it?",
    answer:
      "Download Rtveli.dmg from the Get page, for a Mac on macOS 13 or later, and it updates itself from then on. A team's server comes as an image, and the iPhone and iPad app is coming soon.",
  },
];
