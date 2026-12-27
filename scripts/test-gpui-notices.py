#!/usr/bin/env python3
"""Verify strict failure, valid fallback, and MPL source inclusion."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

COLLECTOR = Path(__file__).resolve().with_name("gpui-notices.py")

class NoticeTests(unittest.TestCase):
    def test_package_fallback_and_strict_failure(self):
        with tempfile.TemporaryDirectory() as root:
            work = Path(root)
            tools = work / "bin"
            tools.mkdir()
            manifest = work / "Cargo.toml"
            (tools / "rustc").write_text("#!/bin/sh\nprintf 'host: test-target\\n'\n")
            (tools / "cargo").write_text("#!/bin/sh\ncat \"$FIXTURE\"\n")
            for path in tools.iterdir():
                path.chmod(0o755)
            def package(name, version, license_name, has_notice):
                folder = work / (name + "-" + version)
                folder.mkdir()
                if has_notice:
                    (folder / "LICENSE").write_text("Fixture notice")
                return dict(id=name, name=name, version=version, license=license_name,
                            manifest_path=str(folder / "Cargo.toml"), source="registry+fixture")
            packages = [package("git-graph-gpui", "0.4.0", None, False),
                        package("accesskit", "0.24.1", "MIT OR Apache-2.0", False),
                        package("option-ext", "0.2.0", "MPL-2.0", True),
                        package("gpui-kit-assets", "1.0.0", "Apache-2.0", True)]
            packages[0]["source"] = None
            asset_notice = work / "gpui-kit-assets-1.0.0" / "LICENSE"
            asset_notice.rename(asset_notice.with_name("LICENSE-LUCIDE"))
            def publish(packages):
                deps = [dict(pkg=p["id"], dep_kinds=[dict(kind=None)]) for p in packages[1:]]
                nodes = [dict(id=packages[0]["id"], deps=deps)]
                nodes.extend(dict(id=p["id"], deps=[]) for p in packages[1:])
                fixture.write_text(json.dumps(dict(packages=packages,
                    resolve=dict(root=packages[0]["id"], nodes=nodes))))
            fixture = work / "metadata.json"
            env = dict(os.environ, FIXTURE=str(fixture), PATH=f'{tools}:{os.environ["PATH"]}')
            def collect(destination):
                return subprocess.run(["python3", COLLECTOR, manifest, destination, "--strict"],
                                      env=env, capture_output=True, text=True)
            publish(packages)
            destination = work / "ok"
            result = collect(destination)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue((destination / "accesskit-0.24.1" / "PROVENANCE.json").is_file())
            self.assertTrue((destination / "option-ext-0.2.0" / "option-ext-0.2.0.crate").is_file())
            self.assertTrue((destination / "gpui-kit-assets-1.0.0" / "LICENSE-LUCIDE").is_file())
            self.assertTrue((destination / "gpui-kit-assets-1.0.0" / "1-LICENSE-APACHE").is_file())
            packages.append(package("unknown", "0.1.0", "MIT", False))
            publish(packages)
            result = collect(work / "missing")
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("unknown", result.stderr)

if __name__ == "__main__":
    unittest.main()
