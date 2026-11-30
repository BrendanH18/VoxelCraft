#!/usr/bin/env python3
"""Generate VoxelCraft's app icon using only the standard library.

The mark (owner, 2026-11-30) is the project's own: an isometric cube with an
amber top and slate sides, and a V notch cut into the top face. It replaced a
grass block, whose motif belongs to Minecraft's own launcher.
"""

import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent / "icons"


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def render(size):
    pixels = bytearray(size * size * 4)

    def polygon(vertices, colour):
        points = [(x * size / 256, y * size / 256) for x, y in vertices]
        for y in range(max(0, int(min(p[1] for p in points))), min(size, int(max(p[1] for p in points)) + 1)):
            scan = y + 0.5
            hits = []
            for a, b in zip(points, points[1:] + points[:1]):
                if min(a[1], b[1]) <= scan < max(a[1], b[1]):
                    hits.append(a[0] + (scan - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
            hits.sort()
            for left, right in zip(hits[::2], hits[1::2]):
                start = max(0, int(left + 0.5))
                end = min(size, int(right + 0.5))
                offset = (y * size + start) * 4
                pixels[offset : offset + (end - start) * 4] = bytes(colour) * (end - start)

    amber, amber_deep, amber_wall = (232, 163, 61, 255), (140, 86, 24, 255), (186, 118, 34, 255)
    slate_light, slate_dark = (59, 71, 84, 255), (37, 46, 56, 255)
    polygon([(128, 134), (246, 188), (128, 252), (10, 188)], (12, 18, 24, 40))
    polygon([(128, 20), (238, 82), (128, 144), (18, 82)], amber)
    polygon([(18, 82), (128, 144), (128, 242), (18, 180)], slate_light)
    polygon([(128, 144), (238, 82), (238, 180), (128, 242)], slate_dark)
    # The V notch, cut into the top face with its point toward the viewer:
    # its left arm in a deeper amber, its right arm a lighter wall.
    polygon([(80, 60), (102, 60), (128, 99), (128, 126)], amber_deep)
    polygon([(128, 99), (154, 60), (176, 60), (128, 126)], amber_wall)
    # A light rim on the cube's front edges.
    polygon([(18, 82), (128, 144), (128, 148), (18, 86)], (255, 214, 150, 255))
    polygon([(128, 144), (238, 82), (238, 86), (128, 148)], (255, 214, 150, 255))
    rows = b"".join(b"\0" + pixels[y * size * 4 : (y + 1) * size * 4] for y in range(size))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )


def main():
    ROOT.mkdir(parents=True, exist_ok=True)
    images = {size: render(size) for size in (16, 32, 48, 64, 128, 256, 512, 1024)}
    (ROOT / "VoxelCraft.png").write_bytes(images[256])
    sizes = (16, 32, 48, 64, 128, 256)
    offset = 6 + 16 * len(sizes)
    entries = bytearray()
    payload = bytearray()
    for size in sizes:
        png = images[size]
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), offset)
        payload += png
        offset += len(png)
    (ROOT / "VoxelCraft.ico").write_bytes(struct.pack("<HHH", 0, 1, len(sizes)) + entries + payload)
    payload = bytearray()
    for size, kind in (
        (16, b"icp4"),
        (32, b"icp5"),
        (64, b"icp6"),
        (128, b"ic07"),
        (256, b"ic08"),
        (512, b"ic09"),
        (1024, b"ic10"),
    ):
        png = images[size]
        payload += kind + struct.pack(">I", 8 + len(png)) + png
    (ROOT / "VoxelCraft.icns").write_bytes(b"icns" + struct.pack(">I", 8 + len(payload)) + payload)


if __name__ == "__main__":
    main()
