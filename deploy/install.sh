#!/usr/bin/env sh
# Install rtveli-server from this source tree as a systemd service, on Debian or Ubuntu.
#
#   sh deploy/install.sh https://rtveli.example.com
#
# It builds the server, adds a `rtveli` user (home /var/lib/rtveli), installs and starts the
# service, and prints the owner's link. Run it from the repository's root.
set -eu

public_url="${1:-}"
if [ -z "$public_url" ]; then
  echo "usage: sh deploy/install.sh https://your-rtveli-address" >&2
  exit 1
fi
for tool in cargo node npx git systemctl; do
  command -v "$tool" >/dev/null 2>&1 || { echo "install.sh: $tool is missing; install it first." >&2; exit 1; }
done

echo "Building rtveli-server…"
cargo build --release --locked -p rtveli-server
sudo install -m 755 target/release/rtveli-server /usr/local/bin/rtveli-server

if ! id rtveli >/dev/null 2>&1; then
  sudo useradd --system --create-home --home-dir /var/lib/rtveli --shell /bin/bash rtveli
fi
sudo -u rtveli mkdir -p /var/lib/rtveli/data /var/lib/rtveli/work

sed "s|https://rtveli.example.com|$public_url|" deploy/rtveli.service | sudo tee /etc/systemd/system/rtveli.service >/dev/null
sudo systemctl daemon-reload
sudo systemctl enable --now rtveli

sleep 2
link=$(sudo journalctl -u rtveli --no-pager -o cat | grep -m1 -o "https\?://[^ ]*#token=[0-9a-f]*" || true)
echo
if [ -n "$link" ]; then
  echo "Rtveli is running. Your owner link (keep it private):"
  echo "  $link"
else
  echo "Rtveli is running. Its owner link was printed on its first start: journalctl -u rtveli"
fi
echo
echo "Next: sign the agents in as the rtveli user, once:"
echo "  sudo -iu rtveli claude        # Claude Code"
echo "  sudo -iu rtveli codex login   # Codex"
