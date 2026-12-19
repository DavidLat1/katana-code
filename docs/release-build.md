# Building a Release

There are two ways to get a ready-to-run Windows exe of Katana Code.

## 1. Build locally

Run this in a terminal in the project folder:

```
cargo build --release
```

The finished file is then at:

```
target\release\katana-code.exe
```

- The first build takes a few minutes; later builds are fast.
- Optionally run `cargo test` beforehand.

## 2. Build and publish via GitHub

The workflow file `.github/workflows/release.yml` builds the exe on GitHub, runs the tests, and attaches the file to a release.

It can be triggered in two ways:

**a) Push a tag**

```
git tag v0.2.0
git push origin v0.2.0
```

**b) Start it manually on GitHub**

1. Open the repository on GitHub.
2. Go to the **Actions** tab → workflow **Release** → **Run workflow**.
3. Enter the tag, e.g. `v0.2.0`.

The result is under [Releases](https://github.com/DavidLat1/katana-code/releases) as `katana-code-v0.2.0-windows-x64.exe`.

## Release notes (CHANGELOG.md)

The release notes come from `CHANGELOG.md` in the repository root.

- Before tagging, add a section `## [X.Y.Z] - YYYY-MM-DD` with the changes for that version and commit it.
- The workflow copies that section into the GitHub release notes.
- If there is no section for the tag, the workflow falls back to GitHub's generated notes.
- Re-running the workflow for an existing release updates its notes from the changelog too.

## Notes

- The version in `Cargo.toml`, the changelog heading and the tag should match (currently `0.2.0`).
- The exe is not signed, so Windows SmartScreen may show a warning.
