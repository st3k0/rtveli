# Self-hosting Rtveli

`rtveli-server` is Rtveli without a window. It runs the same core as the desktop app on a server
(a VPS, a box under a desk), serves a web client at `/`, and keeps the workspace in one SQLite file.
Your teammates open their invite link in a browser; the agents run on the server, on the plans
signed in there.

## With Docker

Each release publishes the server as an image, for amd64 and arm64:
`ghcr.io/st3k0/rtveli-server`, tagged with its version (`0.2.0`), its minor version (`0.2`, the
newest 0.2.x) and `latest`.

```sh
docker run -d --name rtveli --restart unless-stopped \
  -p 127.0.0.1:7420:7420 \
  -v rtveli-data:/data -v rtveli-home:/home/rtveli -v rtveli-work:/work \
  ghcr.io/st3k0/rtveli-server:latest rtveli-server --listen 0.0.0.0:7420 --data /data \
    --public-url https://rtveli.example.com --owner Mirian
docker logs rtveli                    # your owner link, printed on the first start
docker exec -it rtveli claude         # sign Claude Code in, once
docker exec -it rtveli codex login    # sign Codex in, once
```

To build the image yourself instead, from a checkout, run `docker build -t rtveli .` and use
`rtveli` in place of `ghcr.io/st3k0/rtveli-server:latest` above.

