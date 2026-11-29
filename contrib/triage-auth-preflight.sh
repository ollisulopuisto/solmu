#!/usr/bin/env bash
# Only availability is written, never the credential itself.
set -euo pipefail
if [[ -n "${COPILOT_GITHUB_TOKEN:-}" ]]; then
  echo 'configured=true' >> "$GITHUB_OUTPUT"
  echo 'Copilot credential is configured. Authentication is checked by triage.' >> "$GITHUB_STEP_SUMMARY"
else
  echo 'configured=false' >> "$GITHUB_OUTPUT"
  echo 'Issue assessment was not run: COPILOT_GITHUB_TOKEN is unavailable. Configure a credential with Copilot access to restore assessment. This guard does not restore triage or validate a token.' >> "$GITHUB_STEP_SUMMARY"
  echo '::warning::Issue assessment not run: Copilot credential unavailable.'
fi
