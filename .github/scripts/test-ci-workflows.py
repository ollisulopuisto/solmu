"""Regression tests for literal workflow routing without third-party modules."""
from pathlib import Path
import json
import os
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def workflow(name):
    return (ROOT / '.github' / 'workflows' / name).read_text()


def gallery_script():
    return (ROOT / '.github' / 'scripts' / 'macos-gallery.sh').read_text()


def run_block(text, marker):
    block = text.split(marker, 1)[1]
    lines = []
    for line in block.splitlines():
        if line and not line.startswith('          '):
            break
        lines.append(line[10:] if line.startswith('          ') else line)
    return '\n'.join(lines)


class WorkflowTests(unittest.TestCase):
    def test_baseline_mode_skips_only_gallery_and_keeps_startup_and_about(self):
        text = workflow('ci.yml')
        script_text = gallery_script()
        # The gallery and About check live once, in the shared script.
        self.assertEqual(script_text.count('if [ "$scenes" = baseline ]; then scenes=""; fi'), 1)
        self.assertEqual(script_text.count('python3 .github/scripts/ci-scope.py --gallery'), 1)
        self.assertNotIn("all_scenes='", text + script_text)
        # Startup launch in the PR gate and the test matrix; gallery launch
        # and About launch in the script.
        self.assertEqual(text.count('--demo-shot-delay 8000'), 2)
        self.assertEqual(script_text.count('--demo-shot-delay 8000'), 2)
        self.assertIn('[ "$REF_TYPE" = tag ]', text)
        for selected in ['full', 'baseline', 'refined-thread,dark']:
            script = 'scenes="all-one all-two"; SELECTED_SCENES="$1"; if [ -n "$SELECTED_SCENES" ] && [ "$SELECTED_SCENES" != full ]; then scenes="$SELECTED_SCENES"; fi; if [ "$scenes" = baseline ]; then scenes=""; fi; for page in $scenes; do echo "$page"; done'
            out = subprocess.check_output(['bash', '-eu', '-c', script, 'test', selected]).decode().split()
            self.assertEqual(out, ['all-one', 'all-two'] if selected == 'full' else [] if selected == 'baseline' else [selected])

    def test_trial_is_explicit_and_selects_only_requested_native_target(self):
        text = workflow('trial-binaries.yml')
        trigger = text.split('on:', 1)[1].split('permissions:', 1)[0]
        self.assertNotIn('pull_request:', trigger)
        self.assertNotIn('push:', trigger)
        self.assertIn('workflow_dispatch:', trigger)
        block = run_block(text, '        run: |\n')
        targets = ['aarch64-apple-darwin', 'x86_64-apple-darwin',
                   'x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc']
        for target in targets + ['all', 'shots-only', 'whisper-helper', 'whisper-smoke', 'invalid']:
            with tempfile.NamedTemporaryFile() as out:
                env = dict(os.environ, TARGET=target, GITHUB_OUTPUT=out.name)
                result = subprocess.run(['bash', '-eu', '-c', block], env=env, capture_output=True)
                if target == 'invalid':
                    self.assertNotEqual(result.returncode, 0)
                else:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    rows = json.loads(Path(out.name).read_text().split('=', 1)[1])['include']
                    self.assertEqual([r['target'] for r in rows], targets if target == 'all' else [] if target in ['shots-only', 'whisper-helper', 'whisper-smoke'] else [target])
        self.assertIn('fromJSON(needs.select.outputs.matrix)', text)
        self.assertIn('FAST_BEEPER_UPLOAD_ARTIFACTS', text)

    def test_manual_mac_version_is_accepted_by_native_packaging(self):
        text = workflow('release.yml')
        block = run_block(text.split('name: Resolve version and DMG name', 1)[1], '        run: |\n')
        for event, tag in [('workflow_dispatch', 'main'), ('push', 'v0.24.0'), ('push', 'v0.25.0-rc.2')]:
            script = block.replace('${{ github.event_name }}', event).replace('${{ github.run_number }}', '7').replace("${{ inputs.macos_arch || 'arm64' }}", 'arm64')
            with tempfile.NamedTemporaryFile() as out:
                env = dict(os.environ, GITHUB_REF_NAME=tag, GITHUB_ENV=out.name)
                result = subprocess.run(['bash', '-eu', '-c', script], cwd=ROOT, env=env, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                values = dict(line.split('=', 1) for line in Path(out.name).read_text().splitlines())
                self.assertRegex(values['PACKAGE_VERSION'], r'^\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?$')
                if event == 'workflow_dispatch':
                    self.assertTrue(values['PACKAGE_VERSION'].endswith('-alpha.7'))
                    self.assertTrue(values['DMG_NAME'].endswith('-manual.7-macos-arm64.dmg'))
                else:
                    self.assertEqual(values['PACKAGE_VERSION'], tag[1:])
                    self.assertEqual(values['DMG_NAME'], f'solmu-{tag}-macos-universal.dmg')
        self.assertIn('--version "$PACKAGE_VERSION" --target "$PACKAGE_TARGET"', text)
        self.assertIn("if: github.event_name == 'workflow_dispatch'", text)

    def test_manual_mac_architecture_choice_and_tag_universal(self):
        text = workflow('release.yml')
        self.assertIn('default: arm64', text)
        block = run_block(text.split('name: Resolve version and DMG name', 1)[1], '        run: |\n')
        for event, choice, expected in [('workflow_dispatch', 'arm64', 'arm64'), ('workflow_dispatch', 'universal', 'universal'), ('push', 'arm64', 'universal')]:
            script = block.replace('${{ github.event_name }}', event).replace('${{ github.run_number }}', '7').replace("${{ inputs.macos_arch || 'arm64' }}", choice)
            with tempfile.NamedTemporaryFile() as out:
                result = subprocess.run(['bash', '-eu', '-c', script], cwd=ROOT, env=dict(os.environ, GITHUB_REF_NAME='v0.24.6', GITHUB_ENV=out.name), capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                values = dict(line.split('=', 1) for line in Path(out.name).read_text().splitlines())
                self.assertEqual(values['MACOS_ARCH'], expected)
                self.assertEqual(values['PACKAGE_TARGET'], 'macos-' + expected)
                self.assertTrue(values['DMG_NAME'].endswith('-macos-' + expected + '.dmg'))

    def test_mac_build_and_verification_use_exact_selected_slices(self):
        build = ROOT / 'packaging/macos/build-release.sh'
        verify = ROOT / 'packaging/macos/verify-architectures.sh'
        for architecture in ['arm64', 'universal', 'invalid']:
            with tempfile.TemporaryDirectory() as directory:
                work = Path(directory)
                bin_dir = work / 'bin'
                bin_dir.mkdir()
                for name in ['cargo', 'rustup', 'lipo']:
                    stub = bin_dir / name
                    stub.write_text('#!/bin/bash\nset -eu\necho "' + name + ' $*" >> "$LOG"\n' +
                        ('mkdir -p "target/$5/release"; touch "target/$5/release/solmu"\n' if name == 'cargo' else '') +
                        ('if [ "$1" = -archs ]; then echo "$SLICES"; else touch "${@: -1}"; fi\n' if name == 'lipo' else ''))
                    stub.chmod(0o755)
                env = dict(os.environ, PATH=str(bin_dir) + ':' + os.environ['PATH'], LOG=str(work/'calls'), SLICES='arm64')
                result = subprocess.run(['bash', str(build), architecture], cwd=work, env=env, capture_output=True)
                if architecture == 'invalid':
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse((work/'calls').exists())
                    continue
                self.assertEqual(result.returncode, 0, result.stderr)
                calls = (work/'calls').read_text()
                self.assertIn('aarch64-apple-darwin', calls)
                self.assertEqual('x86_64-apple-darwin' in calls, architecture == 'universal')
                self.assertTrue((work/'macos-binary/solmu').exists())
                for slices in ['arm64', 'x86_64 arm64', 'x86_64']:
                    env['SLICES'] = slices
                    result = subprocess.run(['bash', str(verify), 'app-binary', architecture], env=env, capture_output=True)
                    self.assertEqual(result.returncode == 0, slices == ('arm64' if architecture == 'arm64' else 'x86_64 arm64'))
        verifier = (ROOT / 'packaging/macos/verify.sh').read_text()
        self.assertIn('verify_architectures "$app/Contents/MacOS/solmu"', verifier)
        self.assertIn('verify_architectures "$app/Contents/MacOS/solmu-client"', verifier)

    def test_optional_helper_routing_signing_and_artifact_guards(self):
        trial = workflow('trial-binaries.yml')
        caller = trial.split('  whisper-helper:', 1)[1].split('  build:', 1)[0]
        helper = workflow('whisper-helper.yml')
        for text in [caller, helper]:
            self.assertIn("github.event.repository.private == false", text)
            self.assertIn("github.ref == format('refs/heads/{0}', github.event.repository.default_branch)", text)
        self.assertIn("inputs.target != 'whisper-helper'", trial.split('  build:', 1)[1])
        self.assertIn("inputs.target == 'whisper-helper'", caller)
        self.assertIn("if: vars.FAST_BEEPER_UPLOAD_ARTIFACTS == 'true'", helper)
        self.assertIn('retention-days: 1', helper)
        self.assertLess(helper.index('Build standalone optional helper'), helper.index('Set up signing credentials'))

    def test_optional_helper_has_a_baseline_intel_cpu(self):
        script = ROOT / 'packaging/macos/build-whisper-helper.sh'
        for arch in ['x86_64', 'arm64']:
            with tempfile.TemporaryDirectory() as directory:
                work = Path(directory)
                bin_dir = work / 'bin'
                bin_dir.mkdir()
                source = work / 'source'
                source.mkdir()
                (source / 'LICENSE').write_text('fixture')
                output = work / 'output'
                for name, body in {
                    'cmake': 'echo "$*" >> "$LOG"\nif [ "$1" = --build ]; then mkdir -p "$2/bin"; touch "$2/bin/whisper-cli"; fi\n',
                    'otool': 'echo fixture\necho " /usr/lib/libSystem.B.dylib (compatibility version 1)"\n',
                    'lipo': 'exit 0\n',
                }.items():
                    stub = bin_dir / name
                    stub.write_text('#!/bin/bash\nset -eu\n' + body)
                    stub.chmod(0o755)
                env = dict(os.environ, PATH=str(bin_dir)+':'+os.environ['PATH'], LOG=str(work/'calls'))
                result = subprocess.run(['bash', str(script), str(source), str(output), arch], env=env, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                calls = (work/'calls').read_text()
                self.assertIn('-DGGML_NATIVE=OFF', calls)
                for instruction in ['AVX', 'AVX2', 'FMA', 'F16C', 'BMI2', 'SSE42']:
                    self.assertEqual('-DGGML_'+instruction+'=OFF' in calls, arch == 'x86_64', instruction)

    def test_helper_matrix_is_unsigned_uncached_and_covers_all_platforms(self):
        text = workflow('whisper-helper-matrix.yml')
        # Unsigned Linux/Windows archives may be uploaded as short-retention
        # artifacts for release assembly; exactly these four names, never the
        # signed macOS artifacts, never with secrets, and never cached.
        import re
        # One upload step per unsigned job (the matrix expands the legs).
        uploads = re.findall(r'name: (optional-whisper-[^\n]+)', text)
        self.assertEqual(sorted(uploads), sorted([
            'optional-whisper-linux-${{ matrix.arch }}',
            'optional-whisper-windows-${{ matrix.arch_name }}',
        ]))
        self.assertEqual(text.count('retention-days: 5'), 2)
        self.assertEqual(text.count('if-no-files-found: error'), 2)
        self.assertNotIn('actions/cache', text)
        self.assertNotIn('${{ secrets.', text)
        self.assertNotIn('uses: ./.github/workflows/whisper-helper.yml', text)
        self.assertNotIn('secrets: inherit', text)
        for target in ['aarch64-apple-darwin', 'x86_64-apple-darwin',
                       'x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu',
                       'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc']:
            self.assertIn(target, text)
        self.assertIn('debian:12', text)
        self.assertIn("github.event.repository.private == false", text)
        self.assertIn('SOLMU_HELPER_METADATA', text)
        self.assertIn('local_whisper_real_recording', text)
        self.assertIn('INSTALLER_REVISION', text)
        for step in ['Inference smoke test', 'metadata', 'fetch-source']:
            self.assertIn(step, text)

    def test_ci_selection_modes(self):
        text = workflow('ci.yml')
        block = run_block(text.split('id: scope', 1)[1], '        run: |\n')
        for event, scope, expected in [
            ('schedule', '', dict(portable=False, native=False, audit=True, nix=False)),
            ('workflow_dispatch', 'fast', dict(portable=True, native=False, audit=False, nix=False)),
            ('workflow_dispatch', 'full', dict(portable=True, native=True, audit=True, nix=True)),
            ('merge_group', '', dict(portable=True, native=True, audit=True, nix=True)),
            ('push', '', dict(portable=True, native=True, audit=True, nix=True)),
        ]:
            with tempfile.NamedTemporaryFile() as out:
                env = dict(os.environ, EVENT_NAME=event, REF_TYPE="branch", REQUESTED_SCOPE=scope,
                           BASE='0' * 40, HEAD='HEAD', GITHUB_OUTPUT=out.name)
                result = subprocess.run(['bash', '-eu', '-c', block], cwd=ROOT, env=env, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                actual = dict(line.split('=') for line in Path(out.name).read_text().splitlines())
                self.assertEqual({k:v for k,v in actual.items() if k != 'scenes'},
                                 {k: str(v).lower() for k, v in expected.items()})

    def test_tag_uses_full_scope_even_when_diff_is_a_safe_module(self):
        text = workflow('ci.yml')
        block = run_block(text.split('id: scope', 1)[1], '        run: |\n')
        # Real non-zero base would otherwise take changed-file selection.
        with tempfile.NamedTemporaryFile() as out:
            env = dict(os.environ, EVENT_NAME='push', REF_TYPE='tag', REQUESTED_SCOPE='',
                       BASE='HEAD', HEAD='HEAD', GITHUB_OUTPUT=out.name)
            subprocess.run(['bash', '-eu', '-c', block], cwd=ROOT, env=env, check=True, capture_output=True)
            actual = dict(line.split('=') for line in Path(out.name).read_text().splitlines())
            self.assertEqual(actual['scenes'], 'full')
            self.assertEqual(actual['native'], 'true')

    def test_full_matrices_belong_to_tags_and_manual_runs(self):
        text = workflow('ci.yml')
        trigger = text.split('on:', 1)[1].split('permissions:', 1)[0]
        self.assertIn('tags: ["v*"]', trigger)
        self.assertIn("github.event_name == 'push' && !startsWith(github.ref, 'refs/tags/')", text)
        # The heavy compile legs skip routine main pushes and PRs alike.
        self.assertEqual(text.count("(github.event_name != 'push' || startsWith(github.ref, 'refs/tags/'))"), 2)

    def test_expensive_checks_follow_selection_and_portable_failure(self):
        text = workflow('ci.yml')
        self.assertEqual(text.count('needs: [changes, portable]'), 7)
        self.assertNotIn('needs: [changes, portable, mac-test]', text)
        self.assertNotIn('needs.mac-test.result', text)
        self.assertEqual(text.count('save-on-pull-request: true'), 3)
        # Only the test matrix passes the selected scenes now; the PR gate
        # runs no gallery.
        self.assertEqual(text.count('SELECTED_SCENES: ${{ needs.changes.outputs.scenes }}'), 1)
        self.assertEqual(gallery_script().count("printf '%s\\n' $scenes | xargs -n1 -P4 bash -c"), 1)
        self.assertIn('"$SELECTED_SCENES" != full', gallery_script())
        self.assertIn('!cancelled() && !failure()', text)

    def test_macos_leg_gates_pull_requests_and_keeps_tag_coverage(self):
        text = workflow('ci.yml')
        # The macOS gate reports under the same name the tag matrix leg uses.
        self.assertIn('name: test (macos-latest)', text)
        block = text.split('  mac-test:', 1)[1].split('  # Linux releases build', 1)[0]
        self.assertIn("github.event_name == 'pull_request'", block)
        self.assertIn("!startsWith(github.ref, 'refs/tags/')", block)
        # Quality, Ubuntu tests and the Nix package report after the gate.
        self.assertEqual(block.count('needs: [changes, portable]'), 1)
        # The tag/merge-queue/manual test matrix still carries macOS.
        self.assertIn('["ubuntu-latest", "macos-latest", "windows-latest"]', text)
        self.assertIn("vars.FAST_BEEPER_UPLOAD_ARTIFACTS == 'true'", text)
        self.assertIn('cancel-in-progress: true', workflow('flatpak.yml'))
        self.assertIn("upload-artifact: ${{ vars.FAST_BEEPER_UPLOAD_ARTIFACTS == 'true' }}", workflow('flatpak.yml'))


    def test_linux_tag_releases_publish_an_attested_scheduler_binary(self):
        text = workflow('release.yml')
        package = text.split('      - name: Package\n', 1)[1].split('name: Windows Installer package', 1)[0]
        attest = text.split('name: Attest release packages', 1)[1].split('uses: actions/upload-artifact', 1)[0]
        upload = text.split('          name: ${{ matrix.target }}\n', 1)[1].split('if-no-files-found', 1)[0]
        # Existing packages keep their attestation and upload.
        self.assertIn('dist/*.tar.gz', attest)
        self.assertIn('dist/*.tar.gz', upload)
        # The scheduler is a separate, versioned, per-target Linux asset...
        self.assertIn('solmu-scheduler-${GITHUB_REF_NAME}-${{ matrix.target }}', package)
        self.assertIn('release/solmu-scheduler', package)
        # ...attested like the packages, and uploaded with them.
        self.assertIn('dist/solmu-scheduler-*', attest)
        self.assertIn('dist/solmu-scheduler-*', upload)
        # A broken or mislabelled binary stops the release: it must answer
        # --version with the tag's version before it is attested.
        self.assertIn('--version', package)
        self.assertIn('${GITHUB_REF_NAME#v}', package)

    def test_release_candidate_tags_pass_the_version_checks(self):
        text = workflow('release.yml')
        check = run_block(text, '      - name: Check release version\n        shell: bash\n        run: |\n')
        lines = [line.strip() for line in text.splitlines()]
        start = lines.index('expected="${GITHUB_REF_NAME#v}"')
        end = next(i for i in range(start, len(lines)) if lines[i].startswith('test "$("$scheduler" --version)"'))
        expect = '\n'.join(lines[start:end + 1])
        # The scheduler's --version always prints the Cargo version; a
        # candidate tag must still be accepted against it.
        with tempfile.TemporaryDirectory() as work:
            Path(work, 'Cargo.toml').write_text('[package]\nversion = "26.11.18"\n')
            fake = Path(work, 'scheduler')
            fake.write_text('#!/bin/sh\necho "solmu-scheduler 26.11.18"\n')
            fake.chmod(0o755)

            def passes(script, tag):
                env = dict(os.environ, GITHUB_REF_NAME=tag)
                body = f'scheduler=./scheduler\n{script}\n'
                return subprocess.run(['bash', '-eu', '-c', body], cwd=work, env=env,
                                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0

            for name, script in [('Cargo version check', check), ('scheduler version check', expect)]:
                with self.subTest(name):
                    # Positive control: the exact release tag is accepted.
                    self.assertTrue(passes(script, 'v26.11.18'), 'the plain release tag must pass')
                    self.assertTrue(passes(script, 'v26.11.18-rc.1'), 'a release candidate must pass')
                    self.assertTrue(passes(script, 'v26.11.18-rc.12'))
                    # Anything else is still refused.
                    for bad in ['v26.11.19', 'v26.11.19-rc.1', 'v26.11.18-beta.1', 'v26.11.18-rc', 'v26.11.18rc.1', 'v26.11.18-']:
                        self.assertFalse(passes(script, bad), f'{bad} must be refused')

    def test_screenshot_gallery_runs_four_launches_at_a_time(self):
        text = workflow('ci.yml')
        # The one shared gallery loop. Each launch waits 8 seconds, so the
        # width sets the gallery's time.
        script_text = gallery_script()
        self.assertEqual(script_text.count('xargs -n1 -P4 bash -c'), 1, 'gallery launches four at a time')
        self.assertNotIn('xargs -n1 -P2 bash -c', text + script_text)
        self.assertEqual(text.count('xargs'), 0, 'no inline gallery loop is left in ci.yml')
        # Positive control: the loop is still found by its launch line.
        self.assertEqual(script_text.count('--demo-shot-delay 8000'), 2)

    def test_main_pushes_are_not_cancelled_before_they_save_the_build_cache(self):
        text = workflow('ci.yml')
        line = next(l.strip() for l in text.splitlines() if l.strip().startswith('cancel-in-progress:'))
        # Positive control: the line is the concurrency setting, not another key.
        self.assertIn('ci-${{ github.workflow }}', text.split('cancel-in-progress:', 1)[0].rsplit('concurrency:', 1)[1])
        # A push to main saves the cache that pull requests restore. A later
        # push must not cancel it first, or the cache is never written and
        # every pull request builds cold.
        self.assertIn('github.event_name', line, f'cancellation must depend on the event: {line}')
        self.assertIn("'push'", line, f'pushes must not be cancelled: {line}')

    def test_gallery_runs_nightly_and_beside_the_dmg_build_not_on_every_pull_request(self):
        ci = workflow('ci.yml')
        release = workflow('release.yml')
        script = ROOT / '.github' / 'scripts' / 'macos-gallery.sh'
        # One shared script holds the 97-scene gallery and the About check.
        self.assertTrue(script.exists(), 'the gallery must live in .github/scripts/macos-gallery.sh')
        body = script.read_text()
        for needle in ['ci-scope.py --gallery', 'xargs -n1', 'about-review']:
            self.assertIn(needle, body)

        def job_block(text, name):
            marker = f'\n  {name}:\n'
            self.assertIn(marker, text, f'job {name} must exist')
            lines = []
            for line in text.split(marker, 1)[1].splitlines():
                if line and not line.startswith('   '):
                    break
                lines.append(line)
            return '\n'.join(lines)

        # The pull-request gate keeps the tests, the demo build and one launch.
        gate = job_block(ci, 'mac-test')
        for needle in ['xargs', '--gallery', 'about-review', 'macos-gallery.sh']:
            self.assertNotIn(needle, gate, f'the PR gate must not run the gallery ({needle})')
        self.assertIn('Build macOS demo', gate)
        self.assertIn('--demo-shot "$RUNNER_TEMP/solmu-content.png"', gate)
        # Tags, merge queues and manual full runs keep the whole gallery.
        matrix = job_block(ci, 'test')
        self.assertIn('bash .github/scripts/macos-gallery.sh', matrix)
        # Nightly on main.
        nightly = job_block(ci, 'mac-gallery')
        self.assertIn("github.event_name == 'schedule'", nightly)
        self.assertIn('runs-on: macos-latest', nightly)
        self.assertIn('bash .github/scripts/macos-gallery.sh', nightly)
        # Beside the DMG build, without delaying it.
        beside = job_block(release, 'macos-gallery')
        self.assertIn("github.event_name == 'workflow_dispatch'", beside)
        self.assertIn('runs-on: macos-latest', beside)
        self.assertIn('bash .github/scripts/macos-gallery.sh', beside)
        self.assertNotIn('macos-gallery', job_block(release, 'macos'), 'the DMG must not wait for the gallery')


if __name__ == '__main__':
    unittest.main()
