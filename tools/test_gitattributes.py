#!/usr/bin/env python3
"""Line endings of the files that the build embeds and the tests read: python3 -m unittest tools/test_gitattributes.py

A Windows checkout turns the line endings of any text file without a rule in
.gitattributes into CR LF. A test that compares such a file with what the
code writes then fails there and nowhere else.
"""

import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*,?\s*\)')


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True, text=True).stdout


def embedded():
    """The tracked files that Rust code embeds by a path relative to its own."""
    found = set()
    for source in git("ls-files", "-z", "*.rs").split("\0")[:-1]:
        for path in INCLUDE.findall((ROOT / source).read_text(encoding="utf-8")):
            target = (ROOT / source).parent / path
            if target.is_file():
                found.add(target.resolve().relative_to(ROOT).as_posix())
    return found


# Boat gets the files without the repository.
@unittest.skipUnless((ROOT / ".git").exists(), "not a Git checkout")
class LineEndings(unittest.TestCase):
    def test_files_that_tests_compare_are_the_same_on_windows(self):
        paths = embedded() | set(git("ls-files", "-z", "tests/fixtures", "assets").split("\0")[:-1])
        self.assertIn("docs/mods.md", paths)
        self.assertIn("tests/fixtures/mods/witness.wat", paths)
        # "i/lf w/lf attr/text eol=lf \tpath": the line endings in the index
        # and the checkout, and the file's rule.
        wrong = []
        for line in git("ls-files", "--eol", "-z", "--", *sorted(paths)).split("\0")[:-1]:
            about, path = line.split("\t", 1)
            index, _, rule = about.split(None, 2)
            binary = index in ("i/-text", "i/none")
            if not binary and rule.strip() not in ("attr/-text", "attr/text eol=lf"):
                wrong.append(path)
        self.assertEqual(wrong, [], "these need a rule in .gitattributes")


if __name__ == "__main__":
    unittest.main()
