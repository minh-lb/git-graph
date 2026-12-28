#!/usr/bin/env python3
"""Version gate must reject malformed tags and mismatched native manifests."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().with_name('release-version.py')

class ReleaseVersionTests(unittest.TestCase):
    def test_exact_matching_versions(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / 'desktop-gpui').mkdir()
            for path in (root / 'Cargo.toml', root / 'desktop-gpui/Cargo.toml'):
                path.write_text('[package]\nversion = "0.5.0"\n')
            def check(tag):
                return subprocess.run([sys.executable, str(SCRIPT), tag, str(root)], capture_output=True, text=True)
            self.assertEqual(check('v0.5.0').returncode, 0)
            for tag in ('v0.4.0', '0.5.0', 'v00.5.0', 'v0.5.0-preview', 'v0.5.0\n'):
                self.assertNotEqual(check(tag).returncode, 0, tag)
            (root / 'desktop-gpui/Cargo.toml').write_text('[package]\nversion = "0.5.1"\n')
            self.assertNotEqual(check('v0.5.0').returncode, 0)

if __name__ == '__main__':
    unittest.main()
