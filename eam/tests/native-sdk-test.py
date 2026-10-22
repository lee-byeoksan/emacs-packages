"""Exercise the packaged macOS launcher without depending on host SDKs."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

LAUNCHER = Path(__file__).resolve().parents[1] / 'native/build-runtime.sh'

class SDKSelection(unittest.TestCase):
    def run_launcher(self, mode):
        with tempfile.TemporaryDirectory(prefix='eam sdk ') as root:
            root = Path(root)
            for name in ('MacOSX27.0.sdk', 'MacOSX26.5.sdk'):
                (root / name).mkdir()
            (root / 'MacOSX.sdk').symlink_to(root / 'MacOSX27.0.sdk')
            scripts = {
                'xcrun': '#!/bin/bash\nif [ "$1" = --find ]; then echo /usr/bin/clang; else echo "$TEST_ROOT/MacOSX27.0.sdk"; fi\n',
                'rustc': '''#!/bin/bash
printf '%s\\n' "$SDKROOT" >> "$TEST_ROOT/probes"
if [ "$TEST_MODE" = unrelated ]; then echo 'error: broken compiler'; exit 1; fi
if [ "$TEST_MODE" = success ] || { [ "$TEST_MODE" = fallback ] && [[ "$SDKROOT" = *26.5.sdk ]]; }; then exit 0; fi
echo 'tapi error: unknown architecture arm64e.x1'
exit 1
''',
                'cargo': '''#!/bin/bash
printf '%s\\n' "$SDKROOT" > "$TEST_ROOT/selected"
printf '%s' "$CARGO_ENCODED_RUSTFLAGS" > "$TEST_ROOT/flags"
printf '%s\\n' "$@" > "$TEST_ROOT/args"
''',
            }
            for name, contents in scripts.items():
                path = root / name
                path.write_text(contents)
                path.chmod(0o700)
            env = dict(os.environ, TEST_ROOT=str(root), TEST_MODE=mode,
                       PATH=str(root) + ':' + os.environ['PATH'])
            env.pop('SDKROOT', None)
            result = subprocess.run(['/bin/bash', str(LAUNCHER), str(root / 'cargo'),
                                     'build', '--locked'], env=env, capture_output=True, text=True)
            read = lambda name: (root / name).read_text() if (root / name).exists() else ''
            return result, read('probes').splitlines(), read('selected'), read('flags'), read('args')

    def test_fallback_passes_sdk_to_cargo_and_linker(self):
        result, probes, selected, flags, args = self.run_launcher('fallback')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(probes), 2)
        self.assertTrue(selected.strip().endswith('MacOSX26.5.sdk'))
        self.assertIn('link-arg=-Wl,-syslibroot,' + selected.strip(), flags.split('\x1f'))
        self.assertEqual(args, 'build\n--locked\n')

    def test_default_success_does_not_probe_others(self):
        result, probes, selected, _, _ = self.run_launcher('success')
        self.assertEqual(result.returncode, 0)
        self.assertEqual(len(probes), 1)
        self.assertTrue(selected.strip().endswith('MacOSX27.0.sdk'))

    def test_all_fail_does_not_start_cargo(self):
        result, probes, selected, _, _ = self.run_launcher('fail')
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(probes), 2)  # Alias must be deduplicated.
        self.assertFalse(selected)
        self.assertIn('no compatible', result.stderr)

    def test_unrelated_error_does_not_try_other_sdks(self):
        result, probes, selected, _, _ = self.run_launcher('unrelated')
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(probes), 1)
        self.assertFalse(selected)

if __name__ == '__main__':
    unittest.main()
