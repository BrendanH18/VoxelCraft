#!/usr/bin/env python3
"""Unit tests for the shared javap helpers."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import javap_util


class Constants(unittest.TestCase):
    def test_primitive_constants_are_converted_by_type(self):
        code = """
public static final int A = 3;
private static final int NEG = -1;
static final float F = 0.1f;
protected static final double D = 1.0E-4d;
public static final float WHOLE = 2.0f;
static final long L = 100l;
static final byte B = 4;
static final short S = 5;
public static final java.lang.String TEXT = "hello";
final int INSTANCE = 6;
"""
        values = javap_util.constants(code)
        self.assertEqual(values["A"], 3)
        self.assertEqual(values["NEG"], -1)
        self.assertEqual(values["F"], 0.1)
        self.assertIsInstance(values["F"], float)
        self.assertEqual(values["D"], 1.0e-4)
        self.assertEqual(values["WHOLE"], 2.0)
        self.assertIsInstance(values["WHOLE"], float)
        self.assertEqual(values["L"], 100)
        self.assertEqual(values["B"], 4)
        self.assertEqual(values["S"], 5)
        self.assertNotIn("TEXT", values)
        self.assertNotIn("INSTANCE", values)

    def test_constant_requires_a_matching_name(self):
        with self.assertRaisesRegex(ValueError, "missing constant MISSING"):
            javap_util.constant("public static final int A = 3;", "MISSING")


class Methods(unittest.TestCase):
    def test_method_returns_text_until_the_blank_line(self):
        code = "public int first() {\n  return 1;\n}\n\npublic int second() {\n  return 2;\n}"
        self.assertEqual(javap_util.method(code, "first()"), "first() {\n  return 1;\n}")

    def test_method_requires_a_matching_signature(self):
        with self.assertRaisesRegex(ValueError, "missing method absent\\(\\)"):
            javap_util.method("public int first() {}", "absent()")


if __name__ == "__main__":
    unittest.main()