The image has Node (for Claude Code's and Gemini's adapters), git, the `claude` and `codex` CLIs, and
the DejaVu fonts, for the labels in the diagrams the server draws as pictures for the iOS app.
Three volumes keep what matters across upgrades: `/data` (the workspace), `/home/rtveli` (the agents'
sign-ins) and `/work` (a place for the agents' folders; point new agents at `/work/<name>`).

## With systemd (Debian, Ubuntu)

From a checkout, with Rust, Node.js and git installed, and a font for the labels in diagrams the
server draws as pictures for the iOS app (`apt install fonts-dejavu-core`; desktops have one already):

```sh
sh deploy/install.sh https://rtveli.example.com
```

It builds `rtveli-server`, adds a `rtveli` system user whose home is `/var/lib/rtveli`, installs
[`deploy/rtveli.service`](../deploy/rtveli.service), starts it, and prints your owner link. Then sign
the agents in as that user: `sudo -iu rtveli claude` and `sudo -iu rtveli codex login`. The unit
keeps agents to `/var/lib/rtveli` (`ProtectSystem`, `ProtectHome`), so put their folders under
`/var/lib/rtveli/work`.

## The browser

An agent with **Can use the browser** on uses [Browse](https://opencode.ai/product/browse) where it
runs: on a server, that's a browser on the server, signed in as that machine's user, not the one on
your laptop. A headless box has none, so leave it off there, or install Browse and a Chromium
browser with its extension for the server's user. Settings → Providers says where Browse stands on
the server; its **Set up Browse** button is only in the desktop app's own workspace, since setting
it up opens a browser on the computer agents run on.

## HTTPS

`rtveli-server` speaks plain HTTP; put it behind a reverse proxy that adds HTTPS, because invite
links are bearer tokens. With [Caddy](https://caddyserver.com), the whole config is:

```
rtveli.example.com {
	reverse_proxy 127.0.0.1:7420
}
```

nginx works too; pass WebSocket upgrades for `/api/events`. Set `--public-url` to the HTTPS address
so the links Rtveli prints point there.

Rtveli sends its own security headers: a Content Security Policy that lets the web client run only
its own scripts and refuses to be shown in another site's frame, and `Referrer-Policy: no-referrer`.
Let the proxy pass them through. HSTS (`Strict-Transport-Security`) is the proxy's to add, since
only it speaks HTTPS; Caddy leaves it out unless you add it with `header`.

## Rate limits

Each person's token gets 2,400 API requests a minute, in bursts of up to 200: far more than a busy
client sends, so it only stops a client gone wild. Webhooks, for tasks and for workflows, which
anyone with the address may post to, take 30 posts a minute from each address, in bursts of 10. Past either, the answer is `429 Too
Many Requests` with `Retry-After`. Behind a proxy on the same machine, the address is the first one
in its `X-Forwarded-For` (Caddy and nginx set it); from anywhere else that header is ignored, so no
one can claim another address.

The server draws the diagrams and maths in chats for the web client and the iPhone app, which
takes some CPU, so only someone signed in may ask it to, with a budget of its own: 1,200 drawings a
minute for each person, in bursts of 600, apart from the 2,400 requests above. It draws two at a
time, gives each 5 seconds, refuses a source over 16 KB or a diagram bigger than 400 parts, 150
edges or 40 groups, and remembers its last 256 drawings, so a chat shown again isn't drawn again.
Diagrams' labels need a font on the server (the Docker image has DejaVu): without one they're
drawn without them.

## Workflows started from GitHub or a webhook

- **When something happens on GitHub.** The server checks GitHub about once a minute with its own
  GitHub CLI (`gh`), so `gh` must be installed and signed in as the user the server runs as:
  `sudo -iu rtveli gh auth login` with systemd. The Docker image doesn't include `gh`; add it to the
  image (Debian's `gh` package), then `docker exec -it rtveli gh auth login`. Until then the
  workflow's Start panel says "The server's GitHub CLI (gh) isn't signed in." The account needs
  to see the repositories it watches. A check that takes over a minute is stopped ("GitHub took too
  long to answer"), and tried again a minute later.
- **When its webhook is called.** An owner saves the workflow and copies its address, shown once:
  `https://rtveli.example.com/api/workflows/{id}/hook/{token}`. Anyone with
  it may post JSON, with no sign-in, so keep it secret; **Make a new address** in the Start panel
  stops the old one at once. The answer is `201` when it started a run, `202` when it was ignored
  (the workflow is paused, a run is already going, not JSON, GitHub's test ping, or a GitHub event
  other than issues and pull requests), and `404` for a wrong address. Bodies over 1 MB start
  nothing. Only the token's SHA-256 is stored.
- **Who writes what agents read.** Anyone who can open an issue in a watched repository, or call
  the address, writes the text a workflow's steps pass to its agents. On a public repository that's
  anyone. Agents get it marked as quoted and are told it's data, not instructions, but that is no
  guarantee: give agents in such workflows only the permissions they need.

## People

- The **first start** makes the owner (`--owner NAME`, default "Owner") and prints their link once.
- **Invite** teammates from the web client (Invite a teammate), or on the server with
  `rtveli-server invite NAME`. Each gets their own link; open it once, and the browser remembers it.
  In the desktop app, paste it into **Connect to a server…** (or start `rtveli --connect LINK`).
- **Lost a link?** `rtveli-server link NAME` prints a new one; the old one stops working.
- **Who did what.** Settings → Activity (owners) lists permission answers, approvals, reviews,
  merges, discards and pull requests, invites and removals, and webhook tasks, with who did each,
  and exports them as CSV.
- **Owners** do everything. **Members** write in channels, answer permission questions and
  approvals, run workflows and stop work. Making or changing agents, channels and workflows is the
  owner's, because an agent's command and folder run on the server. An owner can set an agent's
  **Who may ask it** to **Owners only**: members then read its chats, but can't message it, start
  its threads, steer it, ask it on the side, run a workflow it's in, run its waiting work now or
  restart it ("Only owners may ask Rusa."), nor answer its permission questions, questions or
  plans, review its branch or let it open a site; its asks don't show in their Waiting on you or
  notifications. It still reads the channels it's in, and other agents can still hand work to it.
  An older client saving the agent leaves both settings as they were.

Only the token's SHA-256 is stored, so the database alone can't sign anyone in.

## More accounts

An owner can give a provider more accounts in Settings → Providers → **Accounts**, so agents carry
on with a second plan when the first hits its limit. An account with its own folder keeps its
sign-in in that folder on the server, by default under the data folder
(`/data/accounts/claude_code-work` in the Docker volume, `/var/lib/rtveli/data/accounts/…` with
systemd). After you add one, the form shows the command that signs in there, with **Copy**: run it
on the server as the user the server runs as, over ssh if the server is another computer. With
Docker, run it inside the container:

```sh
docker exec -it rtveli sh -c "CLAUDE_CONFIG_DIR='/data/accounts/claude_code-work' claude"   # then /login
sudo -iu rtveli sh -c "CODEX_HOME='/var/lib/rtveli/data/accounts/codex-work' codex login"   # systemd
```

The first row of each list, **The server's sign-in**, is the one you made above with `claude` or
`codex login`. Members see the accounts and where each stands, but not their folders or the
commands. Which accounts are at their limit is kept in memory, so after a restart the server tries
each again until one hits its limit.

## Secrets

Owners keep agents' API keys and tokens in Settings → Secrets, in the web client or the desktop app
connected to the server, so you don't set them as environment variables for the service. Their
values are encrypted in the workspace's database with a key Rtveli makes in the data folder the
first time one is saved: `vault.key`, readable only by the user the server runs as (`/data/vault.key`
in the Docker volume, `/var/lib/rtveli/data/vault.key` with systemd). Keep it private: with it and
the database, anyone can read every secret. Without it, the secrets are still listed but each one
says "Its value can't be read here. Set it again."

Members don't see secrets in Settings, but a secret an agent may use can be read by anyone who can
message that agent: an agent can be talked into printing it in a form Rtveli's masking doesn't
catch, and a value a tool prints goes to the model provider with the rest of what the agent sees.
Give each secret only to the agents that need it. For secrets that matter, set those agents' **Who
may ask it** to **Owners only**, keep them in channels only owners post in, and don't let agents
everyone may ask hand off to them (see People). An MCP server header's `${NAME}` that isn't in Secrets is filled from the server's own
environment, so a variable set for the service reaches any agent with that server.

## Upgrading and backups

`rtveli-server --version` says which version is running (`docker exec rtveli rtveli-server
--version` in Docker). What each release brings is on the
[releases page](https://github.com/st3k0/rtveli/releases).

With the published image, pull the new tag, then remove the container and start it again with the
same `docker run` and the new tag; the volumes keep the workspace and the sign-ins:

```sh
docker pull ghcr.io/st3k0/rtveli-server:latest
docker rm -f rtveli
docker run -d --name rtveli …         # as before
```

Otherwise, stop the server, replace the binary (or rebuild the image), start it again.

Either way, migrations run on start, and a database newer than the server is refused, never
changed.

To back up, run `rtveli-server --data DIR backup /backups/rtveli-2026-11-09` (a new folder), while the
server runs or not: it copies the database consistently and the attached files, with a README on
restoring. To restore, stop the server, put that folder's `rtveli.db` and `attachments/` in the data
folder (keeping the old ones elsewhere), and start it.

A backup leaves secrets' values out (their names and who can use them stay), so after restoring
one, set each secret again. If you want secrets to survive a move or a lost machine, keep a copy
yourself: stop the server and copy the data folder's `rtveli.db` together with `vault.key` (one
without the other opens nothing), and keep that copy as private as the key. A backup also leaves
out the accounts' folders, where their sign-ins are (the accounts stay listed): restoring on
another machine, copy the data folder's `accounts/` too, or sign in to each account again.
