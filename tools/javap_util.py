"""Shared readers for `javap` output in the Java fixture extractors."""

import re
import subprocess

# `static final` primitive fields as `javap -constants` prints them: `  private static final double X = 1.0E-4d;`
CONSTANT = re.compile(
    r"^\s*(?:(?:public|protected|private) )?static final (int|float|double|byte|short|long) (\w+) = (-?[\d.]+(?:E-?\d+)?)[fdlL]?;",
    re.M,
)
INTEGRAL = ("int", "long", "byte", "short")


def javap(jar, name, *flags):
    """`javap -p` of class `name` in `jar`, with extra flags such as `-c` and `-constants`."""
    return subprocess.check_output(["javap", "-p", *flags, "-classpath", str(jar), name], text=True)


def method(code, signature):
    """The bytecode of the method whose declaration contains `signature`."""
    start = code.find(signature)
    if start < 0:
        raise ValueError(f"missing method {signature}")
    end = code.find("\n\n", start)
    return code[start : end if end >= 0 else len(code)]


def constants(code):
    """Every `static final` primitive constant, converted by its declared type."""
    out = {}
    for kind, name, value in CONSTANT.findall(code):
        out[name] = int(value) if kind in INTEGRAL else float(value)
    return out


def constant(code, name):
    found = constants(code)
    if name not in found:
        raise ValueError(f"missing constant {name}")
    return found[name]
