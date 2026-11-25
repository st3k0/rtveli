# Security

Rtveli runs AI agents that can read files and run commands on your computer or your team's
server, so a security problem in it can matter a great deal. Thank you for telling us about one.

## Reporting a problem

Please don't open a public issue. Report it privately instead: on GitHub, open the repository's
**Security** tab and choose **Report a vulnerability**. Only the maintainers see the report.

Say what you found, which part of Rtveli it's in (the desktop app, the server and its web client,
the iPhone app, or pairing a phone), the steps that show it, and what someone could do with it.
A short report is fine: we'll ask if we need more.

We'll reply within a week, keep you told as we work on a fix, and credit you when it's out unless
you'd rather we didn't.

## What counts

Anything that lets someone do what Rtveli should stop them doing. For example:

- reaching a workspace without a valid invite link, or keeping access after being removed
- a member doing what only owners may, like making an agent (an agent's command runs on the server)
- an agent getting past a permission question Rtveli should have asked
- a message, file or page an agent wrote running script in the web client
- a phone or device outside your own networks reaching a workspace shared with phones

Some things aren't problems in Rtveli itself:

- What an agent does once you allow it, or once its provider's own rules let it. Rtveli asks
  before agents act; what you approve, it does.
- Someone with your invite link. A link is a password: anyone holding it is you. Remove the person
  in Settings → Workspace to stop a link working.
- A server run over plain HTTP on the open internet. Put HTTPS in front of it, as
  [docs/self-hosting.md](docs/self-hosting.md) says.

## Supported versions

Only the latest release gets security fixes.
