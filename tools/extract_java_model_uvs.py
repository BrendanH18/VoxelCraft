#!/usr/bin/env python3
"""Extract the explicit face UVs of Java's door, trapdoor, glass pane and
glazed terracotta models (v1.0 gap track 6e), and the whole element layout
of the bars, hopper, end rod and lantern models (track 6f) and the
repeater, comparator, cocoa and cauldron models (v1.0 final F10).

Reads an unpacked Java client jar (its `assets/minecraft/models/block` and
`blockstates`), emulates `FaceBakery`'s vertex order and UV assignment for
each blockstate variant (the model turned by its `x` and `y` without
`uvlock`), and writes:

- `src/mesh/java_uv_tables.rs`: per state and world-space face rectangle,
  the face's UV *op*: which of the square's eight symmetries and which texel
  offset turn the game's planar default UVs into Java's (`src/mesh/java_uv.rs`);
- in the same file, `BARS`, `HOPPERS`, `END_RODS` and `LANTERNS`: every
  face of the bars' multipart model for each set of connections and of the
  hopper's, end rod's and lantern's models for each state (a lantern's
  turned handle left out), with its UV symmetry and texel
  offset, texture, cullface and whether it is inset
  (Java's planes at 0.001 and 15.999 facing into the cell);
- `tests/fixtures/java/26.3/block_model_uvs.json`: every face's world
  rectangle and each vertex's position and Java UV, for the mesh test.

- v1.0 second gap round R6 (and R6b, appended): in the same file, `JAVA_FACES`, every face of
  the models the detail quad can't hold baked as `FaceBakery` bakes them
  (element rotations, rescale, uvlock, Java's facing and winding), and
  the families' rows of face indices (`J_*`); and
  `tests/fixtures/java/26.3/block_model_faces.json`, each row's baked faces
  (direction, texture, turned, vertices and UVs) unrounded. v1.2 Track 6
  appended the wall torches' rows.

Usage: extract_java_model_uvs.py JAR_DIR TABLES_RS FIXTURE_JSON BAKED_FIXTURE_JSON
Numbers only are read from the jar; no texture is opened.
"""

import json
import os
import sys

# FaceInfo's vertex extents per face (x, y, z): 0 the element's min, 1 its max.
FACE = {
    "down": [(0, 0, 1), (0, 0, 0), (1, 0, 0), (1, 0, 1)],
    "up": [(0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 1, 0)],
    "north": [(1, 1, 0), (1, 0, 0), (0, 0, 0), (0, 1, 0)],
    "south": [(0, 1, 1), (0, 0, 1), (1, 0, 1), (1, 1, 1)],
    "west": [(0, 1, 0), (0, 0, 0), (0, 0, 1), (0, 1, 1)],
    "east": [(1, 1, 1), (1, 0, 1), (1, 0, 0), (1, 1, 0)],
}
NORMAL = {
    "down": (0, -1, 0),
    "up": (0, 1, 0),
    "north": (0, 0, -1),
    "south": (0, 0, 1),
    "west": (-1, 0, 0),
    "east": (1, 0, 0),
}
# The game's face order: +X, -X, +Y, -Y, +Z, -Z.
GAME_FACE = {(1, 0, 0): 0, (-1, 0, 0): 1, (0, 1, 0): 2, (0, -1, 0): 3, (0, 0, 1): 4, (0, 0, -1): 5}
# The shader's JAVA_UV_M rows and JAVA_UV_OFFSET texels.
SYMMETRIES = [
    (1, 0, 0, 1),
    (-1, 0, 0, 1),
    (1, 0, 0, -1),
    (-1, 0, 0, -1),
    (0, 1, 1, 0),
    (0, -1, 1, 0),
    (0, 1, -1, 0),
    (0, -1, -1, 0),
]
OFFSETS = [(0, 0), (3, 0), (13, 0), (0, 3), (0, 13), (0, 7), (0, 9), (1, 0)]


class Jar:
    def __init__(self, root):
        self.models = os.path.join(root, "assets/minecraft/models/block")
        self.states = os.path.join(root, "assets/minecraft/blockstates")

    def model(self, name):
        name = name.replace("minecraft:", "").replace("block/", "")
        with open(os.path.join(self.models, name + ".json")) as f:
            return json.load(f)

    def elements(self, name):
        m = self.model(name)
        while "elements" not in m:
            m = self.model(m["parent"])
        return m["elements"]

    def blockstate(self, name):
        with open(os.path.join(self.states, name + ".json")) as f:
            return json.load(f)


def default_uv(face, lo, hi):
    """`FaceBakery.defaultFaceUV`."""
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    return {
        "down": [x0, 16 - z1, x1, 16 - z0],
        "up": [x0, z0, x1, z1],
        "north": [16 - x1, 16 - y1, 16 - x0, 16 - y0],
        "south": [x0, 16 - y1, x1, 16 - y0],
        "west": [z0, 16 - y1, z1, 16 - y0],
        "east": [16 - z1, 16 - y1, 16 - z0, 16 - y0],
    }[face]


