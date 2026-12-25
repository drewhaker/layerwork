# /// script
# requires-python = ">=3.12,<3.13"
# dependencies = ["cadquery==2.6.1", "cadquery-ocp==7.8.1.1.post1", "numpy==2.5.5"]
# ///
"""Rebuild the six original millimetre examples with uv run scripts/generate-gallery.py."""

from math import cos, radians, sin
from pathlib import Path
from tempfile import TemporaryDirectory

import cadquery as cq
import numpy as np

OUT = Path(__file__).resolve().parents[1] / "fixtures/gallery"


def block(width, depth, height, x=0.0, y=0.0):
    return cq.Workplane("XY").box(width, depth, height, centered=(True, True, False)).translate((x, y, 0))


def wall(width, height, front, depth, holes):
    """Backplate with through holes and conical seats facing the clip."""
    part = block(width, depth, height, y=front + depth / 2).edges("|Y and >Z").fillet(3.4)
    for x, z in holes:
        origin = (x, front - 0.1, z)
        part = part.cut(cq.Solid.makeCylinder(1.85, depth + 0.2, origin, (0, 1, 0)))
        part = part.cut(cq.Solid.makeCone(2.95, 1.85, 1.1, origin, (0, 1, 0)))
    return part


def spice_jar_clip():
    # The two arms run into a broad root and flare out at their rounded lips.
    cy, outer, inner = -2.0, 22.55, 19.5
    a, b = radians(40), radians(47)
    x, y = outer * cos(a), cy - outer * sin(a)
    u, v = inner * cos(b), cy - inner * sin(b)
    shell = (
        cq.Workplane("XY")
        .moveTo(15.6, -21.05)
        .bezier([(15.6, -19.0), (x - 2 * sin(a), y - 2 * cos(a)), (x, y)], includeCurrent=True)
        .threePointArc((outer, cy), (x, cy * 2 - y))
        .bezier([(x - 1.5 * sin(a), cy * 2 - y + 1.5 * cos(a)), (16, 16.2), (16, 20)], includeCurrent=True)
        .lineTo(-16, 20)
        .bezier([(-16, 16.2), (-x + 1.5 * sin(a), cy * 2 - y + 1.5 * cos(a)), (-x, cy * 2 - y)], includeCurrent=True)
        .threePointArc((-outer, cy), (-x, y))
        .bezier([(-x + 2 * sin(a), y - 2 * cos(a)), (-15.6, -19.0), (-15.6, -21.05)], includeCurrent=True)
        .threePointArc((-13.65, -23), (-11.7, -21.05))
        .bezier([(-11.7, -18.8), (-u + 2 * sin(b), v - 2 * cos(b)), (-u, v)], includeCurrent=True)
        .threePointArc((-inner, cy), (0, cy + inner))
        .threePointArc((inner, cy), (u, v))
        .bezier([(u - 2 * sin(b), v - 2 * cos(b)), (11.7, -18.8), (11.7, -21.05)], includeCurrent=True)
        .threePointArc((13.65, -23), (15.6, -21.05))
        .close()
        .extrude(8.6)
    )
    plate = wall(48, 16, 19.3, 3.7, [(-18.4, 11.8), (18.4, 11.8)])
    rounding = block(60, 52, 8.6, y=3).edges("|X and <Y").fillet(2.05)
    return shell.intersect(rounding).union(plate).edges().fillet(0.62)


def upright(x, z, radius, thickness, angle, depth):
    """Continuous circular seat with a semicircular lead-in on each arm."""
    a = radians(angle)
    c, s = cos(a), sin(a)
    ri, ro = radius, radius + thickness
    mid, r = (ri + ro) / 2, thickness / 2
    lip = (mid * c - r * s, mid * s + r * c)
    return (
        cq.Workplane("XZ")
        .moveTo(ro * c, ro * s)
        .threePointArc((0, -ro), (-ro * c, ro * s))
        .threePointArc((-lip[0], lip[1]), (-ri * c, ri * s))
        .threePointArc((0, -ri), (ri * c, ri * s))
        .threePointArc(lip, (ro * c, ro * s))
        .close()
        .extrude(depth / 2, both=True)
        .translate((x, 0, z))
    )


def snap_in_holder():
    body = block(94, 14, 5.4).edges("|Z").fillet(3.2)
    for side in (-1, 1):
        body = body.union(upright(side * 19, 19.4, 13.5, 3.3, 45, 14))
    body = body.faces("<Z").workplane().pushPoints([(-41, 0), (41, 0)]).hole(5.5, 8)
    return body.edges().fillet(0.6)


