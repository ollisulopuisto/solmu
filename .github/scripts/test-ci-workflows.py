"""Regression tests for literal workflow routing without third-party modules."""
from pathlib import Path
import json
import os
import re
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


def workflow_files():
    return sorted((ROOT / '.github').rglob('*.y*ml'))


def code_lines(text):
    return [line for line in text.splitlines() if line.strip() and not line.strip().startswith('#')]


def indented_blocks(text, key, indent):
    """The lines under every `key:` at exactly this indentation."""
    blocks, block = [], None
    for line in code_lines(text):
        depth = len(line) - len(line.lstrip())
        if block is not None and depth > indent:
            block.append(line)
            continue
        block = None
        if depth == indent and re.fullmatch(re.escape(key) + r':(\s*[|>]?-?)', line.strip()):
            block = []
            blocks.append(block)
    return ['\n'.join(block) for block in blocks]


def job_steps(text):
    """Every step of every job, as text starting at its dash."""
    steps = []
    for block in indented_blocks(text, 'steps', 4):
        for line in block.splitlines():
            if line.startswith('      - '):
                steps.append([])
            steps[-1].append(line)
    return ['\n'.join(step) for step in steps]


def scripts(step):
    """The step's `run:` text, on one line or as a block."""
    single = re.findall(r'^\s+(?:- )?run: (?![|>])(.+)$', step, re.M)
    lines, block = [], False
    for line in step.splitlines():
        if re.match(r'\s+(- )?run: [|>]', line):
            block = True
        elif block and not line.startswith('          '):
            block = False
        elif block:
            lines.append(line)
    return '\n'.join(single + lines)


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

    def resolve_block(self):
        text = workflow('release.yml')
        return run_block(text.split('name: Resolve version and DMG name', 1)[1], '        run: |\n')

    def run_resolve(self, version, arch):
        with tempfile.NamedTemporaryFile() as out:
            env = dict(os.environ, VERSION=version, ARCH=arch, GITHUB_ENV=out.name)
            result = subprocess.run(['bash', '-eu', '-c', self.resolve_block()], cwd=ROOT, env=env, capture_output=True)
            values = dict(line.split('=', 1) for line in Path(out.name).read_text().splitlines())
            return result.returncode, values

    def cargo_version(self):
        import re
        return re.search(r'^version = "([^"]+)"$', (ROOT / 'Cargo.toml').read_text(), re.M).group(1)

    def test_a_build_reports_the_cargo_version_without_a_suffix(self):
        version = self.cargo_version()
        code, values = self.run_resolve(version, 'arm64')
        self.assertEqual(code, 0)
        # native-packages, the bundle and the DMG name all carry the plain
        # version: no -manual.N or -alpha.N any more.
        self.assertEqual(values['PACKAGE_VERSION'], version)
        self.assertEqual(values['APP_VERSION'], version)
        self.assertEqual(values['DMG_NAME'], f'solmu-v{version}-macos-arm64.dmg')
        self.assertRegex(values['PACKAGE_VERSION'], r'^\d+\.\d+\.\d+$')
        # A version that is not the checked-out Cargo version is refused.
        code, _ = self.run_resolve('1.2.3', 'arm64')
        self.assertNotEqual(code, 0)
        text = workflow('release.yml')
        self.assertIn('--version "$PACKAGE_VERSION" --target "$PACKAGE_TARGET"', text)
        self.assertNotIn('-manual.', text)
        self.assertNotIn('-alpha.', text)
        self.assertIn('test "$(macos-binary/solmu --version)" = "solmu $VERSION"', text)

    def test_manual_mac_architecture_choice(self):
        text = workflow('release.yml')
        self.assertIn('default: arm64', text)
        self.assertIn("ARCH: ${{ inputs.macos_arch || 'arm64' }}", text)
        version = self.cargo_version()
        for choice in ['arm64', 'universal']:
            code, values = self.run_resolve(version, choice)
            self.assertEqual(code, 0)
            self.assertEqual(values['MACOS_ARCH'], choice)
            self.assertEqual(values['PACKAGE_TARGET'], 'macos-' + choice)
            self.assertTrue(values['DMG_NAME'].endswith('-macos-' + choice + '.dmg'))
        code, _ = self.run_resolve(version, 'x86_64')
        self.assertNotEqual(code, 0)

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


    def stub_path(self, work, scripts):
        bin_dir = Path(work) / 'bin'
        bin_dir.mkdir()
        for name, body in scripts.items():
            stub = bin_dir / name
            stub.write_text('#!/bin/bash\n' + body)
            stub.chmod(0o755)
        return str(bin_dir) + ':' + os.environ['PATH']

    def test_a_build_runs_from_main_and_refuses_a_built_version(self):
        text = workflow('release.yml')
        block = run_block(text, '      - name: Read the version and refuse a built one\n        id: version\n        env:\n          REF: ${{ github.ref }}\n          REPOSITORY: ${{ github.repository }}\n        run: |\n')
        with tempfile.TemporaryDirectory() as work:
            # git ls-remote answers from $TAGGED; everything else is real git.
            path = self.stub_path(work, {'git': 'if [ "$1" = ls-remote ]; then [ "$TAGGED" = yes ]; exit; fi\nexec /usr/bin/git "$@"\n'})

            def run(ref, tagged):
                with tempfile.NamedTemporaryFile() as out:
                    env = dict(os.environ, PATH=path, REF=ref, REPOSITORY='o/r', TAGGED=tagged, GITHUB_OUTPUT=out.name)
                    result = subprocess.run(['bash', '-eu', '-c', block], cwd=ROOT, env=env, capture_output=True, text=True)
                    return result.returncode, Path(out.name).read_text(), result.stderr

            code, output, err = run('refs/heads/main', 'no')
            self.assertEqual(code, 0, err)
            self.assertEqual(output.strip(), f'version={self.cargo_version()}')
            code, _, err = run('refs/heads/main', 'yes')
            self.assertNotEqual(code, 0)
            self.assertIn('already built', err)
            code, _, err = run('refs/heads/feature', 'no')
            self.assertNotEqual(code, 0)
            self.assertIn('main only', err)

    def test_builds_are_prereleases_and_no_tag_push_builds(self):
        text = workflow('release.yml')
        trigger = text.split('\non:', 1)[1].split('\npermissions:', 1)[0]
        # A v* tag is created by the build's own release; a pushed tag must
        # not start another build or publish around promotion.
        self.assertIn('workflow_dispatch:', trigger)
        self.assertNotIn('push:', trigger)
        self.assertNotIn('tags:', trigger)
        publish = text.split('name: Publish the build as a prerelease', 1)[1]
        for needle in ['tag_name: v${{ env.VERSION }}', 'target_commitish: ${{ github.sha }}',
                       'draft: false', 'prerelease: true', 'make_latest: false',
                       'files: dist/${{ env.DMG_NAME }}']:
            self.assertIn(needle, publish)
        # No signing, no checksums and no draft asset drop in a build.
        code = '\n'.join(line for line in text.splitlines() if not line.strip().startswith('#'))
        self.assertIn('make_latest', code, 'positive control: comments are dropped, code is kept')
        for needle in ['manual-macos', 'sign-release', 'checksums', 'release-signing', 'SOLMU_UPDATE_SIGNING_KEY']:
            self.assertNotIn(needle, code)
        self.assertLess(text.index('name: Attest macOS package'), text.index('name: Publish the build as a prerelease'))
        self.assertIn('group: release-build', text)
        self.assertIn('cancel-in-progress: false', text)

    def test_promotion_signs_first_then_makes_the_release_latest(self):
        text = workflow('promote.yml')
        release = workflow('release.yml')
        trigger = text.split('\non:', 1)[1].split('\npermissions:', 1)[0]
        self.assertIn('workflow_dispatch:', trigger)
        self.assertNotIn('push:', trigger)
        self.assertIn("if: github.ref_type == 'tag' && startsWith(github.ref_name, 'v')", text)
        self.assertIn('environment: release-signing', text)
        # sign-release at the same native-packages commit as the build's attest.
        import re
        pins = set(re.findall(r'crmne/native-packages/\.github/actions/\w[\w-]*@([0-9a-f]{40})', text + release))
        self.assertEqual(len(pins), 1, pins)
        self.assertIn('crmne/native-packages/.github/actions/sign-release@', text)
        for needle in ['public-key: assets/update-public-key.hex', 'key-env: SOLMU_UPDATE_SIGNING_KEY',
                       'SOLMU_UPDATE_SIGNING_KEY: ${{ secrets.SOLMU_UPDATE_SIGNING_KEY }}',
                       'gh attestation verify', '--repo "$REPOSITORY"', '--source-digest "$GITHUB_SHA"']:
            self.assertIn(needle, text)
        order = [text.index(step) for step in [
            'name: Verify the build attestation', 'name: Sign the checksums',
            'name: Upload the signed checksums', 'name: Make it the latest release']]
        self.assertEqual(order, sorted(order), 'verify, sign, upload, then promote')
        patch = text.split('name: Make it the latest release', 1)[1]
        self.assertIn('prerelease: false', patch)
        self.assertIn('make_latest: "true"', patch)
        self.assertIn('releases/latest', patch)

    def test_a_trial_version_is_signed_but_never_the_latest_release(self):
        text = workflow('promote.yml')
        trigger = text.split('\non:', 1)[1].split('\npermissions:', 1)[0]
        audience = trigger.split('audience:', 1)[1].split('since:', 1)[0]
        self.assertIn('default: everyone', audience)
        self.assertIn('options: [everyone, trial]', audience)
        signing, rest = text.split('name: Offer it as a trial version', 1)
        trial, latest = rest.split('name: Make it the latest release', 1)
        # Every check and the signature come before, whoever gets the build.
        for step in ['name: Verify the build attestation', 'name: Sign the checksums',
                     'name: Upload the signed checksums']:
            self.assertIn(step, signing)
        self.assertNotIn('inputs.audience', signing)
        self.assertIn("if: inputs.audience == 'trial'", trial)
        self.assertIn("if: inputs.audience == 'everyone'", latest)

        block = run_block(text, "      - name: Offer it as a trial version\n        if: inputs.audience == 'trial'\n        env:\n          RELEASE: ${{ steps.build.outputs.release }}\n          VERSION: ${{ steps.build.outputs.version }}\n        run: |\n")
        for released, accepted in [('v26.1.1', True), ('v26.1.2', False)]:
            with self.subTest(latest=released), tempfile.TemporaryDirectory() as work:
                Path(work, 'release-notes.md').write_text('## 26.1.2\n\n- A note.\n')
                path = self.stub_path(work, {
                    'gh': f'case "$*" in *PATCH*) cat > {work}/sent.json ;; *) echo {released} ;; esac\n',
                })
                env = dict(os.environ, PATH=path, RUNNER_TEMP=work, TAG='v26.1.2', VERSION='26.1.2',
                           REPOSITORY='example/solmu', RELEASE='7')
                run = subprocess.run(['bash', '-e', '-o', 'pipefail', '-c', block], env=env,
                                     capture_output=True, text=True)
                self.assertEqual(run.returncode == 0, accepted, run.stderr)
                sent = json.loads(Path(work, 'sent.json').read_text())
                self.assertIs(sent['prerelease'], True)
                self.assertEqual(sent['make_latest'], 'false')
                self.assertIn('Trial version 26.1.2', sent['body'])
                self.assertIn('- A note.', sent['body'])

    def test_promotion_accepts_only_a_published_prerelease_build(self):
        text = workflow('promote.yml')
        block = run_block(text, '      - name: Check the build\n        id: build\n        run: |\n')
        version = self.cargo_version()
        dmg = f'solmu-v{version}-macos-arm64.dmg'
        good = dict(id=7, draft=False, prerelease=True, assets=[dict(name=dmg, id=9)])
        cases = [
            (f'v{version}', good, 'yes', True),
            (f'v{version}', dict(good, draft=True), 'yes', False),
            (f'v{version}', dict(good, prerelease=False), 'yes', False),
            (f'v{version}', dict(good, assets=[dict(name=dmg.replace('arm64', 'universal'), id=9)]), 'yes', False),
            (f'v{version}', good, 'no', False),
            ('v1.2.3', good, 'yes', False),
            (f'v{version}-rc.1', good, 'yes', False),
        ]
        for tag, release, on_main, accepted in cases:
            with self.subTest(tag=tag, release=release, on_main=on_main), tempfile.TemporaryDirectory() as work:
                Path(work, 'fixture.json').write_text(json.dumps(release))
                path = self.stub_path(work, {
                    'gh': f'cat {work}/fixture.json\n',
                    'git': 'case "$1" in fetch) exit 0 ;; merge-base) [ "$ON_MAIN" = yes ]; exit ;; esac\nexec /usr/bin/git "$@"\n',
                })
                with tempfile.NamedTemporaryFile() as out:
                    env = dict(os.environ, PATH=path, TAG=tag, REPOSITORY='o/r', GITHUB_SHA='0' * 40,
                               RUNNER_TEMP=work, ON_MAIN=on_main, GITHUB_OUTPUT=out.name)
                    result = subprocess.run(['bash', '-eu', '-c', block], cwd=ROOT, env=env, capture_output=True, text=True)
                    self.assertEqual(result.returncode == 0, accepted, result.stderr)
                    if accepted:
                        values = dict(line.split('=', 1) for line in Path(out.name).read_text().splitlines())
                        self.assertEqual(values, dict(version=version, dmg=dmg, asset='9', release='7'))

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


    def test_no_workflow_hands_every_secret_to_code_that_can_change(self):
        # `secrets: inherit` passes the signing certificate too. Another
        # repository can move a tag or a branch, but not a commit.
        for path in sorted((ROOT / '.github' / 'workflows').glob('*.yml')):
            job = ''
            for line in path.read_text().splitlines():
                text = line.split(' #', 1)[0].strip()
                if text.startswith('uses:'):
                    job = text.removeprefix('uses:').strip()
                if text == 'secrets: inherit' and not job.startswith('./'):
                    with self.subTest(workflow=path.name):
                        self.assertRegex(job, r'@[0-9a-f]{40}$')

    def test_every_action_is_pinned_to_a_commit_and_names_its_version(self):
        # Another repository can move a tag or a branch, but not a commit.
        seen = 0
        for path in workflow_files():
            for line in code_lines(path.read_text()):
                if not re.match(r'\s*(- )?uses:', line):
                    continue
                seen += 1
                with self.subTest(workflow=path.name, line=line.strip()):
                    self.assertRegex(line, r'uses: (\./\S+|[\w.-]+/[\w./-]+@[0-9a-f]{40} # (v\d[\w.]*|stable))$')
        self.assertGreater(seen, 60, 'positive control: the actions are found')

    def test_no_secret_is_in_the_environment_of_a_whole_workflow_or_job(self):
        shared = 0
        for path in workflow_files():
            text = path.read_text()
            for indent in (0, 4):
                for block in indented_blocks(text, 'env', indent):
                    shared += 1
                    with self.subTest(workflow=path.name, indent=indent):
                        self.assertNotIn('secrets.', block)
        self.assertGreater(shared, 3, 'positive control: shared environments are found')

    def test_release_secrets_reach_only_the_step_that_uses_them(self):
        apple = ['secrets.BUILD_CERTIFICATE_BASE64', 'secrets.P12_PASSWORD',
                 'secrets.APPLE_ID', 'secrets.APPLE_APP_PASSWORD']
        text = workflow('release.yml')
        steps = {re.search(r'(?:name|uses): (.+)', step).group(1): step for step in job_steps(text)}
        for secret in apple:
            with self.subTest(secret=secret):
                self.assertEqual(text.count(secret), 1)
                self.assertEqual([name for name, step in steps.items() if secret in step],
                                 ['Package, sign and notarize macOS app'])
        self.assertEqual([name for name, step in steps.items() if 'GIPHY_KEY' in step],
                         ['Build selected Mac architectures'])

    def test_a_checkout_does_not_leave_its_token_for_later_steps(self):
        checkouts = 0
        for path in workflow_files():
            for step in job_steps(path.read_text()):
                if 'uses: actions/checkout@' not in step:
                    continue
                checkouts += 1
                with self.subTest(workflow=path.name, checkout=checkouts):
                    self.assertIn('persist-credentials: false', step)
        self.assertGreater(checkouts, 20, 'positive control: the checkouts are found')

    def test_only_a_job_that_writes_may_write(self):
        for path in sorted((ROOT / '.github' / 'workflows').glob('*.yml')):
            with self.subTest(workflow=path.name):
                shared = indented_blocks(path.read_text(), 'permissions', 0)
                self.assertEqual(len(shared), 1, 'the workflow states its permissions')
                self.assertNotIn('write', shared[0])

    def test_scripts_read_outside_values_from_the_environment(self):
        # A value pasted into a script is run as part of it. A matrix is
        # written in the workflow; everything else comes through `env`.
        found = 0
        for path in workflow_files():
            for step in job_steps(path.read_text()):
                for expression in re.findall(r'\$\{\{\s*(.*?)\s*\}\}', scripts(step)):
                    found += 1
                    with self.subTest(workflow=path.name, expression=expression):
                        self.assertRegex(expression, r'^matrix\.[\w-]+$')
        self.assertGreater(found, 10, 'positive control: expressions in scripts are found')

    def test_another_repository_gets_only_the_secrets_it_is_named(self):
        for path in workflow_files():
            job = ''
            for line in code_lines(path.read_text()):
                text = line.strip()
                if text.startswith('uses:'):
                    job = text.removeprefix('uses:').strip()
                if text.startswith('secrets: inherit'):
                    with self.subTest(workflow=path.name, job=job):
                        self.assertTrue(job.startswith('./'))

    def test_the_advisory_check_can_fail_and_judges_a_pull_request_by_its_own_changes(self):
        audit = '\n'.join(indented_blocks(workflow('ci.yml'), 'audit', 2))
        self.assertIn('name: Dependency advisories', audit)
        self.assertNotIn('continue-on-error', audit)
        [step] = [s for s in job_steps(workflow('ci.yml')) if 'scripts/check-advisories.py' in scripts(s)]
        self.assertIn('scripts/check-advisories.py', audit)
        # Only this one command is run, with `echo` in place of Python.
        command = scripts(step).strip()
        self.assertRegex(command, r'\Apython \.github/scripts/check-advisories\.py [^\n;&|]*\Z')
        command = command.replace('python ', 'echo ', 1)
        for base, expected in [('HEAD^1', ['--base', 'HEAD^1']), ('', [])]:
            out = subprocess.check_output(['bash', '-eu', '-c', command], env=dict(os.environ, BASE=base))
            self.assertEqual(out.decode().split()[1:], expected)
        self.assertRegex(step, r"BASE: \$\{\{ .*'pull_request'.*'HEAD\^1' \|\| '' \}\}")
        # The merge commit and its first parent.
        self.assertIn('fetch-depth: 2', audit)


if __name__ == '__main__':
    unittest.main()
