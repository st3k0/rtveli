# Releasing Rtveli

How a version of Rtveli reaches people: the Mac app, which updates itself, and the server's image.
A tag starts it; [`.github/workflows/release.yml`](../.github/workflows/release.yml) does the rest.

## Versions

Rtveli has one version, `version` under `[workspace.package]` in `Cargo.toml`, and every crate takes
it from there. It follows [SemVer](https://semver.org): below 1.0, a breaking change bumps the minor
number (0.2.0 → 0.3.0) and anything else the patch number (0.2.0 → 0.2.1). The iPhone app's
`MARKETING_VERSION`, in `ios/Config.xcconfig`, copies it, and CI fails when the two differ. The
first public version is 0.1.0.

`rtveli --version` and `rtveli-server --version` print the version they were built as.

## What's new

What a release brings is written as it's made: add to the `# Next` section at the top of
[`assets/whats-new.md`](../assets/whats-new.md) in the same pull request as the change, in the
words the rest of that file uses. The app shows that file, and the release takes its top section
as its notes.

`tools/release.sh` renames `# Next` to the version. After a release, start a new `# Next` section
at the top when there's something to say.

## Cutting a release

1. On a topic branch, run `tools/release.sh 0.2.0`. It sets the version in `Cargo.toml` and
   `Cargo.lock`, sets the iPhone app's `MARKETING_VERSION` and counts up its build number, renames
   `# Next` in What's new to `# 0.2.0`, and commits all of it as "Release 0.2.0". It refuses to run
   on `main`, with uncommitted changes, or without a `# Next` section.
2. Push the branch, open its pull request, and merge it.
3. Tag the merge and push the tag:

   ```sh
   git fetch origin && git tag v0.2.0 origin/main && git push origin v0.2.0
   ```

The workflow first checks that the tag matches `Cargo.toml` and that What's new starts with
`# 0.2.0`, and stops if not. Then it:

- builds the Mac app for Apple silicon and Intel as one program, signs it, and makes
  `Rtveli.dmg` (to install) and `Rtveli.app.tar.gz` (what installed apps update from);
- signs that archive with the update key and writes `latest.json`, which installed apps read to
  learn there's a new version;
- builds the server's image for amd64 and arm64 and pushes it to `ghcr.io/st3k0/rtveli-server`,
  tagged `0.2.0`, `0.2` and `latest`;
- creates the GitHub Release `v0.2.0`, with the three files and the top section of What's new as
  its notes.

## Release candidates

To try a release before it's final, tag `v0.2.0-rc.1` (then `-rc.2`, …) on a commit whose
`Cargo.toml` already says 0.2.0. It builds everything the same way, as Cargo's 0.2.0, but as a
prerelease: installed apps don't update to it, and the image gets only the `0.2.0-rc.1` tag, so
`latest` and `0.2` stay where they were. When it's good, tag `v0.2.0` on the same commit, or on a
later one with fixes. `tools/release.sh` doesn't run again in between.

A candidate's app calls itself by the version it's a candidate for (0.2.0), so whoever installed it
isn't offered the final 0.2.0: it updates with the next version after that. Candidates are for
trying the release, not for handing out.

## Secrets

Set them in the repository's Settings → Secrets and variables → Actions, or with `gh secret set`.

**`UPDATE_SIGNING_KEY`** (required). The Ed25519 private key, as PEM, that signs the update archive.
The app holds its public half, in `crates/rtveli-update`, and installs only an update signed with
it. Make the pair once:

```sh
openssl genpkey -algorithm ed25519 -out update-signing-key.pem
openssl pkey -in update-signing-key.pem -pubout -outform DER | tail -c 32 | base64   # the public key, for the app
gh secret set UPDATE_SIGNING_KEY < update-signing-key.pem
```

Keep a copy of `update-signing-key.pem` offline, somewhere safe, and nowhere in the repository. If
it's lost, apps already installed can't be updated to anything signed with a new key: people have
to download the new version by hand.

The rest are for Developer ID signing, below. Without them the release still works, and the app is
signed ad hoc.

## Developer ID signing and notarizing

Until the app is signed with a Developer ID and notarized, macOS blocks its first open, and people
have to allow it in System Settings → Privacy & Security → **Open Anyway**. Setting these five
secrets switches both on, with no change to the workflow:

- `MACOS_CERTIFICATE`: a "Developer ID Application" certificate with its private key, exported from
  Keychain Access as a `.p12`, in base64 (`base64 -i certificate.p12`).
- `MACOS_CERTIFICATE_PASSWORD`: the password the `.p12` was exported with.
- `APPLE_API_KEY`: the contents of an App Store Connect API key's `.p8` file.
- `APPLE_API_KEY_ID`: that key's ID.
- `APPLE_API_ISSUER`: the issuer ID shown beside it in App Store Connect.

Set all five together: the certificate alone switches on notarizing too, which then fails without
the key. The app and the disk image are then signed with the hardened runtime, sent to Apple to
notarize, and stapled.

## The app's icon

`deploy/macos/Rtveli.icns` is made from `assets/logo/rtveli-app-icon.svg`. After changing the SVG,
run `tools/icns.sh` on a Mac and commit the new `.icns`; the release doesn't make it again.

The iPhone app's icon and logo, `AppIcon` and `Logo` in `ios/Rtveli/Assets.xcassets`, are pictures
of the drawings in `assets/logo/` too, each with a dark version: the icon is `rtveli-logo.svg` (and
`-on-dark`) on a full square, as iOS rounds the corners itself, and the logo is
`rtveli-logo-small.svg` (and `-small-on-dark`). Render them again when the drawings change.

## Third-party notices

The workflow runs [cargo-about](https://github.com/EmbarkStudios/cargo-about) with
[`deploy/licenses/about.toml`](../deploy/licenses/about.toml), and the notices go into the app as
`Contents/Resources/THIRD_PARTY_LICENSES.txt`. The release fails if a dependency brings a license
that isn't on that file's list: check that the license allows shipping the dependency in the app,
then add it to `accepted`, or find another dependency.

## Trying the Mac app and its updates locally

`tools/bundle-mac.sh` builds `target/macos/Rtveli.app` and `Rtveli.dmg` for this Mac, signed ad
hoc, with the version in `Cargo.toml`.

To try an update, put that app in `/Applications`, and serve, from a folder on this Mac, an archive
of a newer build and a `latest.json` naming it, written by hand the way the workflow writes it:

```json
{
  "version": "0.2.1",
  "date": "2026-11-28T12:00:00Z",
  "notes": "What's new, in Markdown.",
  "targets": {
    "macos-universal": {
      "url": "http://127.0.0.1:8000/Rtveli.app.tar.gz",
      "size": 12345678,
      "sha256": "…",
      "signature": "…"
    }
  }
}
```

Make the archive with `COPYFILE_DISABLE=1 tar --no-mac-metadata -czf Rtveli.app.tar.gz -C
target/macos Rtveli.app`; `size` is its size in bytes (`stat -f %z`), `sha256` from `shasum -a 256`,
and `signature` from `openssl pkeyutl -sign -rawin -inkey KEY.pem -in Rtveli.app.tar.gz | base64`,
with the private key whose public half the installed app holds. That public half is `PUBLIC_KEY` in
`crates/rtveli-update/src/lib.rs`, so sign with the real key (kept offline by the maintainer), or
make a test pair as under Secrets and put its public half there for a local build only: never
commit it. Serve the folder (`python3 -m http.server 8000`) and start the installed app pointed at
it:

```sh
RTVELI_UPDATE_URL=http://127.0.0.1:8000/latest.json /Applications/Rtveli.app/Contents/MacOS/rtveli
```

With `RTVELI_UPDATE_URL` set, the app accepts plain `http` only from this computer (`localhost`,
`127.0.0.1` or `[::1]`, any port); anywhere else it needs `https`.
