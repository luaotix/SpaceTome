"""Exercise the release step inside a throwaway checkout with synthetic files."""
import io
import json
import os
from contextlib import redirect_stdout
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
import finish_release as cleanup
import test_runs as runs
import build_cache
import pack
import source_bundle
import runtime_inputs
import portable


class ReleaseCleanup(unittest.TestCase):
    def setUp(self):
        work = ROOT / '.artifacts'
        work.mkdir(exist_ok=True)
        cleanup.checked(ROOT, work)
        temp = tempfile.TemporaryDirectory(prefix='cleanup-', dir=work)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve() / 'checkout'
        self.work = self.root / '.artifacts'
        self.work.mkdir(parents=True)
        self.enterContext(redirect_stdout(io.StringIO()))

    def put(self, name, data='synthetic'):
        path = self.root / name
        path.parent.mkdir(exist_ok=True, parents=True)
        path.write_text(data, encoding='utf-8')
        return path

    def test_inventory_does_not_authorize_cleanup(self):
        example = self.put('.artifacts/Study/source/target/debug/untagged', '123')
        self.assertEqual(cleanup.footprint(self.root), {'.artifacts/Study': 3})
        cleanup.finish(self.root, False)
        cleanup.finish(self.root, True)
        self.assertTrue(example.exists())

    def test_spacecolor_build_cache_and_screens(self):
        before = cleanup.runs(self.root)
        dist = self.put('web/dist/Desktop/index.html').parent
        self.put('web/dist/Desktop/color/studio.js')
        self.put('web/dist/unrecognized/index.html')
        protected = self.put('web/dist/unrecognized/color/TrialColorView/Preferences')
        pics = [self.put('.artifacts/screens/' + name) for name in
                ['studio-edited.png', 'palace.png', 'grid-mixed.bmp', 'coords-small-144.bmp', 'jflib-picker-120.bmp']]
        keep = self.put('.artifacts/screens/studio-personal.png')
        launcher = self.put('.artifacts/pairs-launcher-' + '1'*32 + ' (1) 色+#%/result.log')
        cleanup.record_pass(self.root, before)
        cleanup.finish(self.root, True)
        self.assertTrue(keep.exists() and protected.exists())
        self.assertFalse(any(p.exists() for p in [*pics, launcher, dist]))

    def test_monitor_receipts_and_trial_names(self):
        old = self.put('.artifacts/pairs-side-' + 'a'*32 + '/history.bmp')
        before = cleanup.runs(self.root)
        new = self.put('.artifacts/pairs-side-' + 'b'*32 + '/history.bmp')
        launcher = self.put('.artifacts/pairs-launcher-' + '1'*32 + '/capture.bmp')
        sample = self.put('.artifacts/monitor-' + 'c'*32 + '/synthetic.db')
        image = self.put('.artifacts/screens/panel-150.bmp')
        changed = self.put('.artifacts/screens/panel-items.bmp')
        cleanup.record_pass(self.root, before)
        changed.write_bytes(b'manual')
        cleanup.finish(self.root, True)
        self.assertTrue(old.exists() and changed.exists())
        self.assertFalse(launcher.exists())
        self.assertFalse(new.exists() or sample.exists() or image.exists())
        for name in ('SpaceTome-0.9.1-windows-x64.zip', 'SpaceTome-0.9.1-windows-x64-2.zip'):
            self.assertTrue(cleanup.PACKAGE.fullmatch(name))
        for name in ('SpaceTome-0.9.1-windows-x64-个人资料.zip', 'SpaceTome-Source-0.9.1-test.zip'):
            self.assertFalse(cleanup.PACKAGE.fullmatch(name))

    def test_caches_and_dependencies(self):
        keep = [self.put(p) for p in (
            '.tools/cargo/registry/dependency', 'vendor/sqlite/lib', 'Cargo.lock',
            'web/node_modules/tool', 'tests/SpaceData/fixtures/model.sql',
            '.artifacts/paper-parity/legacy/Modules/Reference/HtmlAgilityPack.dll',
            '.artifacts/manual/proof.png', 'private/local', 'src/main.rs')]
        self.put('target/CACHEDIR.TAG', 'Signature: 8a477f597d28d172789f06886806bc55')
        rust = self.put('target/debug/deps/output')
        web = self.put('web/dist/index.html')
        cleanup.finish(self.root, False)
        self.assertTrue(rust.exists() and web.exists())
        trial = self.put('target/release/Trial/notes.txt')
        cleanup.finish(self.root, True)
        self.assertTrue(trial.exists() and rust.exists())
        self.assertFalse(web.exists())
        trial.unlink()
        trial.parent.rmdir()
        cleanup.finish(self.root, True)
        cleanup.finish(self.root, True)
        self.assertFalse(rust.exists())
        self.assertTrue(all(p.exists() for p in keep))

    def test_separate_layout_target_requires_cargo_marker(self):
        marker = 'Signature: 8a477f597d28d172789f06886806bc55'
        self.put('target/Desktop/CACHEDIR.TAG', marker)
        dll = self.put('target/Desktop/layout/release/space_monitor_layout.dll')
        self.assertEqual(list(cleanup.plan(self.root)), [])
        self.put('target/Desktop/layout/CACHEDIR.TAG', marker)
        self.assertEqual(list(cleanup.plan(self.root)), [self.root / 'target/Desktop'])
        self.put('target/Desktop/glass/release/space_monitor_glass.dll')
        self.assertEqual(list(cleanup.plan(self.root)), [])
        self.put('target/Desktop/glass/CACHEDIR.TAG', marker)
        self.assertEqual(list(cleanup.plan(self.root)), [self.root / 'target/Desktop'])
        self.put('target/Desktop/layout/Trial/user.txt')
        self.assertEqual(list(cleanup.plan(self.root)), [])
        self.assertTrue(dll.exists())

    def test_protected_data_stops_build_cleanup(self):
        self.put('target/Desktop/CACHEDIR.TAG', 'Signature: 8a477f597d28d172789f06886806bc55')
        self.put('target/Desktop/release/SpaceNotes.exe')
        self.put('web/dist/Desktop/index.html')
        keep = self.put('target/Desktop/release/Trial/notes.txt')
        unknown = self.put('web/dist/Desktop/extra')
        cleanup.finish(self.root, True)
        self.assertTrue(keep.exists() and unknown.exists())
        self.assertTrue((self.root / 'target/Desktop').exists())
        self.assertTrue((self.root / 'web/dist/Desktop').exists())

    def test_symbols_survive_cleanup_and_dumps_protect_their_directory(self):
        archive = self.put('.artifacts/symbols/SpaceTome-Desktop-test.symbols.zip')
        dump = self.put('target/Desktop/stripped/probe.dmp')
        malformed = self.put('target/Desktop/diagnostic/interrupted.dbg')
        legacy = self.put('target/diagnostic/keep')
        for sub in ('', 'Desktop/'):
            self.put(f'target/{sub}CACHEDIR.TAG', 'Signature: 8a477f597d28d172789f06886806bc55')
            self.put(f'target/{sub}diagnostic/SpaceNotes.exe')
            self.put(f'target/{sub}stripped/SpaceNotes.exe')
        cleanup.finish(self.root, True)
        self.assertTrue((self.root/'target/Desktop').exists())
        self.assertTrue(all(p.is_file() for p in (archive, dump, legacy, malformed)))
        dump.unlink()
        cleanup.finish(self.root, True)
        self.assertTrue(malformed.is_file())
        self.assertTrue((self.root/'target/Desktop/diagnostic/SpaceNotes.exe').is_file())

    def mixed_caches(self):
        for edition in ('', 'Desktop/'):
            self.put(f'target/{edition}CACHEDIR.TAG', 'Signature: 8a477f597d28d172789f06886806bc55')
            self.put(f'target/{edition}debug/deps/output')
            self.put(f'web/dist/{edition}index.html')
            self.put(f'web/dist/{edition}assets/app.js')

    def test_mixed_caches_in_one_pass_keep_protected_siblings(self):
        self.mixed_caches()
        keep = [self.put('target/Desktop/release/Trial/notes.txt'),
                self.put('web/dist/Desktop/assets/TrialBrowser/Preferences')]
        before = set(self.root.rglob('*'))
        cleanup.finish(self.root, False)
        self.assertEqual(before, set(self.root.rglob('*')))
        cleanup.finish(self.root, True)
        for folder, remaining in [('target', 'Desktop'), ('web/dist', 'Desktop')]:
            self.assertEqual([p.name for p in (self.root / folder).iterdir()], [remaining])
        self.assertTrue(all(p.read_text() == 'synthetic' for p in keep))
        self.assertEqual(list(cleanup.plan(self.root)), [])

    def test_mixed_caches_remove_empty_parents(self):
        self.mixed_caches()
        cleanup.finish(self.root, True)
        self.assertFalse((self.root / 'target').exists())
        self.assertFalse((self.root / 'web/dist').exists())
        self.assertTrue((self.root / 'web').is_dir())

    def test_mixed_caches_keep_unexpected_legacy_and_unmarked_device(self):
        self.mixed_caches()
        keep = [self.put('target/manual'), self.put('web/dist/assets/Trial/notes.txt')]
        (self.root / 'target/Desktop/CACHEDIR.TAG').unlink()
        cleanup.finish(self.root, True)
        self.assertTrue(all(p.exists() for p in keep))
        self.assertTrue((self.root / 'target/debug/deps/output').exists())
        self.assertTrue((self.root / 'target/Desktop/debug/deps/output').exists())
        self.assertTrue((self.root / 'web/dist/index.html').exists())
        self.assertFalse((self.root / 'web/dist/Desktop').exists())

    def test_only_unchanged_passing_outputs(self):
        failed = self.put('.artifacts/pairs-appearance-' + 'a' * 32 + '/result.log')
        before = cleanup.runs(self.root)
        passed = self.put('.artifacts/run-' + 'b' * 32 + '/db')
        input_run = self.put('.artifacts/pairs-input-' + 'd' * 32 + '/result.log')
        input_report = self.put('.artifacts/input-comparison-' + 'd' * 32 + '.json')
        modified = self.put('.artifacts/pairs-daily-' + 'c' * 32 + '/log')
        screenshot = self.put('.artifacts/web-chrome/run-abc123/failed.png')
        other = self.put('.artifacts/manual/file')
        cleanup.record_pass(self.root, before)
        modified.write_text('keep', encoding='utf-8')
        records = cleanup.receipts(self.root)
        records['../src'] = 'broken'
        (self.work / cleanup.RECEIPT).write_text(json.dumps(records), encoding='utf-8')
        src = self.put('src/main.rs')
        cleanup.finish(self.root, True)
        self.assertFalse(passed.exists())
        self.assertFalse(input_run.exists())
        self.assertTrue(input_report.exists())
        self.assertTrue(all(p.exists() for p in (src, modified, failed, screenshot, other)))

    def test_desktop_guide_and_project_notices(self):
        out = self.work / 'Modules/Shared/licenses'
        pack.project_notices(out)
        guide = portable.guide().decode('utf-8-sig')
        self.assertIn('Modules/Shared/licenses/SpaceTome', guide)
        self.assertIn('第一次使用', guide)
        self.assertIn('完整 Profile', guide)
        self.assertIn('SOURCE.txt', guide)
        self.assertNotIn('源码包名称', guide)
        for name in pack.PROJECT_NOTICES:
            self.assertEqual((out / 'SpaceTome' / name).read_bytes(), (ROOT / name).read_bytes())

    def test_source_package_pins_inputs_and_omits_local_files(self):
        project = self.root / 'licenses/SpaceTome'
        project.mkdir(parents=True)
        for name in source_bundle.REQUIRED:
            self.put(name, '[workspace.package]\nversion="1.0.0"\n' if name == 'Cargo.toml' else 'demo')
        self.put('apps/demo.rs')
        self.put('Profile/private.txt', 'private')
        self.put('.tools/cache.txt')
        self.put('.artifacts/log.txt')
        self.put('.git/HEAD')
        sources = {'apps/demo.rs'}
        def inventory(args, cwd):
            self.assertEqual(cwd, self.root)
            return '\0'.join(sorted(sources)).encode() if '--cached' in args else b''
        with patch.object(source_bundle, 'ROOT', self.root), \
             patch.object(source_bundle, 'inputs', return_value=[]), \
             patch.object(subprocess, 'check_output', side_effect=inventory):
            before = source_bundle.fingerprint(source_bundle.snapshot(self.root))
            archive = source_bundle.deliver(self.work, project, before, [])
            pointer = (project / 'SOURCE.txt').read_text('utf8')
            self.assertNotIn(archive.name, pointer)
            self.assertIn('本地构建', pointer)
            self.assertIn(before, pointer)
            self.assertIn(portable.digest(archive)[:16], archive.name)
            with zipfile.ZipFile(archive) as z:
                self.assertIn('Development/apps/demo.rs', z.namelist())
                self.assertFalse(any(p.endswith(('private.txt', 'cache.txt', 'log.txt', 'HEAD'))
                                     for p in z.namelist()))
            self.put('apps/demo.rs', 'changed')
            with self.assertRaisesRegex(ValueError, 'changed during build'):
                source_bundle.deliver(self.work, project, before, [])
            for name in ('apps/Profile/private.txt', 'web/data.db', 'scripts/secret.env',
                         'web/Config/prefs.md', 'docs/keyboard.json', 'web/word-filters.json',
                         'scripts/unused.dict.yaml', 'docs/.env.js', 'web/dist/render.js',
                         'apps/module.exe', 'vendor/private.dll', 'tests/stack.dmp'):
                sources.add(name)
                with self.assertRaisesRegex(ValueError, 'unexpected source path'):
                    source_bundle.snapshot(self.root)
                sources.remove(name)

    def test_only_matching_tag_can_supply_public_source_links(self):
        commit = 'a' * 40
        tag = subprocess.CompletedProcess([], 0, stdout=(commit + '\n').encode('ascii'))
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, 'w') as z:
            z.writestr('repo/', b'')
            z.writestr('repo/demo.rs', b'synthetic')
        files = {'repo/demo.rs': portable.digest(self.put('repo/demo.rs'))}
        with patch.object(subprocess, 'run', return_value=tag) as resolve, \
             patch.object(subprocess, 'check_output', return_value=archive.getvalue()):
            self.assertEqual(source_bundle.release_commit('1.2.3', files), commit)
            self.assertEqual(resolve.call_args.args[0][-1], 'refs/tags/v1.2.3^{commit}')
            self.assertIsNone(source_bundle.release_commit('1.2.3', {}))
            self.assertIsNone(source_bundle.release_commit('1.2.3', {'repo/demo.rs': 'b' * 64}))
        text = source_bundle.source_notice('1.2.3', commit, 'c' * 64)
        self.assertIn(f'/archive/{commit}.zip', text)
        self.assertIn(f'/blob/{commit}/docs/development.md', text)
        self.assertIn(f'/blob/{commit}/scripts/source-inputs.json', text)
        self.assertIn('RUST-DEPENDENCIES.tsv', text)
        self.assertNotIn('SpaceTome-Source-', text)
        entry = dict(name='sample', version='2.0.0', checksum='d' * 64)
        table = source_bundle.inventory([(entry, Path('sample-2.0.0'), None, 'MIT')])
        self.assertIn(b'https://static.crates.io/crates/sample/sample-2.0.0.crate', table)

    def test_standalone_renderer_restore_does_not_require_native_files(self):
        payload = b'synthetic renderer'
        cache = self.put('.tools/runtime-downloads/renderer.exe', 'synthetic renderer')
        target = self.put('web/Render/qjs.exe', 'stale')
        digest = source_bundle.sha(cache)
        entry = ('web/Render/qjs.exe', 'https://example.invalid/renderer.exe', digest, None, digest)
        with patch.object(runtime_inputs, 'FILES', (runtime_inputs.FILES[0], entry)), \
             patch.object(subprocess, 'run', side_effect=AssertionError('unexpected download')):
            with self.assertRaisesRegex(ValueError, 'qjs.exe'):
                runtime_inputs.prepare(root=self.root, web_only=True)
            runtime_inputs.prepare(True, self.root, web_only=True)
            self.assertEqual(target.read_bytes(), payload)
            runtime_inputs.prepare(root=self.root, web_only=True)
            self.assertFalse((self.root / runtime_inputs.FILES[0][0]).exists())

    def test_runtime_restore_pins_both_archive_and_member(self):
        import hashlib
        cache = self.root / '.tools/runtime-downloads'
        cache.mkdir(parents=True)
        target = self.put('vendor/demo/runtime.dll', 'old bytes')
        archive = cache / 'demo.nupkg'
        payload = b'known runtime'
        with zipfile.ZipFile(archive, 'x') as z:
            z.writestr('expected/runtime.dll', payload)
            z.writestr('unrelated.dll', b'ignore')
        expected = hashlib.sha256(payload).hexdigest()
        entry = ('vendor/demo/runtime.dll', 'https://example.invalid/demo.nupkg',
                 source_bundle.sha(archive), 'expected/runtime.dll', expected)
        with patch.object(subprocess, 'run', side_effect=AssertionError('unexpected download')), \
             patch.object(runtime_inputs, 'FILES', (entry,)):
            with self.assertRaisesRegex(ValueError, 'Setup'):
                runtime_inputs.prepare(root=self.root)
            with patch.object(runtime_inputs, 'FILES', (entry[:-1]+('0'*64,),)):
                with self.assertRaisesRegex(ValueError, 'Runtime digest mismatch'):
                    runtime_inputs.prepare(True,self.root)
            self.assertEqual(target.read_bytes(), b'old bytes')
            runtime_inputs.prepare(True,self.root)
            self.assertEqual(target.read_bytes(),payload)
            self.assertFalse((target.parent / 'unrelated.dll').exists())
            runtime_inputs.prepare(root=self.root)
            target.write_bytes(b'changed')
            archive.write_bytes(b'changed archive')
            def bad_download(args,check):
                self.assertEqual(args[:2],['curl.exe','-q'])
                for flag in ('--proto','--proto-redir'):
                    self.assertEqual(args[args.index(flag)+1], '=https')
                Path(args[args.index('-o')+1]).write_bytes(b'untrusted archive')
            with patch.object(subprocess,'run',side_effect=bad_download):
                with self.assertRaisesRegex(ValueError,'Upstream digest mismatch'):
                    runtime_inputs.prepare(True,self.root)
            self.assertEqual(target.read_bytes(),b'changed')
            self.assertEqual(archive.read_bytes(),b'changed archive')

    def test_altered_dependency_cannot_be_published(self):
        bad = self.put('bad.crate')
        with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
            source_bundle.write_archive(self.work / 'test.zip', [('crates/bad.crate', bad, '0'*64)], {})

    def test_program_packages_never_take_device_data(self):
        release = self.work / 'packages' / (portable.STAGE_PREFIX + 'test')
        out = self.work / 'ordinary.zip'
        seed = self.put(self.work / 'fixture' / 'SpaceData.db')
        with patch.object(portable, 'ROOT', self.root), patch('editions.components', return_value=[]):
            with self.assertRaises(TypeError):
                portable.package(release, "Desktop", out, seed)
            with self.assertRaises(ValueError):
                portable.package(release, "Unknown", out)
            for member in ("web/Profile/Data/notes.md", "web/data.db", "licenses/saved.initial",
                           "web/assets/keyboard.json", "web/assets/.env.js", "licenses/test.pem",
                           "web/Settings/export.md", "web/app.db-wal", "web/logs/readme.md",
                           "web/Test.PDB", "web/x.jilu", "licenses/key.key"):
                file = self.put(release / member)
                self.put(release / "SHA256SUMS.txt", f"{portable.digest(file)}  {member}\n")
                with self.assertRaisesRegex(ValueError, "个人资料"):
                    portable.package(release, "Desktop", out)
            self.assertFalse(out.exists() or out.with_suffix(".zip.partial").exists())

    def test_staged_packages_need_an_identical_archive_and_tree(self):
        name = 'SpaceTome-1.2.3-windows-x64'
        folder = self.work / 'packages' / name
        exe = self.put(folder / 'SpaceNotes.exe')
        package = folder.parent / (name + '.zip')
        with zipfile.ZipFile(package, 'w') as z:
            z.write(exe, name + '/SpaceNotes.exe')
        archive = self.root.parent / 'Verified Packages' / package.name
        self.put(archive, 'x' * package.stat().st_size)
        cleanup.finish(self.root, True, archive.parent)
        self.assertTrue(exe.exists() and package.exists())
        shutil.copyfile(package, archive)
        manifest = self.put(archive.parent / 'SHA256SUMS.txt', 'unverified')
        cleanup.finish(self.root, True, archive.parent)
        self.assertTrue(exe.exists() and package.exists())
        self.put(manifest, f'{cleanup.digest(archive)}  {archive.name}\n')
        # Neither a valid copy nor a nearby directory authorizes staging cleanup.
        cleanup.finish(self.root, True)
        self.assertTrue(exe.exists() and package.exists())
        for invalid in (self.root, self.root.parent, folder.parent, archive.parent / 'missing'):
            with self.assertRaises(ValueError):
                cleanup.finish(self.root, True, invalid)
            self.assertTrue(exe.exists() and package.exists())
        extra = self.put(folder / 'Trial/local.db')
        cleanup.finish(self.root, True, archive.parent)
        self.assertTrue(extra.exists() and package.exists())
        extra.unlink()
        extra.parent.rmdir()
        cleanup.finish(self.root, True, archive.parent)
        self.assertFalse(folder.exists() or package.exists())
        self.assertTrue(archive.exists())

    def test_daily_success_failure_and_retry(self):
        # The browser test builds the authenticated simulation fixture.
        # A throwaway tree only exercises cleanup and has no Rust workspace.
        self.put('env.ps1', '$env:PATH="$PSScriptRoot;$env:PATH"')
        self.put('cargo.cmd', '@echo off\nif not "%1"=="build" exit /b 2\nexit /b 0\n')
        self.put('scripts/editions.py', 'import sys\nassert sys.argv[1:] == ["SpaceData.exe"]')
        for script in ('build.ps1', 'scripts/finish_release.py', 'scripts/test_runs.py', 'scripts/build_cache.py'):
            self.put(script, (ROOT / script).read_text('utf-8'))
        command = [os.getenv('SPACE_TEST_PWSH', 'pwsh'), '-NoProfile', '-File', 'build.ps1']
        existing = self.put('.artifacts/run-' + 'a'*32 + '/personal.txt')
        for code in (1, 0, 0):
            self.put('tests/SpaceData/chrome.py',
                     'from pathlib import Path\nimport os,sys\n'
                     'sys.path.insert(0, "scripts")\nfrom test_runs import output\n'
                     'work=output(); assert work.parent.name==os.environ["SPACE_TEST_RUN"]\n'
                     'p=work/("pairs-launcher-"+"b"*32);p.mkdir()\n'
                     '(p/"result.log").write_text("fixture log")\n'
                     'comparison=work/("pairs-appearance-"+"c"*32);comparison.mkdir()\n'
                     '(comparison/"comparison.csv").write_text("fixture,1")\n'
                     '(p/"SpaceTome.exe").write_bytes(bytes(120000))\n'
                     '(p/"Profile").mkdir(); (p/"Profile"/"secret").write_bytes(b"private")\n'
                     f'raise SystemExit({code})')
            check = subprocess.run(command + ['-TestBrowser'], cwd=self.root, capture_output=True)
            self.assertEqual(check.returncode, code, check.stderr)
            self.assertFalse(list((self.work/'runs').iterdir()))
            with zipfile.ZipFile(max((self.work/'checks').glob('*.zip'))) as z:
                data = json.loads(z.read('result.json'))
                self.assertEqual(data['status'], 'failed' if code else 'passed')
                self.assertEqual(json.loads(z.read('steps.jsonl').splitlines()[-1])['exit'], code)
                self.assertEqual(len(data['programs']), 1)
                self.assertEqual(z.read('pairs-appearance-' + 'c'*32 + '/comparison.csv'), b'fixture,1')
                self.assertFalse(any(n.endswith(('exe', 'secret')) for n in z.namelist()))
                self.assertEqual(z.read('pairs-launcher-' + 'b'*32 + '/result.log'), b'fixture log')
            self.assertEqual(existing.read_text(), 'synthetic')
        self.assertEqual(len(list((self.work/'checks').glob('*.zip'))), 3)
        blocked = subprocess.run(command + ['-Finalize', '-Test'], cwd=self.root, capture_output=True)
        self.assertNotEqual(blocked.returncode, 0)

    def test_owned_retry_does_not_touch_live_or_unowned_outputs(self):
        key = runs.begin(self.root, os.getpid(), 'live')
        old = runs.begin(self.root, 0x7ffffffe, 'interrupted')
        self.put('.artifacts/runs/' + old + '/.artifacts/sample.bin')
        manual = self.put('.artifacts/runs/' + 'a'*12 + '/unknown')
        foreign = self.put('.artifacts/checks/19990101T010203123456-000000000000.zip')
        for _ in range(runs.COUNT + 2):
            item = runs.begin(self.root, os.getpid(), 'fixture')
            runs.finish(self.root, item, 'passed')
        self.assertEqual(len(list((self.work/'checks').glob('*.zip'))), runs.COUNT + 1)
        self.assertTrue((self.work/'runs'/key).is_dir())
        self.assertFalse((self.work/'runs'/old).exists())
        self.assertTrue(manual.exists() and foreign.exists())
        with self.assertRaises(ValueError):
            runs.finish(self.root, '../private', 'failed')
        with self.assertRaises((OSError, ValueError)):
            runs.finish(self.root, 'a'*12, 'failed')

    def test_budget_limits_only_cargo_units(self):
        build = 'target/Desktop/debug/'
        self.put(build + '.cargo-build-lock')
        def unit(i):
            where = f'{build}build/crate/{i:016x}/'
            self.put(where + 'fingerprint/invoked.timestamp')
            return self.put(where + 'out/test.exe', 'x'*50)
        one, two, valid = (unit(i) for i in range(3))
        keep = self.put(build+'build/crate/not-a-unit/source.rs')
        final = self.put('target/Desktop/release/SpaceTome.exe')
        self.put(valid.parent/'Trial'/'important.txt')
        build_cache.trim(self.root, 59)
        self.assertEqual(sum(p.exists() for p in [one,two]), 1)
        self.assertTrue(keep.exists() and final.exists() and valid.exists())

    def test_daily_link_refused(self):
        key = runs.begin(self.root, os.getpid(), 'guard')
        other = self.put('private/data')
        link = self.work / 'runs' / key / '.artifacts' / 'foreign'
        if os.name == 'nt':
            subprocess.run([os.getenv('SPACE_TEST_PWSH', 'pwsh'), '-NoProfile', '-Command',
                            f"New-Item -ItemType Junction -Path '{link}' -Target '{other.parent}' | Out-Null"],
                           cwd=self.root, check=True)
        else:
            link.symlink_to(other.parent, target_is_directory=True)
        with self.assertRaises(ValueError):
            runs.finish(self.root, key, 'passed')
        self.assertEqual(other.read_text(), 'synthetic')

    def test_link_refused_before_deletion(self):
        web = self.put('web/dist/index.html')
        data = self.put('private/document')
        link = web.parent / 'assets'
        if os.name == 'nt':
            subprocess.run([os.getenv('SPACE_TEST_PWSH', 'pwsh'), '-NoProfile', '-Command',
                            'New-Item -ItemType Junction -Path web/dist/assets -Target (Resolve-Path private) | Out-Null'],
                           cwd=self.root, check=True)
        else:
            link.symlink_to(data.parent, target_is_directory=True)
        with self.assertRaises(ValueError):
            cleanup.finish(self.root, True)
        self.assertTrue(web.exists() and data.exists())


if __name__ == '__main__':
    unittest.main()
