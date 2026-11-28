#!/usr/bin/env sh
# Make the commit that releases a version: run on a topic branch, then open its pull request.
#
#   tools/release.sh 0.2.0
#
# It sets the version in Cargo.toml (every crate takes it from there) and the iPhone app's
# MARKETING_VERSION, counts up the iPhone app's build number, and renames the "# Next" heading at
# the top of assets/whats-new.md to the version, so those notes become the release's. Once the
# pull request is merged, tag the merge and push the tag; the release workflow does the rest:
#
#   git fetch origin && git tag v0.2.0 origin/main && git push origin v0.2.0
#
# docs/releasing.md has the whole story.
set -eu
cd "$(dirname "$0")/.."

version="${1:-}"
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || {
  echo "usage: tools/release.sh MAJOR.MINOR.PATCH (like 0.2.0)" >&2
  exit 1
}
branch=$(git rev-parse --abbrev-ref HEAD)
[ "$branch" != "main" ] || { echo "release.sh: make a topic branch first; releases reach main through a pull request." >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "release.sh: commit or stash your changes first." >&2; exit 1; }

current=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ "$current" != "$version" ] || { echo "release.sh: Cargo.toml already says $version." >&2; exit 1; }

notes=assets/whats-new.md
top=$(grep -m1 '^# ' "$notes" || true)
if [ "$top" = "# Next" ]; then
  # Only the first "# Next", the top one.
  awk -v v="$version" '!done && $0 == "# Next" { print "# " v; done = 1; next } { print }' "$notes" > "$notes.tmp"
  mv "$notes.tmp" "$notes"
elif [ "$top" != "# $version" ]; then
  echo "release.sh: $notes should start with a \"# Next\" section saying what's new in $version." >&2
  exit 1
fi

sed -i.bak "/^\[workspace.package\]/,/^\[/s/^version = \".*\"/version = \"$version\"/" Cargo.toml
build=$(sed -n 's/^CURRENT_PROJECT_VERSION = \([0-9]*\)$/\1/p' ios/Config.xcconfig)
sed -i.bak \
  -e "s/^MARKETING_VERSION = .*/MARKETING_VERSION = $version/" \
  -e "s/^CURRENT_PROJECT_VERSION = .*/CURRENT_PROJECT_VERSION = $((build + 1))/" \
  ios/Config.xcconfig
rm -f Cargo.toml.bak ios/Config.xcconfig.bak
cargo update --workspace --quiet

git add Cargo.toml Cargo.lock ios/Config.xcconfig "$notes"
git commit --quiet -m "Release $version" -m "Rtveli $current becomes $version: the crates, the iPhone app (build $((build + 1))) and the notes in What's new."
echo "Committed \"Release $version\". Push this branch and open its pull request; after it's merged:"
echo "  git fetch origin && git tag v$version origin/main && git push origin v$version"
