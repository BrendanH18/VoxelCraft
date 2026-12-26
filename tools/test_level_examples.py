"""Check that both installable examples can be exported from a fresh checkout."""

import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class LevelExamplesTest(unittest.TestCase):
    def test_archives_include_manifests_data_and_licenses_without_an_enclosing_folder(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp) / "example archives"
            cmd = [sys.executable, ROOT / "tools/save_fixtures/cycle_levels.py", "--archives-only", "--out", out]
            subprocess.run(cmd, cwd=temp, check=True)
            expected = {
                "workshop.zip": ("datapacks/workshop", "pack.mcmeta"),
                "high_meadow.zip": ("mods/high_meadow", "mod.json"),
            }
            first = {file.name: file.read_bytes() for file in out.iterdir()}
            self.assertEqual(first.keys(), expected.keys())
            for name, (folder, manifest) in expected.items():
                source = ROOT / "examples" / folder
                entries = {
                    manifest: source / manifest,
                    "LICENSE-MIT": ROOT / "LICENSE-MIT",
                    "LICENSE-APACHE": ROOT / "LICENSE-APACHE",
                }
                for path in (source / "data").rglob("*"):
                    if path.is_file() and not path.name.startswith("."):
                        entries[path.relative_to(source).as_posix()] = path
                with zipfile.ZipFile(out / name) as archive:
                    self.assertCountEqual(archive.namelist(), entries)
                    for entry, path in entries.items():
                        self.assertEqual(archive.read(entry), path.read_bytes(), entry)
            subprocess.run(cmd, cwd=temp, check=True)
            self.assertEqual(first, {file.name: file.read_bytes() for file in out.iterdir()})
