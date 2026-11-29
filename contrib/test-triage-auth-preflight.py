#!/usr/bin/env python3
"""Offline contract tests for issue assessment's missing-auth preflight."""
import pathlib
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]


class TriageAuthPreflight(unittest.TestCase):
    def test_caller_gates_reusable_job_on_explicit_configuration_output(self):
        workflow = (ROOT / '.github/workflows/issue-assessment.yml').read_text()
        self.assertIn('needs: credentials', workflow)
        self.assertIn("needs.credentials.outputs.configured == 'true'", workflow)
        self.assertIn('COPILOT_GITHUB_TOKEN: ${{ secrets.COPILOT_GITHUB_TOKEN }}', workflow)
        self.assertIn('configured: ${{ steps.check.outputs.configured }}', workflow)
        self.assertIn('bash contrib/triage-auth-preflight.sh', workflow)

    def run_guard(self, token):
        import os
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            output = pathlib.Path(directory) / 'output'
            summary = pathlib.Path(directory) / 'summary'
            environment = {**os.environ, 'COPILOT_GITHUB_TOKEN': token,
                           'GITHUB_OUTPUT': str(output), 'GITHUB_STEP_SUMMARY': str(summary)}
            result = subprocess.run(['bash', str(ROOT / 'contrib/triage-auth-preflight.sh')],
                                    env=environment, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            return output.read_text(), summary.read_text(), result.stdout + result.stderr

    def test_missing_token_is_explicit_unavailable_not_successful_triage(self):
        output, summary, console = self.run_guard('')
        self.assertEqual(output, 'configured=false\n')
        self.assertIn('not run', summary)
        self.assertIn('COPILOT_GITHUB_TOKEN', summary)
        self.assertNotIn('success', summary.lower())

    def test_configured_token_is_never_echoed(self):
        sentinel = 'offline-test-sentinel-not-a-credential'
        output, summary, console = self.run_guard(sentinel)
        self.assertEqual(output, 'configured=true\n')
        self.assertNotIn(sentinel, output + summary + console)


if __name__ == '__main__':
    unittest.main()
