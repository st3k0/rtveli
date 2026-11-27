# syntax=docker/dockerfile:1
# rtveli-server in a container, with the agents' CLIs alongside. Build, run and sign-in steps:
# docs/self-hosting.md.

FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
# rust-toolchain.toml pins the toolchain; rustup installs it here.
RUN cargo build --release --locked -p rtveli-server

# Node: Claude Code's and Gemini's adapters run on it (through npx). DejaVu: the labels in
# diagrams the server draws as pictures for the iOS app.
FROM node:22-bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates git fonts-dejavu-core \
 && rm -rf /var/lib/apt/lists/*
# The agents' own CLIs, to sign in with. Codex also runs from here.
RUN npm install -g @anthropic-ai/claude-code @openai/codex && npm cache clean --force
RUN useradd --create-home --shell /bin/bash rtveli && mkdir -p /data /work && chown rtveli:rtveli /data /work
COPY --from=build /src/target/release/rtveli-server /usr/local/bin/rtveli-server
USER rtveli
WORKDIR /work
# /data: the workspace. /home/rtveli: the agents' logins. /work: a place for agents' folders.
VOLUME ["/data", "/home/rtveli", "/work"]
EXPOSE 7420
CMD ["rtveli-server", "--listen", "0.0.0.0:7420", "--data", "/data"]
