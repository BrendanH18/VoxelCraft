"""Command help should work outside a checkout, before any build or setup."""

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1] / "scripts"


@unittest.skipUnless(shutil.which("bash"), "requires bash")
class ScriptHelp(unittest.TestCase):
    def test_help_contains_the_complete_header_without_shell_code(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("boat-capture.sh", "compare-render-distance.sh"):
                script = SCRIPTS / name
                header = []
                for line in script.read_text().splitlines()[1:]:
                    if not line.startswith("#"):
                        break
                    header.append(line[1:].removeprefix(" "))
                self.assertTrue(header)
                for option in ("--help", "-h"):
                    with self.subTest(name=name, option=option):
                        result = subprocess.run(
                            ["bash", str(script), option],
                            cwd=folder,
                            capture_output=True,
                            text=True,
                            check=True,
                            timeout=10,
                        )
                        self.assertEqual(result.stdout.splitlines(), header)
                        self.assertEqual(result.stderr, "")


if __name__ == "__main__":
    unittest.main()