def modular_spice_rail():
    body = wall(164, 17, 15, 4.5, [(-76, 8.5), (76, 8.5)])
    # Each bow is anchored on one side and open on the other.
    bow = (
        cq.Workplane("XY")
        .moveTo(-15.5, 16)
        .lineTo(-15.5, 0)
        .threePointArc((0, -15.5), (12.4, 9.3))
        .threePointArc((10.72, 9.54), (10.48, 7.86))
        .threePointArc((0, -13.1), (-13.1, 0))
        .lineTo(-13.1, 16)
        .close()
        .extrude(11.5)
    )
    for x in (-54, -18, 18, 54):
        body = body.union(bow.translate((x, 0, 0)))
    return body.edges().fillet(0.48)


def jar_bracket():
    ring = cq.Workplane("XY").circle(21.5).circle(18).extrude(13).translate((0, 0, 16))
    plate = wall(18, 45, 19, 5.5, [(0, 6), (0, 39)])
    return plate.edges().fillet(0.55).union(ring.edges().fillet(0.65))


def slim_bottle_clip():
    clip = upright(0, 18.3, 15.6, 2.4, 54, 10)
    lug = (
        cq.Workplane("XZ")
        .polyline([(-26, 0), (6, 0), (6, 2.1), (-3, 2.1), (-8, 4.1), (-14, 8.6), (-26, 8.6)])
        .close()
        .extrude(5, both=True)
    )
    hole = cq.Solid.makeCylinder(2.35, 12, (-20, -6, 5.1), (0, 1, 0))
    return clip.union(lug).cut(hole).edges().fillet(0.52)


def magnetic_holder():
    body = block(56, 17, 13).union(upright(0, 26, 12.6, 3.4, 51, 17))
    for x in (-21, 21):
        socket = cq.Solid.makeCylinder(4.65, 3.4, (x, -8.6, 6.5), (0, 1, 0))
        body = body.cut(socket)
    return body.edges().fillet(0.6)


def write(make):
    name = make.__name__.replace("_", "-")
    model = make()
    assert model.solids().size() == 1 and model.val().isValid(), name
    bounds = model.val().BoundingBox()
    centered = model.translate(
        (90 - (bounds.xmin + bounds.xmax) / 2, 90 - (bounds.ymin + bounds.ymax) / 2, -bounds.zmin)
    )
    path = OUT / (name + ".stl")
    dtype = [("normal", "<f4", (3,)), ("points", "<f4", (3, 3)), ("attr", "<u2")]
    # A finer chord on the jar clip keeps the lip of its long inner bevel
    # smooth in the close-up view without enlarging all six examples.
    linear, angular = (0.009, 0.32) if make is spice_jar_clip else (0.035, 0.38)
    with TemporaryDirectory() as folder:
        raw = Path(folder) / path.name
        if not centered.val().exportStl(
            str(raw), tolerance=linear, angularTolerance=angular, relative=False, parallel=False
        ):
            raise RuntimeError(f"Could not write {path}")
        rows = np.fromfile(raw, dtype=dtype, offset=84)

    # Restore the designed envelope, which tessellation can miss by a few
    # microns, and remove collapsed facets at spherical poles.
    points = rows["points"].astype(np.float64)
    size = np.round([bounds.xlen, bounds.ylen, bounds.zlen], 2)
    low, high = points.min(axis=(0, 1)), points.max(axis=(0, 1))
    start = [90 - size[0] / 2, 90 - size[1] / 2, 0]
    rows["points"] = start + (points - low) * size / (high - low)
    a, b, c = rows["points"].astype(np.float64).transpose(1, 0, 2)
    normals = np.cross(b - a, c - a)
    areas = np.linalg.norm(normals, axis=1)
    keep = areas > 0
    rows = rows[keep]
    rows["normal"] = normals[keep] / areas[keep, None]
    # The importer matches vertices exactly, so every directed edge must
    # have a single opposing edge in the final binary coordinates.
    vertices = rows["points"].reshape(-1, 3)
    _, indices = np.unique(vertices, axis=0, return_inverse=True)
    triangles = indices.reshape(-1, 3)
    edges = set(zip(indices, np.roll(triangles, -1, axis=1).ravel()))
    if len(edges) != len(indices) or any((b, a) not in edges for a, b in edges):
        raise RuntimeError(f"Open or non-manifold mesh in {name}")

    header = f"Layerwork example / {name} / mm".encode().ljust(80, b"\0")
    path.write_bytes(header + len(rows).to_bytes(4, "little") + rows.tobytes())
    print(f"{name}  {size[0]} × {size[1]} × {size[2]} mm")


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    for example in (spice_jar_clip, snap_in_holder, modular_spice_rail, jar_bracket, slim_bottle_clip, magnetic_holder):
        write(example)