def turn(p, xr, yr, size=16):
    """A blockstate's rotation: `x` 90 takes north down, `y` 90 north east."""
    x, y, z = p
    for _ in range(xr // 90):
        y, z = z, size - y
    for _ in range(yr // 90):
        x, z = size - z, x
    return (x, y, z)


def game_uv(face, p):
    """The game's planar default (`chunk.wgsl`'s `face_uv`) in texels."""
    x, y, z = p
    return [(-z, -y), (z, -y), (x, z), (x, -z), (x, -y), (-x, -y)][face]


def quads(jar, model, xr, yr, extra=False):
    """Each face of the turned model: game face, rect, vertices and Java UVs
    (and with `extra`, its texture variable and turned cullface). With
    `extra`, elements turned by their own `rotation` (a lantern's handle)
    are left out: the game's quads can't draw them; so are elements on the
    half-sixteenth grid (the glow planes round a lit repeater's or
    comparator's torches), which a detail quad can't place."""
    out = []
    for e in jar.elements(model):
        if extra and e.get("rotation", {}).get("angle", 0):
            continue
        if extra and any(abs(c * 2 - round(c * 2)) < 1e-6 and c != round(c) for c in e["from"] + e["to"]):
            continue
        lo, hi = e["from"], e["to"]
        for face, fd in e["faces"].items():
            uv = fd.get("uv") or default_uv(face, lo, hi)
            shift = fd.get("rotation", 0) // 90
            verts, uvs = [], []
            for i, ext in enumerate(FACE[face]):
                p = tuple(hi[a] if ext[a] else lo[a] for a in range(3))
                j = (i + shift) % 4
                uvs.append((uv[0] if j in (0, 1) else uv[2], uv[1] if j in (0, 3) else uv[3]))
                verts.append(turn(p, xr, yr))
            gf = GAME_FACE[turn(NORMAL[face], xr, yr, 0)]
            rlo = [min(v[a] for v in verts) for a in range(3)]
            rhi = [max(v[a] for v in verts) for a in range(3)]
            if extra:
                cull = fd.get("cullface")
                cull = GAME_FACE[turn(NORMAL[cull], xr, yr, 0)] if cull else 6
                out.append((gf, rlo, rhi, verts, uvs, fd["texture"].lstrip("#"), cull))
            else:
                out.append((gf, rlo, rhi, verts, uvs))
    return out


def model_rows(jar, family, applied_per_row, textures, lines, fixture, name):
    """v1.0 gap track 6f: a `[&[ModelFace]; N]` table of whole models, one
    row per (label, [(model, x, y)]), each face with its UV symmetry and
    texel offset, texture slot (index in `textures`), turned cullface (6 for
    none) and whether it is one of Java's planes just inside the cell's edge
    facing into it."""
    lines.append(f"pub(super) const {name}: [&[ModelFace]; {len(applied_per_row)}] = [")
    for label, applied in applied_per_row:
        faces = []
        for model, xr, yr in applied:
            faces.extend(quads(jar, model, xr, yr, extra=True))
        fixture.setdefault(family, {})[label] = [
            [gf, lo, hi, [[list(p), list(t)] for p, t in zip(verts, uvs)]] for gf, lo, hi, verts, uvs, _, _ in faces
        ]
        entries = []
        for gf, lo, hi, verts, uvs, tex, cull in faces:
            axis, positive = gf // 2, gf % 2 == 0
            depth = (hi if positive else lo)[axis]
            rlo = [int(round(x)) for x in lo]
            rhi = [int(round(x)) for x in hi]
            if any(abs(a - b) > 0.01 for a, b in zip(lo + hi, rlo + rhi)):
                raise ValueError(f"{family} face {gf} {lo}-{hi} off the grid")
            # A plane just inside the cell's edge facing out is drawn on
            # the edge; facing in, at its inset (depth codes 17 and 18).
            inset = depth != round(depth) and round(depth) != (16 if positive else 0)
            m, (du, dv) = transform(gf, rlo, rhi, verts, uvs)
            if m not in SYMMETRIES:
                raise ValueError(f"{family} face {gf} {lo}-{hi}: {m} isn't a symmetry")
            entry = (gf, rlo, rhi, SYMMETRIES.index(m), du, dv, textures.index(tex), cull, inset)
            if entry not in entries:
                entries.append(entry)
        body = ", ".join(
            f"mf({f}, {lo}, {hi}, {m}, [{du}, {dv}], {t}, {c}, {str(i).lower()})"
            for f, lo, hi, m, du, dv, t, c, i in entries
        )
        lines.append(f"    // {label}\n    &[{body}],")
    lines.append("];")


def transform(gf, lo, hi, verts, uvs):
    """The 2 x 2 map and texel offset taking the game's planar UVs to Java's."""
    g = [game_uv(gf, p) for p in verts]
    d1 = (g[1][0] - g[0][0], g[1][1] - g[0][1])
    d3 = (g[3][0] - g[0][0], g[3][1] - g[0][1])
    j1 = (uvs[1][0] - uvs[0][0], uvs[1][1] - uvs[0][1])
    j3 = (uvs[3][0] - uvs[0][0], uvs[3][1] - uvs[0][1])
    det = d1[0] * d3[1] - d1[1] * d3[0]
    if not det:
        raise ValueError(f"degenerate face {gf} {lo}-{hi}")
    a = (j1[0] * d3[1] - j3[0] * d1[1]) / det
    b = (j3[0] * d1[0] - j1[0] * d3[0]) / det
    c = (j1[1] * d3[1] - j3[1] * d1[1]) / det
    d = (j3[1] * d1[0] - j1[1] * d3[0]) / det
    m = tuple(int(round(x)) + 0 for x in (a, b, c, d))
    off = (
        int(round(uvs[0][0] - a * g[0][0] - b * g[0][1])) % 16,
        int(round(uvs[0][1] - c * g[0][0] - d * g[0][1])) % 16,
    )
    return m, off


def op_of(gf, lo, hi, verts, uvs):
    """The face's op (bits 0-2 symmetry, 3-5 offset, 6 on the cell's edge),
    or None for the default UVs; raises if the game can't store it."""
    m, off = transform(gf, lo, hi, verts, uvs)
    if m == (1, 0, 0, 1) and off == (0, 0):
        return None
    axis = gf // 2
    depth = hi[axis] if gf % 2 == 0 else lo[axis]
    edge = depth == (16 if gf % 2 == 0 else 0)
    if m not in SYMMETRIES or off not in OFFSETS or (not edge and off != (0, 0)):
        raise ValueError(f"face {gf} {lo}-{hi}: {m} {off} can't be stored")
    return SYMMETRIES.index(m) | OFFSETS.index(off) << 3 | (64 if edge else 0)


# v1.0 second gap round R6: whole Java models baked as `FaceBakery` bakes
# them, for the faces the 12-byte detail quad can't hold (texel offsets on
# ambient-occluded faces, coordinates off the sixteenth grid, elements
# turned by their own `rotation`). Directions in Java's order.
DIRS = {
    "down": (0, -1, 0),
    "up": (0, 1, 0),
    "north": (0, 0, -1),
    "south": (0, 0, 1),
    "west": (-1, 0, 0),
    "east": (1, 0, 0),
}
# Positions in 1/4096 block, UVs in 1/4096 of the texture.
UNIT = 4096


def matmul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]


def apply(m, p):
    return [sum(m[i][k] * p[k] for k in range(3)) for i in range(3)]


def axis_rotation(axis, degrees):
    """`Matrix4f.rotation(angle, unit axis)`: right-handed about +axis."""
    import math

    t = math.radians(degrees)
    c, s = math.cos(t), math.sin(t)
    if axis == "x":
        return [[1, 0, 0], [0, c, -s], [0, s, c]]
    if axis == "y":
        return [[c, 0, s], [0, 1, 0], [-s, 0, c]]
    return [[c, -s, 0], [s, c, 0], [0, 0, 1]]


def element_transform(rot):
    """`CuboidRotation.computeTransform`: the rotation, times the rescale
    (1 / the largest component of each turned unit axis) when asked."""
    if "axis" in rot:
        m = axis_rotation(rot["axis"], rot["angle"]) if rot["angle"] else [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    else:
        # `EulerXYZRotation`: rotationZYX(z, y, x) = Rz * Ry * Rx.
        m = matmul(
            axis_rotation("z", rot.get("z", 0)),
            matmul(axis_rotation("y", rot.get("y", 0)), axis_rotation("x", rot.get("x", 0))),
        )
    identity = all(abs(m[i][j] - (i == j)) < 1e-9 for i in range(3) for j in range(3))
    if rot.get("rescale") and not identity:
        scale = []
        for a in range(3):
            col = [m[i][a] for i in range(3)]
            scale.append(1 / max(abs(c) for c in col))
        m = [[m[i][j] * scale[j] for j in range(3)] for i in range(3)]
    return m


def state_matrix(xr, yr):
    """The blockstate's turn (`Quadrant.fromXYAngles`: y's `BLOCK_ROT_Y`
    after x's `BLOCK_ROT_X`, each -90 degrees a step)."""
    m = matmul(axis_rotation("y", -yr), axis_rotation("x", -xr))
    return [[round(v) for v in row] for row in m]


def nearest(n):
    """`Direction.getApproximateNearest`."""
    best, product = None, -1e9
    for name, d in DIRS.items():
        p = n[0] * d[0] + n[1] * d[1] + n[2] * d[2]
        if p > product:
            best, product = name, p
    return best


def closest_facing(n):
    """`FaceBakery.findClosestDirection`: the first direction (Java's
    order) with the largest positive product, None for none."""
    best, product = None, 0.0
    for name, d in DIRS.items():
        p = n[0] * d[0] + n[1] * d[1] + n[2] * d[2]
        if p >= 0 and p > product:
            best, product = name, p
    return best


L2G = {
    "south": [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
    "east": axis_rotation("y", 90),
    "west": axis_rotation("y", -90),
    "north": axis_rotation("y", 180),
    "up": axis_rotation("x", -90),
    "down": axis_rotation("x", 90),
}


def inverse(m):
    # Every matrix here is orthogonal.
    return [[m[j][i] for j in range(3)] for i in range(3)]


def uv_lock(state, face):
    """`BlockModelRotation.WithUvLock.inverseFaceTransformation`: the
    inverse of `BlockMath.getFaceTransformation(state, face)`."""
    action = matmul(state, L2G[face])
    side = nearest(apply(action, [0, 0, 1]))
    return inverse(matmul(inverse(L2G[side]), action))


def resolved_textures(jar, model):
    """The model's texture variables with its parents', each followed to
    the texture it names (without namespace and folder)."""
    tex = {}
    m = jar.model(model)
    while True:
        for k, v in m.get("textures", {}).items():
            tex.setdefault(k, v)
        if "parent" not in m:
            break
        m = jar.model(m["parent"])

    def name(var):
        v = var
        for _ in range(8):
            if not v.startswith("#") and v in tex and not tex[v].startswith("minecraft:") and "/" not in tex[v]:
                v = "#" + tex[v]
            if v.startswith("#"):
                v = tex.get(v[1:], v)
            else:
                break
        return v.split("/")[-1]

    return name


def bake(jar, model, xr, yr, uvlock, keep, by_name=False):
    """Every face of `model` turned by the blockstate's `x` and `y`
    (`uvlock` as the variant says), as `FaceBakery.bakeQuad` bakes it:
    vertices in `FaceInfo` order, then each turned about its element's
    origin (with the rescale) and about the block's middle, UVs by the
    face's `Quadrant`, uvlocked if asked; the quad's direction from its
    normal and, for an element without rotation, its vertices rewound to
    that direction's `FaceInfo` order. `keep(element)` picks elements.
    Returns (game dir, shade dir, cullface, texture, rotated, vertices,
    uvs) with vertices in blocks and uvs in texture units."""
    out = []
    state = state_matrix(xr, yr)
    texture_name = resolved_textures(jar, model) if by_name else None
    m = jar.model(model)
    ao = m.get("ambientocclusion")
    name = model
    while ao is None and "parent" in m:
        m = jar.model(m["parent"])
        ao = m.get("ambientocclusion")
    for e in jar.elements(name):
        if not keep(e):
            continue
        lo, hi = e["from"], e["to"]
        rot = e.get("rotation")
        er = None
        if rot:
            er = ([c / 16 for c in rot["origin"]], element_transform(rot))
        for face, fd in e["faces"].items():
            uv = fd.get("uv") or default_uv(face, lo, hi)
            shift = fd.get("rotation", 0) // 90
            lock = uv_lock(state, face) if uvlock else None
            verts, uvs = [], []
            for i, ext in enumerate(FACE[face]):
                p = [(hi[a] if ext[a] else lo[a]) / 16 for a in range(3)]
                if er:
                    o, t = er
                    p = [c + oc for c, oc in zip(apply(t, [c - oc for c, oc in zip(p, o)]), o)]
                p = [c + 0.5 for c in apply(state, [c - 0.5 for c in p])]
                j = (i + shift) % 4
                u = (uv[0] if j in (0, 1) else uv[2]) / 16
                v = (uv[1] if j in (0, 3) else uv[3]) / 16
                if lock is not None:
                    t = apply(lock, [u - 0.5, v - 0.5, 0])
                    u, v = t[0] + 0.5, t[1] + 0.5
                verts.append([round(c * UNIT) / UNIT for c in p])
                uvs.append([round(u * UNIT) / UNIT, round(v * UNIT) / UNIT])
            a = [verts[1][k] - verts[0][k] for k in range(3)]
            b = [verts[2][k] - verts[0][k] for k in range(3)]
            n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
            length = sum(c * c for c in n) ** 0.5
            facing = closest_facing([c / length for c in n]) if length else None
            if er is None and facing:
                # `recalculateWinding`.
                mins = [min(v[k] for v in verts) for k in range(3)]
                maxs = [max(v[k] for v in verts) for k in range(3)]
                for k, ext in enumerate(FACE[facing]):
                    want = [maxs[a] if ext[a] else mins[a] for a in range(3)]
                    s = next(i for i in range(k, 4) if verts[i] == want)
                    verts[k], verts[s] = verts[s], verts[k]
                    uvs[k], uvs[s] = uvs[s], uvs[k]
            facing = facing or "up"
            # 26.3 has no `shade` flag; `shade_direction_override` names the
            # direction shaded by, unturned (`MaterialInfo` keeps it as read).
            shade = e.get("shade_direction_override")
            cull = fd.get("cullface")
            cull = GAME_FACE[tuple(apply(state, list(DIRS[cull])))] if cull else 6
            out.append(
                (
                    GAME_FACE[DIRS[facing]],
                    GAME_FACE[DIRS[shade or facing]],
                    cull,
                    texture_name(fd["texture"]) if by_name else fd["texture"].lstrip("#"),
                    bool(er)
                    and any(
                        abs(x) > 1e-9 for x in (rot.get("angle", 0), rot.get("x", 0), rot.get("y", 0), rot.get("z", 0))
                    ),
                    verts,
                    uvs,
                    ao is False,
                )
            )
    return out


class Baked:
    """The flat table of baked faces (`JAVA_FACES`) and the families' rows
    of face indices."""

    def __init__(self):
        self.faces = []
        self.index = {}
        self.tables = []

    def family(self, jar, name, rows, textures, fixture, family, by_name=False):
        """`rows`: (label, [(model, x, y, uvlock)], keep). With `by_name`,
        `textures` names the textures themselves rather than the models'
        variables (for families whose models share a variable name for
        different textures)."""
        table = []
        for label, applied, keep in rows:
            ids = []
            fix = []
            for model, xr, yr, lock in applied:
                for gf, shade, cull, tex, rotated, verts, uvs, no_ao in bake(jar, model, xr, yr, lock, keep, by_name):
                    pos = [[int(round(c * UNIT)) for c in v] for v in verts]
                    uv = [[int(round(c * UNIT)) for c in t] for t in uvs]
                    if any(not 0 <= c <= UNIT for t in uv for c in t):
                        raise ValueError(f"{family} {label}: uv {uv} outside the texture")
                    flags = int(rotated) | int(no_ao) << 1
                    key = (tuple(map(tuple, pos)), tuple(map(tuple, uv)), gf, shade, cull, textures.index(tex), flags)
                    if key not in self.index:
                        self.index[key] = len(self.faces)
                        self.faces.append(key)
                    ids.append(self.index[key])
                    fix.append([gf, tex, rotated, [[v, t] for v, t in zip(verts, uvs)]])
            fixture.setdefault(family, {})[label] = fix
            table.append((label, ids))
        self.tables.append((name, table))

    def emit(self, lines):
        lines.append(f"pub(super) static JAVA_FACES: [JFace; {len(self.faces)}] = [")
        for pos, uv, gf, shade, cull, tex, flags in self.faces:
            p = ", ".join(f"[{x}, {y}, {z}]" for x, y, z in pos)
            t = ", ".join(f"[{u}, {v}]" for u, v in uv)
            lines.append(f"    jf([{p}], [{t}], {gf}, {shade}, {cull}, {tex}, {flags}),")
        lines.append("];")
        for name, table in self.tables:
            lines.append(f"pub(super) const {name}: [&[u16]; {len(table)}] = [")
            for label, ids in table:
                lines.append(f"    // {label}\n    &{ids},")
            lines.append("];")


def variant_apps(v):
    return [
        (a["model"], a.get("x", 0), a.get("y", 0), a.get("uvlock", False)) for a in (v if isinstance(v, list) else [v])
    ]


def every(_e):
    return True


def turned(e):
    """Elements turned by their own rotation (the lantern's handle)."""
    r = e.get("rotation") or {}
    return any(r.get(k, 0) for k in ("angle", "x", "y", "z"))


def half_grid(e):
    """Elements on the half-sixteenth grid (a lit diode's glow planes)."""
    return any(abs(c * 2 - round(c * 2)) < 1e-6 and c != round(c) for c in e["from"] + e["to"])


def baked_families(jar, baked, fixture):
    facings = ["south", "north", "east", "west"]
    dirs6 = ["down", "up", "north", "south", "west", "east"]

    def variants(state):
        return jar.blockstate(state)["variants"]

    def pick(vs, key):
        """The variant whose properties all agree with `key`'s (Java's
        keys may name fewer properties than the state has)."""
        want = dict(kv.split("=") for kv in key.split(",") if kv)
        for k, v in vs.items():
            have = dict(kv.split("=") for kv in k.split(",") if kv)
            if all(want.get(p) == x for p, x in have.items()):
                return v
        raise KeyError(key)

    def simple(name, state, keys, textures, family, by_name=False, keep=every):
        vs = variants(state)
        rows = [(k, variant_apps(pick(vs, k)), keep) for k in keys]
        baked.family(jar, name, rows, textures, fixture, family, by_name)

    # Row orders (the Rust side reads them): facing rows south, north,
    # east, west; six-way rows down, up, north, south, west, east.
    simple("J_ANVILS", "anvil", [f"facing={f}" for f in facings], ["body", "top"], "j_anvils")
    simple(
        "J_GRINDSTONES",
        "grindstone",
        [f"face={a},facing={f}" for a in ("floor", "wall", "ceiling") for f in facings],
        ["pivot", "round", "side", "leg"],
        "j_grindstones",
    )
    simple(
        "J_LECTERNS",
        "lectern",
        [f"facing={f},has_book=false,powered=false" for f in facings],
        ["bottom", "base", "front", "sides", "top"],
        "j_lecterns",
    )
    simple(
        "J_STONECUTTERS",
        "stonecutter",
        [f"facing={f}" for f in facings],
        ["bottom", "top", "side", "saw"],
        "j_stonecutters",
    )
    simple(
        "J_BELLS",
        "bell",
        [f"attachment={a},facing={f}" for a in ("floor", "ceiling", "single_wall", "double_wall") for f in facings],
        ["bar", "post"],
        "j_bells",
    )
    simple(
        "J_LIGHTNING_RODS",
        "lightning_rod",
        [f"facing={d},powered=false,waterlogged=false" for d in dirs6],
        ["texture"],
        "j_lightning_rods",
    )
    simple("J_CHAINS", "iron_chain", [f"axis={a},waterlogged=false" for a in ("x", "y", "z")], ["all"], "j_chains")
    simple(
        "J_CAMPFIRES",
        "campfire",
        [f"facing={f},lit={lit},signal_fire=false" for f in facings for lit in ("false", "true")],
        ["log", "lit_log", "fire"],
        "j_campfires",
    )
    simple(
        "J_CANDLES",
        "candle",
        [f"candles={n},lit=false,waterlogged=false" for n in range(1, 5)],
        ["all"],
        "j_candles",
    )
    simple("J_CANDLE_CAKES", "candle_cake", ["lit=false"], ["bottom", "side", "top", "candle"], "j_candle_cakes")
    # Brewing stands: row = bottle 0 | bottle 1 << 1 | bottle 2 << 2.
    parts = jar.blockstate("brewing_stand")["multipart"]
    rows = []
    for bits in range(8):
        have = {f"has_bottle_{i}": str(bool(bits >> i & 1)).lower() for i in range(3)}
        applied = []
        for part in parts:
            when = part.get("when")
            if when and not all(have[k] == v for k, v in when.items()):
                continue
            applied.extend(variant_apps(part["apply"]))
        rows.append((f"bottles={bits:03b}", applied, every))
    baked.family(jar, "J_BREWING_STANDS", rows, ["base", "stand"], fixture, "j_brewing_stands")
    # Lanterns: only the handle's turned planes (the rest is LANTERNS).
    simple(
        "J_LANTERN_HANDLES", "lantern", ["hanging=false", "hanging=true"], ["lantern"], "j_lantern_handles", keep=turned
    )
    simple("J_STEMS", "pumpkin_stem", [f"age={a}" for a in range(8)], ["stem"], "j_stems")
    simple(
        "J_ATTACHED_STEMS",
        "attached_pumpkin_stem",
        [f"facing={f}" for f in facings],
        ["stem", "upperstem"],
        "j_attached_stems",
    )
    simple("J_CROPS", "wheat", ["age=0"], ["crop"], "j_crops")
    simple("J_FLOWER_POTS", "flower_pot", [""], ["flowerpot", "dirt"], "j_flower_pots")
    simple("J_POTTED_CROSSES", "potted_poppy", [""], ["flowerpot", "dirt", "plant"], "j_potted_crosses")
    simple(
        "J_PISTONS",
        "piston",
        [f"extended={x},facing={d}" for x in ("false", "true") for d in dirs6],
        ["bottom", "platform", "side", "inside"],
        "j_pistons",
    )
    simple(
        "J_PISTON_HEADS",
        "piston_head",
        [f"facing={d},short={s},type=normal" for d in dirs6 for s in ("false", "true")],
        ["platform", "side", "unsticky"],
        "j_piston_heads",
    )
    simple(
        "J_OBSERVERS",
        "observer",
        [f"facing={d},powered=false" for d in dirs6],
        ["bottom", "side", "top", "front"],
        "j_observers",
    )
    # Fence gates (uvlock), row = facing * 4 + in_wall * 2 + open; buttons
    # and levers, row = face (floor, wall, ceiling) * 8 + facing * 2 +
    # powered.
    simple(
        "J_FENCE_GATES",
        "oak_fence_gate",
        [f"facing={f},in_wall={w},open={o}" for f in facings for w in ("false", "true") for o in ("false", "true")],
        ["texture"],
        "j_fence_gates",
    )
    faces3 = ("floor", "wall", "ceiling")
    keys = [f"face={a},facing={f},powered={p}" for a in faces3 for f in facings for p in ("false", "true")]
    simple("J_BUTTONS", "oak_button", keys, ["texture"], "j_buttons")
    simple("J_LEVERS", "lever", keys, ["base", "lever"], "j_levers")
    # Cauldrons' bodies, baked for the inside's own texture (the contents
    # stay the game's box).
    simple("J_CAULDRONS", "cauldron", [""], ["side", "top", "bottom", "inside"], "j_cauldrons")
    # A lit repeater's and comparator's glow planes (the half-sixteenth
    # elements the code-29 tables leave out): repeater rows facing * 4 +
    # delay - 1 (powered, unlocked), comparator rows facing * 2 + subtract
    # (powered).
    vs = variants("repeater")
    rows = [
        (k, variant_apps(pick(vs, k)), half_grid)
        for k in (f"delay={d},facing={f},locked=false,powered=true" for f in facings for d in range(1, 5))
    ]
    baked.family(jar, "J_REPEATER_GLOWS", rows, ["slab", "top", "unlit", "lit", "lock"], fixture, "j_repeater_glows")
    vs = variants("comparator")
    rows = [
        (k, variant_apps(pick(vs, k)), half_grid)
        for k in (f"facing={f},mode={m},powered=true" for f in facings for m in ("compare", "subtract"))
    ]
    baked.family(jar, "J_COMPARATOR_GLOWS", rows, ["slab", "top", "unlit", "lit"], fixture, "j_comparator_glows")
    vs = variants("comparator")
    rows = [
        (k, variant_apps(pick(vs, k)), half_grid) for k in (f"facing={f},mode=subtract,powered=false" for f in facings)
    ]
    baked.family(
        jar,
        "J_COMPARATOR_SUBTRACT_GLOWS",
        rows,
        ["slab", "top", "unlit", "lit"],
        fixture,
        "j_comparator_subtract_glows",
    )
    # v1.0 second gap round R6b (appended, so the faces above keep their
    # indices). Beds: row = head * 4 + facing; red's models (every colour
    # is the same template with its own textures).
    simple(
        "J_BEDS",
        "red_bed",
        [f"facing={f},part={p}" for p in ("foot", "head") for f in facings],
        ["down", "up", "north", "south", "west", "east"],
        "j_beds",
    )

    def random(name, state, keys, textures, family, by_name=False):
        """One row per weighted alternative of each key, in the
        blockstate's order (`variants::pick` chooses among them)."""
        vs = variants(state)
        rows = []
        for k in keys:
            v = pick(vs, k)
            for i, alt in enumerate(v if isinstance(v, list) else [v]):
                rows.append((f"{k} #{i}", variant_apps(alt), every))
        baked.family(jar, name, rows, textures, fixture, family, by_name)

    def multipart(name, state, props, textures, family, by_name=False):
        """A row per property set in `props` (dicts of strings), every part
        whose `when` matches applied (an `OR` of alternatives, or plain
        values with `|`)."""
        parts = jar.blockstate(state)["multipart"]

        def matches(when, have):
            if "OR" in when:
                return any(matches(w, have) for w in when["OR"])
            return all(have.get(k) in str(v).split("|") for k, v in when.items())

        rows = []
        for have in props:
            applied = []
            for part in parts:
                when = part.get("when")
                if when and not matches(when, have):
                    continue
                applied.extend(variant_apps(part["apply"]))
            label = ",".join(f"{k}={v}" for k, v in have.items())
            rows.append((label, applied, every))
        baked.family(jar, name, rows, textures, fixture, family, by_name)

    # UX-01's explicit-UV families (R6b). Row orders as each comment says.
    # Scaffolding: stable, then the unstable (`bottom=true`) model.
    simple("J_SCAFFOLDING", "scaffolding", ["bottom=false", "bottom=true"], ["top", "side", "bottom"], "j_scaffolding")
    # End portal frames: row = eye * 4 + facing.
    simple(
        "J_END_PORTAL_FRAMES",
        "end_portal_frame",
        [f"eye={e},facing={f}" for e in ("false", "true") for f in facings],
        ["bottom", "top", "side", "eye"],
        "j_end_portal_frames",
    )
    # Daylight detectors: row = inverted.
    simple(
        "J_DAYLIGHT_DETECTORS",
        "daylight_detector",
        ["inverted=false", "inverted=true"],
        ["top", "side"],
        "j_daylight_detectors",
    )
    simple("J_DRAGON_EGGS", "dragon_egg", [""], ["all"], "j_dragon_eggs")
    simple("J_HEAVY_CORES", "heavy_core", [""], ["all"], "j_heavy_cores")
    # Composters: row = level (0-8).
    multipart(
        "J_COMPOSTERS",
        "composter",
        [{"level": str(n)} for n in range(9)],
        ["composter_bottom", "composter_top", "composter_side", "composter_compost", "composter_ready"],
        "j_composters",
        True,
    )
    # Sea pickles: row = ((pickles - 1) * 2 + waterlogged) * 4 + the
    # random turn.
    random(
        "J_SEA_PICKLES",
        "sea_pickle",
        [f"pickles={n},waterlogged={w}" for n in range(1, 5) for w in ("false", "true")],
        ["all"],
        "j_sea_pickles",
    )
    # Turtle eggs: row = ((eggs - 1) * 3 + hatch) * 4 + the random turn.
    random(
        "J_TURTLE_EGGS",
        "turtle_egg",
        [f"eggs={n},hatch={h}" for n in range(1, 5) for h in range(3)],
        ["turtle_egg", "turtle_egg_slightly_cracked", "turtle_egg_very_cracked"],
        "j_turtle_eggs",
        True,
    )
    # Tripwire hooks: row = facing * 4 + attached * 2 + powered.
    simple(
        "J_TRIPWIRE_HOOKS",
        "tripwire_hook",
        [f"attached={a},facing={f},powered={p}" for f in facings for a in ("false", "true") for p in ("false", "true")],
        ["hook", "wood", "tripwire"],
        "j_tripwire_hooks",
    )
    # Tripwire: row = attached * 16 + north | east << 1 | south << 2 |
    # west << 3.
    keys = []
    for a in ("false", "true"):
        for bits in range(16):
            on = {d: str(bool(bits >> i & 1)).lower() for i, d in enumerate(("north", "east", "south", "west"))}
            keys.append(f"attached={a},east={on['east']},north={on['north']},south={on['south']},west={on['west']}")
    simple("J_TRIPWIRES", "tripwire", keys, ["texture"], "j_tripwires")
    # Big dripleaves: row = facing * 4 + tilt (none, unstable, partial,
    # full); stems: row = facing; small dripleaves: row = facing * 2 +
    # upper.
    simple(
        "J_BIG_DRIPLEAVES",
        "big_dripleaf",
        [f"facing={f},tilt={t}" for f in facings for t in ("none", "unstable", "partial", "full")],
        ["top", "side", "tip", "stem"],
        "j_big_dripleaves",
    )
    simple("J_DRIPLEAF_STEMS", "big_dripleaf_stem", [f"facing={f}" for f in facings], ["stem"], "j_dripleaf_stems")
    simple(
        "J_SMALL_DRIPLEAVES",
        "small_dripleaf",
        [f"facing={f},half={h}" for f in facings for h in ("lower", "upper")],
        ["small_dripleaf_stem_bottom", "small_dripleaf_stem_top", "small_dripleaf_side", "small_dripleaf_top"],
        "j_small_dripleaves",
        True,
    )
    # Mangrove propagules: row 0 standing (every age), then hanging by age.
    simple(
        "J_PROPAGULES",
        "mangrove_propagule",
        ["age=0,hanging=false"] + [f"age={a},hanging=true" for a in range(5)],
        ["mangrove_propagule", "mangrove_propagule_hanging"],
        "j_propagules",
        True,
    )
    # Vines: row = the wall (south, north, east, west), a vine on that wall
    # alone.
    multipart(
        "J_VINES",
        "vine",
        [{d: str(d == f).lower() for d in ("north", "east", "south", "west", "up")} for f in facings],
        ["vine"],
        "j_vines",
    )
    # Crafters: row = orientation (`crafter::ORIENTATIONS`) * 4 + triggered
    # * 2 + crafting.
    orientations = [
        "down_east",
        "down_north",
        "down_south",
        "down_west",
        "up_east",
        "up_north",
        "up_south",
        "up_west",
        "west_up",
        "east_up",
        "north_up",
        "south_up",
    ]
    simple(
        "J_CRAFTERS",
        "crafter",
        [
            f"crafting={c},orientation={o},triggered={t}"
            for o in orientations
            for t in ("false", "true")
            for c in ("false", "true")
        ],
        ["bottom", "top", "north", "south", "west", "east"],
        "j_crafters",
    )
    # Vaults: row = ominous * 16 + state * 4 + facing.
    simple(
        "J_VAULTS",
        "vault",
        [
            f"facing={f},ominous={o},vault_state={v}"
            for o in ("false", "true")
            for v in ("inactive", "active", "unlocking", "ejecting")
            for f in facings
        ],
        ["front", "side", "top", "bottom"],
        "j_vaults",
    )
    # Signs (drawn outside the terrain, `render::signs`): standing rows =
    # rotation; wall rows = facing; hanging rows = attached * 16 +
    # rotation; wall hanging rows = facing. Every wood's are oak's models
    # with its own texture.
    simple("J_SIGNS", "oak_sign", [f"rotation={r}" for r in range(16)], ["all"], "j_signs")
    simple("J_WALL_SIGNS", "oak_wall_sign", [f"facing={f}" for f in facings], ["all"], "j_wall_signs")
    simple(
        "J_HANGING_SIGNS",
        "oak_hanging_sign",
        [f"attached={a},rotation={r}" for a in ("false", "true") for r in range(16)],
        ["all"],
        "j_hanging_signs",
    )
    simple(
        "J_WALL_HANGING_SIGNS",
        "oak_wall_hanging_sign",
        [f"facing={f}" for f in facings],
        ["all"],
        "j_wall_hanging_signs",
    )
    # Sniffer eggs: row = hatch.
    simple(
        "J_SNIFFER_EGGS",
        "sniffer_egg",
        [f"hatch={h}" for h in range(3)],
        ["north", "east", "south", "west", "top", "bottom"],
        "j_sniffer_eggs",
    )
    # v1.2 Track 6: wall torches (`template_torch_wall`, tilted 22.5
    # degrees), row = facing; redstone wall torches
    # (`template_redstone_torch_wall` and `template_torch_wall_unlit`),
    # row = facing * 2 + lit.
    simple("J_WALL_TORCHES", "copper_wall_torch", [f"facing={f}" for f in facings], ["torch"], "j_wall_torches")
    simple(
        "J_REDSTONE_WALL_TORCHES",
        "redstone_wall_torch",
        [f"facing={f},lit={lit}" for f in facings for lit in ("false", "true")],
        ["torch"],
        "j_redstone_wall_torches",
    )
    # v1.2 Track 8 (appended, so the faces above keep their indices):
    # vines on any faces, row = the game's face mask (`world::vines`:
    # south 1, north 2, east 4, west 8, up 16); row 0 is Java's no-face
    # state, which the game never places.
    multipart(
        "J_VINE_STATES",
        "vine",
        [
            {
                d: str(bool(mask & bit)).lower()
                for d, bit in (("north", 2), ("east", 4), ("south", 1), ("west", 8), ("up", 16))
            }
            for mask in range(32)
        ],
        ["vine"],
        "j_vine_states",
    )
    # v1.14 Track 1 (appended likewise): the standing torch (`template_torch`;
    # soul and copper torches are the same model with their own texture),
    # one row; flower beds (`flowerbed_1` to `flowerbed_4`), row = facing *
    # 4 + amount - 1, wildflowers' models being pink petals' with their own
    # textures; leaf litter (`template_leaf_litter_*`), the same rows.
    simple("J_TORCHES", "torch", [""], ["torch"], "j_torches")
    multipart(
        "J_FLOWERBEDS",
        "pink_petals",
        [{"facing": f, "flower_amount": str(n)} for f in facings for n in range(1, 5)],
        ["flowerbed", "stem"],
        "j_flowerbeds",
    )
    multipart(
        "J_LEAF_LITTER",
        "leaf_litter",
        [{"facing": f, "segment_amount": str(n)} for f in facings for n in range(1, 5)],
        ["texture"],
        "j_leaf_litter",
    )
    # v1.14, after its tracks (appended likewise): the cactus, one row (every
    # age draws the same model).
    simple("J_CACTI", "cactus", [""], ["bottom", "side", "top"], "j_cacti")
    # And the spawners (`cube_all_inner_faces`, `cube_bottom_top_inner_faces`),
    # whose far bars show from inside: a monster spawner and a trial spawner,
    # one row each (every state draws the same model).
    simple("J_SPAWNERS", "spawner", [""], ["all"], "j_spawners")
    simple(
        "J_TRIAL_SPAWNERS",
        "trial_spawner",
        ["ominous=false,trial_spawner_state=inactive"],
        ["bottom", "side", "top"],
        "j_trial_spawners",
    )


def main():
    jar = Jar(sys.argv[1])
    lines = []
    fixture = {}

    def state_ops(family, label, v):
        faces = quads(jar, v["model"], v.get("x", 0), v.get("y", 0))
        fixture.setdefault(family, {}).setdefault(label, []).extend(
            [gf, lo, hi, [[list(p), list(t)] for p, t in zip(verts, uvs)]] for gf, lo, hi, verts, uvs in faces
        )
        ops = []
        for gf, lo, hi, verts, uvs in faces:
            o = op_of(gf, lo, hi, verts, uvs)
            if o is not None:
                ops.append((gf, [int(x) for x in lo], [int(x) for x in hi], o))
        return ops

    def emit(name, rows):
        lines.append(f"pub(super) const {name}: [&[Op]; {len(rows)}] = [")
        for label, ops in rows:
            body = ", ".join(f"op({f}, {lo}, {hi}, {o})" for f, lo, hi, o in ops)
            lines.append(f"    // {label}\n    &[{body}],")
        lines.append("];")

    facings = ["south", "north", "east", "west"]
    # Doors: row = facing * 8 + upper * 4 + hinge_right * 2 + open.
    rows = []
    variants = jar.blockstate("oak_door")["variants"]
    for fac in facings:
        for half in ("lower", "upper"):
            for hinge in ("left", "right"):
                for is_open in ("false", "true"):
                    label = f"facing={fac},half={half},hinge={hinge},open={is_open}"
                    v = variants[label]
                    note = f"{label} {v['model'].split('/')[-1]} y{v.get('y', 0)}"
                    rows.append((note, state_ops("doors", label, v)))
    emit("DOORS", rows)
    # Trapdoors: row = facing * 4 + top * 2 + open; oak's template and the
    # orientable one (acacia's).
    for name, state, family in (
        ("TRAPDOORS", "oak_trapdoor", "trapdoors"),
        ("ORIENTABLE_TRAPDOORS", "acacia_trapdoor", "orientable_trapdoors"),
    ):
        rows = []
        variants = jar.blockstate(state)["variants"]
        for fac in facings:
            for half in ("bottom", "top"):
                for is_open in ("false", "true"):
                    label = f"facing={fac},half={half},open={is_open}"
                    v = variants[label]
                    note = f"{label} {v['model'].split('/')[-1]} x{v.get('x', 0)} y{v.get('y', 0)}"
                    rows.append((note, state_ops(family, label, v)))
        emit(name, rows)
    # Panes: one table keyed by rect over every part, and the fixture per
    # connection set.
    parts = jar.blockstate("glass_pane")["multipart"]
    pane = {}
    for bits in range(16):
        sides = {"north": bits & 1, "east": bits >> 1 & 1, "south": bits >> 2 & 1, "west": bits >> 3 & 1}
        label = "".join(k[0] for k in ("north", "east", "south", "west") if sides[k]) or "-"
        for part in parts:
            when = part.get("when")
            if when and not all(str(bool(sides[k])).lower() == want for k, want in when.items()):
                continue
            applied = part["apply"] if isinstance(part["apply"], list) else [part["apply"]]
            for v in applied:
                for f, lo, hi, o in state_ops("panes", label, v):
                    key = (f, tuple(lo), tuple(hi))
                    if pane.get(key, o) != o:
                        raise ValueError(f"pane faces disagree at {key}")
                    pane[key] = o
    lines.append(f"pub(super) const PANES: [Op; {len(pane)}] = [")
    for (f, lo, hi), o in sorted(pane.items()):
        lines.append(f"    op({f}, {list(lo)}, {list(hi)}, {o}),")
    lines.append("];")
    # v1.0 gap track 6f: bars, every face of every applied part, row =
    # north | east << 1 | south << 2 | west << 3 (copper bars' blockstates
    # are iron bars' with their own textures).
    parts = jar.blockstate("iron_bars")["multipart"]
    rows = []
    for bits in range(16):
        sides = {"north": bits & 1, "east": bits >> 1 & 1, "south": bits >> 2 & 1, "west": bits >> 3 & 1}
        label = "".join(k[0] for k in ("north", "east", "south", "west") if sides[k]) or "-"
        applied = []
        for part in parts:
            when = part.get("when")
            if when and not all(str(bool(sides[k])).lower() == want for k, want in when.items()):
                continue
            for v in part["apply"] if isinstance(part["apply"], list) else [part["apply"]]:
                applied.append((v["model"], v.get("x", 0), v.get("y", 0)))
        rows.append((label, applied))
    model_rows(jar, "bars", rows, ["bars", "edge"], lines, fixture, "BARS")
    # Hoppers: row = down, north, south, east, west.
    variants = jar.blockstate("hopper")["variants"]
    rows = []
    for fac in ("down", "north", "south", "east", "west"):
        v = variants[f"facing={fac}"]
        rows.append((f"facing={fac}", [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "hoppers", rows, ["side", "top", "inside"], lines, fixture, "HOPPERS")
    # End rods: row = Java's `Direction` order (down, up, north, south,
    # west, east).
    variants = jar.blockstate("end_rod")["variants"]
    rows = []
    for fac in ("down", "up", "north", "south", "west", "east"):
        v = variants[f"facing={fac}"]
        rows.append((f"facing={fac}", [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "end_rods", rows, ["end_rod"], lines, fixture, "END_RODS")
    # Lanterns (and soul and copper lanterns, the same templates): row =
    # standing, hanging; the handle's turned planes are left out.
    variants = jar.blockstate("lantern")["variants"]
    rows = []
    for hanging in ("false", "true"):
        v = variants[f"hanging={hanging}"]
        rows.append((f"hanging={hanging}", [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "lanterns", rows, ["lantern"], lines, fixture, "LANTERNS")
    # v1.0 final F10: repeaters, row = facing (south, north, east, west) *
    # 16 + (delay - 1) * 4 + locked * 2 + powered; comparators, row = facing * 4 + subtract * 2 + powered; cocoa,
    # row = facing * 3 + age.
    variants = jar.blockstate("repeater")["variants"]
    rows = []
    for fac in facings:
        for delay in range(1, 5):
            for locked in ("false", "true"):
                for powered in ("false", "true"):
                    label = f"delay={delay},facing={fac},locked={locked},powered={powered}"
                    v = variants[label]
                    rows.append((label, [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "repeaters", rows, ["slab", "top", "unlit", "lit", "lock"], lines, fixture, "REPEATERS")
    variants = jar.blockstate("comparator")["variants"]
    rows = []
    for fac in facings:
        for mode in ("compare", "subtract"):
            for powered in ("false", "true"):
                label = f"facing={fac},mode={mode},powered={powered}"
                v = variants[label]
                rows.append((label, [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "comparators", rows, ["slab", "top", "unlit", "lit"], lines, fixture, "COMPARATORS")
    variants = jar.blockstate("cocoa")["variants"]
    rows = []
    for fac in facings:
        for age in range(3):
            label = f"age={age},facing={fac}"
            v = variants[label]
            rows.append((label, [(v["model"], v.get("x", 0), v.get("y", 0))]))
    model_rows(jar, "cocoa", rows, ["cocoa"], lines, fixture, "COCOA")
    # Cauldrons: baked (`J_CAULDRONS`, v1.0 second gap round R6).
    # Glazed terracotta: the fixture only (the game turns its layers).
    for label, v in jar.blockstate("white_glazed_terracotta")["variants"].items():
        state_ops("glazed", label, v)

    baked = Baked()
    baked_fixture = {}
    baked_families(jar, baked, baked_fixture)
    baked.emit(lines)

    header = [
        "// Generated by tools/extract_java_model_uvs.py from the Java 26.3 client jar's",
        "// block models and blockstates (v1.0 gap tracks 6e and 6f, final F10). Do not edit by hand.",
        "// Each entry: a face (0 +X .. 5 -Z), its rect in sixteenths, and its UV op",
        "// (bits 0-2 the transform, 3-5 the offset, bit 6 on the cell's edge);",
        "// a model face has its symmetry, texel offset, texture slot, cullface (6 none) and whether",
        "// it is a plane inset from the cell's edge.",
        "",
    ]
    with open(sys.argv[2], "w") as f:
        f.write("\n".join(header + lines) + "\n")
    with open(sys.argv[3], "w") as f:
        json.dump(fixture, f, separators=(",", ":"))
    with open(sys.argv[4], "w") as f:
        json.dump(baked_fixture, f, separators=(",", ":"))


if __name__ == "__main__":
    main()
