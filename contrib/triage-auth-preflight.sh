#!/usr/bin/env bash
# Owner disabled Copilot assessment. Never read a token or enable a provider.
set -euo pipefail
echo 'configured=false' >> "$GITHUB_OUTPUT"
echo 'Issue assessment was not run: Copilot assessment is disabled. No provider is configured or requested.' >> "$GITHUB_STEP_SUMMARY"
echo '::warning::Issue assessment not run: Copilot assessment disabled.'
