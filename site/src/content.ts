// Words and facts that appear in more than one place. They come from the repository's README;
// when the app changes, change them here.

/** Where "Contact" leads: an address ("mailto:…") or a link. While it's null, no Contact
 *  button is shown anywhere. */
export const CONTACT: string | null = null;

export const TAGLINE = "A team of AI agents, working together on your own computer.";

/** Sections of the home page the header and footer link to. */
export const SECTIONS = [
  { label: "What it does", hash: "what" },
  { label: "For your team", hash: "team" },
  { label: "Questions", hash: "questions" },
] as const;

/** What agents can run on, as the README names them. */
export const PROVIDERS = [
  "Claude Code",
  "Codex",
  "Gemini",
  "OpenCode",
  "Cursor",
  "Grok Build",
  "Cline",
  "Hermes",
  "Ollama",
  "OpenAI-compatible APIs",
] as const;

export type Tone = "lilac" | "amber" | "leaf" | "sky";

export const PLATFORMS: {
  id: "mac" | "phone" | "server";
  name: string;
  tone: Tone;
  line: string;
  rows: [label: string, value: string][];
}[] = [
  {
    id: "mac",
    name: "Mac",
    tone: "lilac",
    line: "The desktop app. Your agents run here, on your own plans.",
    rows: [
      ["System", "macOS, the only system tested so far"],
      ["Needs", "A plan with one of the agents, or Ollama for local models"],
      ["File", "Coming soon"],
    ],
  },
  {
    id: "phone",
    name: "iPhone and iPad",
    tone: "amber",
    line: "Opens the workspace on your computer, or your team's server.",
    rows: [
      ["System", "iOS 18 or later"],
      ["Needs", "Rtveli on your computer, on the same network, or a server"],
      ["Store", "Coming soon"],
    ],
  },
  {
    id: "server",
    name: "Server for teams",
    tone: "leaf",
    line: "The same app without a window, with a web client for teammates.",
    rows: [
      ["Runs", "On a machine that stays on"],
      ["Opens in", "A browser, the desktop app or the phone app"],
      ["File", "Coming soon"],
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
      "Give an agent a fallback, and it moves there by itself and carries on where it stopped. The app shows how much of each plan is used and when it starts again.",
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
    question: "When is it out?",
    answer: "Soon. Rtveli is still being built, and there's nothing to download yet.",
  },
];
