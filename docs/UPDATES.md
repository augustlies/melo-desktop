# Signed desktop updates

Version 0.1.1 introduces `tauri-plugin-updater` 2.14.1 (rustls only) and process
2.4.0. `plugins.updater.endpoints` in `src-tauri/tauri.conf.json` configures the
update manifest. The public key is committed; the signing private key and its
password are only in Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The owner's requested local backups are
outside this repository at `/root/work/md-secrets/melo-updater.key` and
`melo-updater.password`, mode 0600. Never print or commit their contents.

One app-level timer checks at startup and every six hours. Backend `updates.json`
persists opt-out independently of appearance and portable metadata. Source credentials
are never read by updater commands. Disabled updates do not check or download;
delayed results after opting out cannot publish a restart notice. Checks/downloads
and installation share a single-flight slot. Auto-check errors are visible in
Appearance settings without interrupting listening.

Downloads require HTTPS (including redirects), have a five-minute total timeout
and a 256 MiB bound, and pass the plugin's actual Minisign verifier. A signature
must bind the version advertised by the manifest (`requireSignedVersion: true`).
The verified package is staged in a private temporary file and removed on exit.
The app shows a small restart notice, never silently installs or stops playback.
Only an explicit click invokes installation; the plugin re-verifies staged bytes.
Windows passive NSIS replaces the app and relaunches it; a durable playback checkpoint is flushed
before its direct process exit. The history worker remains alive if installer launch fails. Other desktops return through the process plugin's
restart command after installation. Native Windows upgrade/UAC behavior remains
owner verification; test fixtures never run an installer.

Main pushes that change the Tauri config run the version gate. All three package
versions (Tauri JSON, Cargo.toml, package.json) must agree and exceed the previous
version. Increment the patch version for each functional merge. The job creates an
immutable matching `v*` tag, then builds/signs NSIS and publishes the installer,
`.sig` and `latest.json` in the same workflow. It does not depend on a tag push
starting another workflow (GITHUB_TOKEN pushes do not do that). The ordinary CI
Windows job also signs and uploads its installer/signature. Rerunning a release is
safe only at the tagged commit; it refuses to move an existing tag to new code.
The version job pins the tag before building. Release creation uses the default
branch as `releaseCommitish`; GitHub ignores that hint for an existing tag. This
avoids submitting a stale SHA target after main advances during a long build,
which can require a workflow-write permission unavailable to GITHUB_TOKEN.

The owner made the repository public on 2026-12-07. The configured endpoint is
`https://github.com/augustlies/melo-desktop/releases/latest/download/latest.json`;
both metadata and signed installers are available anonymously. The app needs no
GitHub token. The signing key remains the same, so installed 0.1.1 clients can
discover subsequent releases at the endpoint they already trust. Key rotation
requires an intermediate app signed by the old key
that trusts the new key; simply replacing the configured key strands existing apps.

`cargo test` exercises the real updater against a loopback manifest/package server:
new versions are discovered, original signed bytes verify, tampered bytes, malformed
signatures and mismatched signed versions fail, and older versions are ignored.
The committed fixtures include only an original payload/public key/signature; their
throwaway private key was deleted and is unrelated to the production key. React
timer/opt-out/action tests and explicitly simulated IPC Chromium screenshots cover
the UI. These establish protocol/UI behavior, not
Windows installation acceptance. Existing 0.1.0 builds lack updater support and
need one initial 0.1.1 installation to enter this update path.

After publishing, the release workflow runs `node scripts/verify-release.mjs --release`.
It anonymously downloads the live endpoint, NSIS installer and `.sig`, requires
matching platform aliases/version/tag URLs, bounds response sizes and permits only
HTTPS redirects. The Rust helper simulates a 0.1.1 client using the real updater
to discover the live release, verifies the actual NSIS bytes with the production
public key, and rejects altered bytes and a forged version. It never runs the
installer. You can run the same command locally (omit `--release` to use debug tests).
Temporary downloads are deleted afterward. This establishes public delivery and
signature compatibility; passive NSIS/UAC/restart still needs a Windows device.

Recorded public delivery: [v0.1.4 verification](releases/v0.1.4-verification.json)
contains the actual downloaded byte count, SHA-256 and production-key checks from
a simulated 0.1.1 client. It contains no signing key, account data or installer.
