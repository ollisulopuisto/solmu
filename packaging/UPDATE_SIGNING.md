# Update signatures

Solmu verifies `checksums.txt.sig`, a raw 64-byte Ed25519 signature over the
exact bytes of `checksums.txt`, before parsing checksums or downloading a package.
The trusted 32-byte public key is embedded from `assets/update-public-key.hex`
as the `publisher_key` of Solmu's configuration for
[fastframe-update](https://github.com/crmne/fastframe/tree/main/crates/fastframe-update),
which performs the verification.
Missing, truncated, or invalid signatures fail closed. There is no unsigned
fallback, runtime key override, or key fetched from the release being verified.
Exact filenames bind each signed checksum to its version and platform.

The `release-signing` GitHub environment holds `SOLMU_UPDATE_SIGNING_KEY`
(an Ed25519 PKCS#8 PEM private key). It is restricted to `v*` tags and requires
maintainer approval. Only the promotion job (`.github/workflows/promote.yml`)
uses it, never PR builds or compilation. Approve the candidate's exact commit
and build results before allowing that job to run. Do not bypass the approval
gate.

## Builds and releases

Solmu has three channels, all macOS Apple Silicon only:

- **Builds.** Every DMG build has its own version, `YY.M.N`, where N counts
  the builds of the month (`26.12.1`, `26.12.2`, ...). A build is a public
  prerelease with tag `v<version>`, the notarized
  `solmu-v<version>-macos-arm64.dmg` and its attestation, and no
  `checksums.txt`. The updater never offers it: fastframe-update reads only
  `releases/latest`, which skips prereleases and drafts. Anyone can download
  a build from the Releases page.
- **Trial versions.** A build the owner promotes with the audience `trial`. It
  gets the same checks and the same signed `checksums.txt` and
  `checksums.txt.sig`, but stays a prerelease. Only apps with **Get trial
  versions** on (Settings > Advanced, off by default) take it: they read the
  release list and choose the newest build that has both files. A build
  without them is never offered. Later the same build can be promoted to
  everyone, which replaces the two files.
- **Releases.** A build the owner promotes. Promotion adds the signed
  `checksums.txt` and `checksums.txt.sig` to the same release, then makes it
  a full release and the latest one. Installed apps update to it.

To build:

1. On a branch from main, run `python3 .github/scripts/bump-version.py`. It
   picks the next N from this month's `v<YY.M>.*` tags (UTC), sets
   Cargo.toml and the `solmu` entry of Cargo.lock, and moves the CHANGELOG
   `## Unreleased` notes under `## <version>`. It refuses an empty
   Unreleased. `--dry-run` prints the version only.
2. Open a pull request with that change and merge it like any other. A
   workflow never pushes the bump to main itself: that would skip the merge
   gate, and a push made with the workflow token runs no CI.
3. Actions -> Release -> Run workflow on `main`. The run refuses a version
   whose tag exists already. It creates the tag `v<version>` at the built
   commit with the prerelease. That tag starts no other workflow, and the
   Release workflow has no tag trigger, so a pushed `v*` tag builds nothing.

To release a build to installed apps: Actions -> Promote -> Run workflow,
with "Use workflow from" set to the build's tag `v<version>`, then approve
the `release-signing` deployment. The job:

1. checks the tag: `v<YY.M.N>`, the same Cargo version, a commit on main,
   and a published prerelease that has `solmu-v<version>-macos-arm64.dmg`;
2. downloads that DMG and runs `gh attestation verify` against this
   repository, the Release workflow, `refs/heads/main` and the tagged commit;
3. signs with the pinned `sign-release` action
   (`public-key assets/update-public-key.hex`,
   `key-env SOLMU_UPDATE_SIGNING_KEY`);
4. uploads `checksums.txt` and `checksums.txt.sig` first, replacing any left
   by an earlier failed attempt;
5. only then sets `prerelease=false` and `make_latest=true`, with notes made
   from every CHANGELOG section newer than the previous promoted `v*`
   release, and checks that `releases/latest` is the promoted tag.

With the audience `trial` step 5 only changes the notes, and checks that
`releases/latest` is still another build.

The `since` input overrides where the notes start. Use it for the first
promotion: the previous full `v*` release is `v0.24.0`, and the notes would
otherwise cover every CalVer section. A build older than the latest release
is refused.

Promotion needs `promote.yml` in the tagged commit, so builds made before it
merged cannot be promoted. Immutable releases are off in this repository; if
they are turned on, adding the checksums to a published prerelease stops
working and promotion has to change.

The pinned `native-packages` `sign-release` action generates the manifest,
checks that the secret matches the embedded public key, checks the artifact
hashes, signs the checksums, and verifies its output. The key is read in-process;
no temporary private-key file is created. Never enable shell tracing in this
step or print the signing secret. Signing and attestation machinery are shared;
Solmu still owns its key, approval environment and updater verification.
See the [shared signing guide](https://github.com/crmne/native-packages/blob/dc0cb1586894ca0239c53fd02d4da8064712671c/docs/_guides/release-signing.md).

Build jobs also publish GitHub artifact attestations. These identify the
repository, workflow and commit that built each file; they do not replace the
updater's publisher-signature check or prove the source is safe. Consumers can
run `gh attestation verify FILE -R ollisulopuisto/solmu`. See
[GitHub's attestation documentation](https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/use-artifact-attestations).

## Key custody and rotation

Keep a protected backup of the private key outside the checkout, and back it up
in a password manager or encrypted storage. GitHub does not permit retrieving
an uploaded secret. Never commit a private key, including a retired one.

The current format trusts one key. Before planned rotation, implement and test
a backward-compatible multi-key/signature transition. Ship an old-key-authorized
bridge version that also trusts the new key, and retain old-key signatures while
older clients migrate. Do not simply replace the secret: already-installed
clients only trust the key embedded in their binary.

If the key is lost or compromised, stop publishing automatic updates, revoke
the environment secret, investigate the affected builds, and publish an
independently verified manual installer with a new key. Old clients cannot
safely discover a replacement trust root from unsigned release metadata.

The initial signature-enforcing version must itself be obtained through a
trusted installation. Older clients that only checked hashes do not gain
signature protection until upgraded. This is separate from Apple notarization
and Windows Authenticode. CI-held signing also remains dependent on GitHub and
the protected workflow, unlike a genuinely offline signing authority.
