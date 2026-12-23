# Agent Instructions

Solmu is a small native WhatsApp client (Rust). Before starting work, read
`CONTRIBUTING.md` (product boundaries and conventions), `ROADMAP.md`
(direction) and `WORK-LOG.md` / `CHECKPOINT.md` (what other agents have done
and are doing). Several agents work on this repo in parallel; record your own
work in `WORK-LOG.md` so nobody duplicates or conflicts with it.

## Repo facts (verified 2026-11-17)

Checks (the same ones CI runs, from CONTRIBUTING.md):

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo test --locked --all-targets --all-features
RUSTDOCFLAGS='-D warnings' cargo doc --locked --all-features --no-deps
```

- Linux GUI build dependencies:
  `sudo python3 .github/scripts/install-ubuntu-build-deps.py libxkbcommon-dev libwayland-dev libgl1-mesa-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev cmake perl`.
  `nix develop` provides the complete environment.
- Headless UI captures use synthetic demo content only:
  `cargo run --features demo -- --demo` (`--demo-shot` for a headless capture).
  A PR that changes how the app looks needs before/after screenshots from demo
  content in its description; real conversation content never goes in a PR.
- Leave the translation template and catalogs (`solmu.pot`, PO files) out of PRs
  that add or change UI strings; the maintainer regenerates them on main.

CI quirks (`.github/workflows/ci.yml`; details in `CI-GUIDE.md`):

- `.github/scripts/ci-scope.py` selects checks by changed paths;
  documentation-only changes skip native compilation.
- Native quality, macOS, Ubuntu and selected Nix jobs start in parallel after
  portable checks. A green macOS leg alone is not all-green CI; check every
  selected leg before merging. Full platform matrices (Windows, Debian12,
  all three Nix systems) still run on tags, merge queues and manual scope=full.
- Same-repository PRs can save the existing cache in their isolated PR scope;
  forks cannot save. Parallel jobs can spend more minutes before an early
  failure is discovered; this is the owner's approved latency tradeoff.
- Screenshot selection uses the single scene registry and reviewed module map;
  unknown/shared changes run the full gallery, startup/About remain enabled.
  See `docs/ci-scene-selection.md` before changing the map or its contracts.
- CI wraps cargo with `mbx` (mr-boxington) on runners; plain `cargo` works
  locally.

Test failures observed on unrelated diffs:

- `demo::tests::linked_messages_style_uses_one_clock_per_run` (`src/demo.rs`) -
  asserts the message-bubble clock layout (footer widths: only the last bubble
  of a same-sender run keeps its clock). On 2026-11-17 it failed on the Ubuntu
  leg of the unrelated PR #363 (`footer(0)` was 31.5, expected 0.0) while macOS
  passed; the cause is not established, so do not assume it is flaky. If it
  fails on your PR, check whether main fails the same way and report that
  evidence instead of patching around it. Its cause is still unknown: it
  already fixes its own clock, so the midnight cause below does not explain it.
- `demo::tour::tests::a_narrow_window_lays_the_search_pane_over_the_chat_and_folds_it_on_a_pick`
  and `demo::tests::a_picker_from_the_thread_keeps_only_the_thread_menu_open`
  failed on Ubuntu for #700, #703 and #704 (2026-12-08). Cause: the time of
  day, not the platform. The demo's newest rows were built 10 s to 24 min
  before the wall clock, so just after 00:00 UTC they straddled midnight and
  gained a day separator. Fixed by `sample_now` in `src/demo.rs` (PR #707).
  Demo fixtures that build rows from `crate::util::now()` outside `populate`
  can still straddle midnight; a test whose layout depends on the date sets
  `util::fixed_clock`.

Merge gate: a PR merges only when the required CI checks are green on the
current head and the owner has said so for that PR (owner's standing rule).
Devin review is no longer part of the gate: the owner has no access to it, so
do not wait for it or cite it.

## UI rules (owner, 2026-12-07)

Every element must do one of three things: orient the user, show a state
the user needs, or remove friction. If it does none of these, cut it. These
rules apply to UI strings, layouts, demo content and review sketches alike.

- Copy is literal and written from the user's side. It says what happens to
  the user's messages, not how Solmu does it: no transports, tunnels,
  bridges, loopback, tokens, caches, servers or "local only" in user-facing
  text unless the user must act on it. Every string goes through `gettext`,
  never `format!` alone.
- No marketing voice: no "seamless", "powerful", "supercharge" or slogans.
  A hint does not repeat its button's label. A disabled control does not
  carry instructions in its label.
- A first-use hint for an editable element (text field, composer) is dim
  text inside the element, shown once and gone after the action is done
  once; never a hover tooltip or popover. The keyboard help keeps it
  findable. (owner, 2026-12-13)
- Status marks are for exceptions and work in flight (failed, offline,
  sending, syncing with a count). Never show a badge for an always-true
  state such as "connected", "ready" or "synced". Animate only work that is
  actually running.
- No emoji in controls, headings or labels. Use one icon set, and use an
  icon only where it is clearer than text.
- No decorative chrome: no small uppercase monospace labels above headings,
  no cards inside cards, no gradients or glow unless they carry meaning
  (for example, the outline of the message the pointer is on). A sender's
  colour is on the name and the picture, not also under each bubble (owner,
  2026-12-23).
- Match the platform and the existing app, not a generic template or a
  "tasteful" indie look. Reuse existing palette colours, radii and
  constants instead of new literals.

Source: "LLM UI Smells", https://gist.github.com/birep/bb865b2799d3f86d55fde62d7911afbb

Loop guard: if the same check fails twice with the same error, stop. Report
the command, the error and what you tried instead of retrying a third time or
patching blind.
