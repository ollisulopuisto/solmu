#!/usr/bin/env bash
# The macOS window gallery and the About metadata check, shared by the tag test
# matrix, the nightly gallery job (ci.yml) and the job beside the DMG build
# (release.yml). Expects target/debug/solmu built with the demo feature and
# RUNNER_TEMP set. SELECTED_SCENES is empty or 'full' for every scene, 'baseline'
# for none, or a space-separated list.
set -euo pipefail
SELECTED_SCENES="${SELECTED_SCENES:-}"
# Synthetic evidence: stamps, receipts, linked loading and shortcuts.
all_scenes="$(python3 .github/scripts/ci-scope.py --gallery)"
scenes="$all_scenes"
if [ -n "$SELECTED_SCENES" ] && [ "$SELECTED_SCENES" != full ]; then
  scenes="$SELECTED_SCENES"
fi
if [ "$scenes" = baseline ]; then scenes=""; fi
# Four launches at a time: each one waits 8 s, so the gallery no
# longer runs them back to back. xargs fails if any scene fails.
[ -z "$scenes" ] || printf '%s\n' $scenes | xargs -n1 -P4 bash -c '
  set -e
  page="$1"
  hover=()
  case "$page" in
    refined-thread,dark|refined-thread,light) hover=(--demo-hover 480,367) ;;
    refined-thread,quick-look-narrow,*) hover=(--demo-size 800x677) ;;
  esac
  target/debug/solmu --demo --demo-page "$page" "${hover[@]}" \
    --demo-shot "$RUNNER_TEMP/solmu-$page.png" --demo-shot-delay 8000
  test -s "$RUNNER_TEMP/solmu-$page.png"
' _
# A synthetic app-bundle path exercises the real metadata lookup.
# No account, launcher, signing identity or private data is used.
bundle="$RUNNER_TEMP/about-review/Solmu.app/Contents"
mkdir -p "$bundle/MacOS" "$bundle/Resources"
cp target/debug/solmu "$bundle/MacOS/solmu-client"
for state in before after; do
  if [ "$state" = after ]; then
    printf '%s\n' '26.11.1-manual.53' > "$bundle/Resources/build-version.txt"
  fi
  for page in about settings,settings-search=about; do
    "$bundle/MacOS/solmu-client" --demo --demo-page "$page" \
      --demo-shot "$RUNNER_TEMP/solmu-about-$state-$page.png" --demo-shot-delay 8000
  done
done
