# Releasing

Maintainer notes for `.github/workflows/build.yml` and `scripts/`.

## What CI does

| Trigger | Runs | Publishes |
| --- | --- | --- |
| Push to `main` | All five targets | Nothing |
| Pull request | All five targets | Nothing |
| Tag matching `v*` | All five targets, then `release` | GitHub Release |
| Manual dispatch | All five targets | Nothing |

Targets: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`,
`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`.

Each target job:

1. Restore the Cargo cache.
2. Run the installer tests (`scripts/tests/installers.sh` or `installers.ps1`).
3. `cargo build --release --locked -p picoducky`.
4. `cargo test --release --locked -p picoducky -p pd-emu -p rp2350-usb -p rp2350-bootrom`.
5. Package: ad-hoc `codesign -s -` on macOS, copy to `picoducky-emu-<target>[.exe]`,
   write a `.sha256` sidecar.
6. Upload the two files as a workflow artifact.

The `release` job only runs on tags, needs all five build jobs, downloads every
artifact into `dist/`, and runs `gh release create "$TAG" dist/* --verify-tag --generate-notes`.

Default permissions are `contents: read`, so only the `release` job can publish.
Artifacts from any green `main` run are downloadable from the Actions tab for about
90 days, so a release is not required to get a test build.

Expect roughly 4-7 minutes per run; macOS jobs dominate, and the Intel runner varies
by up to 2x between runs for identical work.

## Cutting a release

1. Land the changes on `main` and wait for a green run.
2. Bump `version` in `crates/picoducky/Cargo.toml` if the reported version should move.
   This is independent of the tag; see [Version numbers](#version-numbers).
3. Tag and push:

   ```sh
   git tag -a v0.2.0 -m "v0.2.0"
   git push origin v0.2.0
   ```

4. Wait for the run to finish.
5. Verify before announcing:

   ```sh
   gh release view v0.2.0 -R Outdatedcandy92/picoducky-emulator \
     --json isPrerelease,isDraft,assets \
     --jq '{prerelease:.isPrerelease, draft:.isDraft, assets:[.assets[].name]}'
   curl -fsSL -o /dev/null -w '%{url_effective}\n' \
     https://github.com/Outdatedcandy92/picoducky-emulator/releases/latest
   ```

   Expect ten assets (five binaries, five `.sha256`), `prerelease: false`,
   `draft: false`, and `/releases/latest` resolving to the new tag.

6. Smoke-test the installer, ideally with a scratch home:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/Outdatedcandy92/picoducky-emulator/main/scripts/install.sh \
     | HOME=$(mktemp -d) sh
   ```

## When it goes wrong

- **`No published release found`** from an installer: there is no non-prerelease,
  non-draft release. Installers resolve `/releases/latest` (Unix) or the API's
  `releases/latest` (Windows), which both skip pre-releases and drafts.
- **Publishing by hand in the web UI** produces a release with no assets, and marking
  it a pre-release hides it from installers. Always let the `release` job publish.
- **`release already exists`**: `gh release create` refuses an existing tag. Replace it:

  ```sh
  gh release delete v0.0.1 --cleanup-tag --yes -R Outdatedcandy92/picoducky-emulator
  ```

- **A tag on an old commit** uses that commit's workflow file, which may predate
  release publishing.
- **One red target means no release**: `release` has `needs: build` and is skipped
  when any build job fails. Fix forward with a new tag; assets cannot be backfilled.
- **A failed release leaves users on the previous version** silently, because
  installers just resolve "latest".

## Version numbers

Two independent numbers:

- `crates/picoducky/Cargo.toml` `version` — printed by `--help` and shown in the app.
- The git tag — what installers download and what the releases page shows.

Nothing checks that they agree. Align them by hand, or add a job that fails when
`vX.Y.Z` does not match the crate version.

## Release contract

The install scripts depend on these names. Changing any of them breaks every
one-liner in the README, because they are fetched from `main` on
`raw.githubusercontent.com`.

- Asset `picoducky-emu-<target>`, plus `.exe` on Windows.
- Sidecar `<asset>.sha256` holding `<hex>  <filename>`; the installers read the first
  field of the first line.
- macOS binaries must carry a signature; the installer runs `codesign --verify --strict`.
  Ad-hoc signing is enough, and no Apple developer account is required for it.
- Release must be published and not a pre-release.
- Script paths: `scripts/install.sh`, `scripts/uninstall.sh`, `scripts/install.ps1`,
  `scripts/uninstall.ps1`, and `scripts/install-usbip-macos.sh`.
- Linux binaries are built on Ubuntu 22.04, so glibc 2.35 is the floor. Moving that
  runner to a newer image raises the floor for users.

## Cargo cache

The cache key is `v2-<os>-<target>-<Cargo.lock hash>`. Bump the `v2-` prefix whenever
the cached `path` list changes; an exact key hit never re-saves, so edits to the paths
are silently ignored without a new prefix.

## Local checks

```sh
sh scripts/tests/installers.sh
```

On Windows:

```powershell
& ./scripts/tests/installers.ps1
```

Both use mocked downloads and run without touching GitHub or real USB.
