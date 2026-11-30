# Known issues

What doesn't work yet, or hasn't been tried. What works: [features.md](features.md).

- **Codex and your plan.** Codex uses the model in `~/.codex/config.toml` unless the agent names one. If
  your plan doesn't allow that model, turns fail with a message saying so: pick one the picker lists.
- **Gemini** is wired up but not yet tried with a real sign-in. **Cursor** and **Cline** follow their
  documented ACP modes (`cursor-agent acp`, `cline --acp`) but haven't been tried with a real sign-in;
  OpenCode, Grok Build and Hermes have.
- **Hermes** needs its ACP support added once (its ACP guide says how). Its code tool (`browser_exec`)
  runs in Hermes' own folder, not the agent's, and it keeps MCP tools out of sight until it looks them
  up, so it can wander before it finds Rtveli's: its first prompt names its folder and Rtveli's tools,
  which mostly settles it.
- **Check sign-in** reads each CLI's own status where it has one (`claude auth status`, `codex login
  status`, `cursor-agent status`, `grok models`, `opencode auth list`, `hermes acp --check`); Gemini's is
  its saved Google sign-in or a key in the environment, and Cline's can't be told without starting it.
- **Threads** aren't everywhere yet: a search hit doesn't say which thread it's in, **Export
  chat…** leaves threads out, and an agent waiting for you in your browser from inside a thread
  isn't listed in Waiting on you.
- **Dictation on the desktop** hasn't been tried with a real voice yet: depending on how macOS
  hands the words over, the last few might not reach the message box.
- **Accounts' limits** are kept only while Rtveli runs. After a restart an account at its limit is
  tried again, and the first turn that hits the limit sets it resting again.
- **More accounts per provider** haven't been tried with a second real plan yet: the moves are tested
  against the fake agent, but whether each provider's program honours its own folder or token the
  way its docs say is still to be seen.
- Only tested on macOS so far. The server's Docker image is built on Linux for every release, but
  neither it nor the systemd unit has been tried on a real server yet.
