"""Procedural Roblox R15 block ped -> glTF 2.0 binary + PNG atlas.

Standard library only. Writes `roblox_jason.glb` and `roblox_jason_atlas.png`
into `--out` (defaulting to the current directory).
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import zlib
from pathlib import Path

OUT_DIR = Path(".")
W = H = 512

# UV islands (u0, v0, u1, v1), v up, glTF convention.
UV_HEAD = (0.00, 0.50, 0.25, 1.00)
UV_FACE = (0.28, 0.52, 0.62, 0.98)
UV_STUD = (0.66, 0.72, 0.98, 0.98)
UV_TORSO = (0.00, 0.25, 0.33, 0.48)
UV_LEG = (0.34, 0.25, 0.66, 0.48)
UV_ARM = (0.67, 0.25, 1.00, 0.48)
UV_BAND = (0.00, 0.02, 0.40, 0.22)
UV_GOAT = (0.42, 0.02, 0.62, 0.22)

JOINTS = [
    "SKEL_Pelvis",
    "SKEL_Spine3",
    "SKEL_Head",
    "SKEL_L_UpperArm",
    "SKEL_L_Forearm",
    "SKEL_L_Hand",
    "SKEL_R_UpperArm",
    "SKEL_R_Forearm",
    "SKEL_R_Hand",
    "SKEL_L_Thigh",
    "SKEL_L_Calf",
    "SKEL_L_Foot",
    "SKEL_R_Thigh",
    "SKEL_R_Calf",
    "SKEL_R_Foot",
]
PARENT = {
    "SKEL_Pelvis": None,
    "SKEL_Spine3": "SKEL_Pelvis",
    "SKEL_Head": "SKEL_Spine3",
    "SKEL_L_UpperArm": "SKEL_Spine3",
    "SKEL_L_Forearm": "SKEL_L_UpperArm",
    "SKEL_L_Hand": "SKEL_L_Forearm",
    "SKEL_R_UpperArm": "SKEL_Spine3",
    "SKEL_R_Forearm": "SKEL_R_UpperArm",
    "SKEL_R_Hand": "SKEL_R_Forearm",
    "SKEL_L_Thigh": "SKEL_Pelvis",
    "SKEL_L_Calf": "SKEL_L_Thigh",
    "SKEL_L_Foot": "SKEL_L_Calf",
    "SKEL_R_Thigh": "SKEL_Pelvis",
    "SKEL_R_Calf": "SKEL_R_Thigh",
    "SKEL_R_Foot": "SKEL_R_Calf",
}
WORLD = {
    "SKEL_Pelvis": (0.00, 0.90, 0.00),
    "SKEL_Spine3": (0.00, 1.16, 0.00),
    "SKEL_Head": (0.00, 1.48, 0.00),
    "SKEL_L_UpperArm": (0.20, 1.42, 0.00),
    "SKEL_L_Forearm": (0.42, 1.16, -0.02),
    "SKEL_L_Hand": (0.58, 0.96, -0.03),
    "SKEL_R_UpperArm": (-0.20, 1.42, 0.00),
    "SKEL_R_Forearm": (-0.42, 1.16, -0.02),
    "SKEL_R_Hand": (-0.58, 0.96, -0.03),
    "SKEL_L_Thigh": (0.11, 0.88, 0.00),
    "SKEL_L_Calf": (0.12, 0.46, 0.01),
    "SKEL_L_Foot": (0.12, 0.08, -0.02),
    "SKEL_R_Thigh": (-0.11, 0.88, 0.00),
    "SKEL_R_Calf": (-0.12, 0.46, 0.01),
    "SKEL_R_Foot": (-0.12, 0.08, -0.02),
}
JID = {n: i for i, n in enumerate(JOINTS)}


def vadd(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def vsub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def vmul(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def vdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def vcross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def vlen(a):
    return math.sqrt(vdot(a, a))


def vnorm(a):
    L = vlen(a) or 1.0
    return (a[0] / L, a[1] / L, a[2] / L)


class Mesh:
    def __init__(self):
        self.pos = []
        self.nrm = []
        self.uv = []
        self.joints = []
        self.weights = []
        self.idx = []

    def _vert(self, p, n, uv, joints, weights):
        w = list(weights)
        s = sum(w) or 1.0
        w = [x / s for x in w]
        self.pos.append(p)
        self.nrm.append(n)
        self.uv.append(uv)
        self.joints.append(tuple(joints))
        self.weights.append(tuple(w))
        return len(self.pos) - 1

    def tri(self, pts, uvs, joints, weights, interior):
        n = vnorm(vcross(vsub(pts[1], pts[0]), vsub(pts[2], pts[0])))
        c = vmul(vadd(vadd(pts[0], pts[1]), pts[2]), 1.0 / 3.0)
        if vdot(n, vsub(c, interior)) < 0:
            pts = (pts[0], pts[2], pts[1])
            uvs = (uvs[0], uvs[2], uvs[1])
            n = vmul(n, -1.0)
        ids = [self._vert(pts[i], n, uvs[i], joints, weights) for i in range(3)]
        self.idx.extend(ids)

    def fan(self, pts, uvs, joints, weights, interior):
        for i in range(1, len(pts) - 1):
            self.tri(
                (pts[0], pts[i], pts[i + 1]),
                (uvs[0], uvs[i], uvs[i + 1]),
                joints,
                weights,
                interior,
            )


def lerp_uv(rect, s, t):
    u0, v0, u1, v1 = rect
    return (u0 + (u1 - u0) * s, v0 + (v1 - v0) * t)


def weight_for(p, bone, parent_end, child_end, blend):
    """blend is (other_bone, t_cut, self_w) or None. t=0 at parent_end."""
    j = JID[bone]
    if not blend or parent_end is None:
        return (j, 0, 0, 0), (1.0, 0.0, 0.0, 0.0)
    other, t_cut, self_w = blend
    ab = vsub(child_end, parent_end)
    L2 = vdot(ab, ab) or 1.0
    t = vdot(vsub(p, parent_end), ab) / L2
    if t < t_cut:
        return (j, JID[other], 0, 0), (self_w, 1.0 - self_w, 0.0, 0.0)
    return (j, 0, 0, 0), (1.0, 0.0, 0.0, 0.0)


def add_chamfer_box(mesh, center, half, bevel, uv, interior, bone, seg=None, blend=None):
    hx, hy, hz = half
    b = min(bevel, hx * 0.45, hy * 0.45, hz * 0.45)
    faces = {"x": [], "y": [], "z": []}
    corners = []
    for sx in (-1.0, 1.0):
        for sy in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                cpts = [
                    (sx * (hx - b), sy * hy, sz * hz),
                    (sx * hx, sy * (hy - b), sz * hz),
                    (sx * hx, sy * hy, sz * (hz - b)),
                ]
                world = [vadd(center, p) for p in cpts]
                corners.append(world)
                # p0 lies on Y and Z extremes, p1 on X and Z, p2 on X and Y.
                faces["y"].append(world[0])
                faces["z"].append(world[0])
                faces["x"].append(world[1])
                faces["z"].append(world[1])
                faces["x"].append(world[2])
                faces["y"].append(world[2])

    def sort_face(pts, axis):
        axes = {"x": (1, 2), "y": (0, 2), "z": (0, 1)}[axis]
        i0, i1 = axes
        mid = (
            sum(p[0] for p in pts) / len(pts),
            sum(p[1] for p in pts) / len(pts),
            sum(p[2] for p in pts) / len(pts),
        )
        pts = sorted(pts, key=lambda p: math.atan2(p[i1] - mid[i1], p[i0] - mid[i0]))
        return pts, mid

    pe = ce = None
    if seg:
        pe, ce = seg
    for axis, pts in faces.items():
        ordered, mid = sort_face(pts, axis)
        # Drop duplicate positions from the shared-edge inserts.
        clean = []
        for p in ordered:
            if not clean or vlen(vsub(p, clean[-1])) > 1e-6:
                clean.append(p)
        if len(clean) >= 2 and vlen(vsub(clean[0], clean[-1])) < 1e-6:
            clean = clean[:-1]
        uvs = []
        span = {"x": (hy * 2, hz * 2), "y": (hx * 2, hz * 2), "z": (hx * 2, hy * 2)}[axis]
        ax = {"x": (1, 2), "y": (0, 2), "z": (0, 1)}[axis]
        for p in clean:
            s = (p[ax[0]] - (mid[ax[0]] - span[0] * 0.5)) / span[0]
            t = (p[ax[1]] - (mid[ax[1]] - span[1] * 0.5)) / span[1]
            uvs.append(lerp_uv(uv, min(1, max(0, s)), min(1, max(0, t))))
        j, w = weight_for(mid, bone, pe, ce, blend)
        if len(clean) >= 3:
            mesh.fan(clean, uvs, j, w, interior)
    for world in corners:
        uvs = [lerp_uv(uv, 0.5, 0.5) for _ in world]
        j, w = weight_for(world[0], bone, pe, ce, blend)
        mesh.tri(tuple(world), tuple(uvs), j, w, interior)


def add_segment(mesh, a, b, width, depth, bevel, uv, bone, blend=None, extra=0.012):
    d = vsub(b, a)
    length = vlen(d) or 1.0
    y = vnorm(d)
    helper = (0.0, 0.0, -1.0) if abs(y[1]) > 0.85 else (0.0, 1.0, 0.0)
    x = vnorm(vcross(helper, y))
    z = vnorm(vcross(x, y))
    center = vmul(vadd(a, b), 0.5)
    half = (width * 0.5, length * 0.5 + extra, depth * 0.5)

    def xform(p):
        return vadd(center, vadd(vadd(vmul(x, p[0]), vmul(y, p[1])), vmul(z, p[2])))

    # Build in local space then the chamfer helper expects world center + axis-aligned
    # half extents. Limbs are rotated, so emit the chamfer topology here with xform.
    hx, hy, hz = half
    bv = min(bevel, hx * 0.45, hy * 0.45, hz * 0.45)
    faces = {"x": [], "y": [], "z": []}
    corners = []
    for sx in (-1.0, 1.0):
        for sy in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                local = [
                    (sx * (hx - bv), sy * hy, sz * hz),
                    (sx * hx, sy * (hy - bv), sz * hz),
                    (sx * hx, sy * hy, sz * (hz - bv)),
                ]
                world = [xform(p) for p in local]
                corners.append(world)
                faces["y"].append(world[0])
                faces["z"].append(world[0])
                faces["x"].append(world[1])
                faces["z"].append(world[1])
                faces["x"].append(world[2])
                faces["y"].append(world[2])

    def sort_face(pts, axis_vec_u, axis_vec_v):
        mid = (
            sum(p[0] for p in pts) / len(pts),
            sum(p[1] for p in pts) / len(pts),
            sum(p[2] for p in pts) / len(pts),
        )
        def ang(p):
            d = vsub(p, mid)
            return math.atan2(vdot(d, axis_vec_v), vdot(d, axis_vec_u))
        pts = sorted(pts, key=ang)
        clean = []
        for p in pts:
            if not clean or vlen(vsub(p, clean[-1])) > 1e-6:
                clean.append(p)
        if len(clean) >= 2 and vlen(vsub(clean[0], clean[-1])) < 1e-6:
            clean = clean[:-1]
        return clean, mid

    face_axes = {
        "x": (y, z),
        "y": (x, z),
        "z": (x, y),
    }
    for axis, pts in faces.items():
        u_ax, v_ax = face_axes[axis]
        clean, mid = sort_face(pts, u_ax, v_ax)
        span_u = width if axis != "x" else length
        span_v = depth if axis != "z" else (length if axis == "x" else width)
        # Stable UV: project onto the face axes, normalize by half extents.
        half_u = {"x": hy, "y": hx, "z": hx}[axis]
        half_v = {"x": hz, "y": hz, "z": hy}[axis]
        uvs = []
        for p in clean:
            dpt = vsub(p, mid)
            s = 0.5 + vdot(dpt, u_ax) / (2 * half_u)
            t = 0.5 + vdot(dpt, v_ax) / (2 * half_v)
            uvs.append(lerp_uv(uv, min(1, max(0, s)), min(1, max(0, t))))
        jts, wts = weight_for(mid, bone, a, b, blend)
        if len(clean) >= 3:
            mesh.fan(clean, uvs, jts, wts, center)
    for world in corners:
        uvs = tuple(lerp_uv(uv, 0.5, 0.5) for _ in world)
        jts, wts = weight_for(world[0], bone, a, b, blend)
        mesh.tri(tuple(world), uvs, jts, wts, center)
    return center


def add_cylinder(mesh, base, radius, height, bevel, segs, side_uv, face_uv, cap_uv, bone):
    """Y-axis cylinder. base is the bottom center. Front (-Z) gets face_uv across the arc."""
    j = JID[bone]
    jts = (j, 0, 0, 0)
    wts = (1.0, 0.0, 0.0, 0.0)
    bv = min(bevel, radius * 0.4, height * 0.25)
    y0 = base[1]
    rings_y = [y0, y0 + bv, y0 + height - bv, y0 + height]
    rings_r = [radius - bv, radius, radius, radius - bv]
    angles = [2 * math.pi * i / segs for i in range(segs)]

    def ring_pts(yi, r):
        return [(base[0] + math.cos(a) * r, yi, base[2] + math.sin(a) * r) for a in angles]

    rings = [ring_pts(yi, r) for yi, r in zip(rings_y, rings_r)]
    interior = (base[0], y0 + height * 0.5, base[2])

    def face_span(a0, a1):
        # Front arc centered on -Z (angle = -pi/2).
        mid = (a0 + a1) * 0.5
        # unwrap so front is 0
        def wrap(a):
            return (a + math.pi / 2 + math.pi) % (2 * math.pi) - math.pi
        return wrap(mid)

    front_limit = 0.55  # radians off -Z that still count as the face

    for k in range(3):
        for i in range(segs):
            i2 = (i + 1) % segs
            a0, a1 = angles[i], angles[i2]
            mid_a = (a0 + a1) * 0.5
            oz = math.sin(mid_a)
            use_face = oz < -0.55 and k == 1
            rect = face_uv if use_face else side_uv
            if use_face:
                # Continuous u across ±front_limit.
                def u_of(a):
                    w = ((a + math.pi / 2 + math.pi) % (2 * math.pi)) - math.pi
                    return min(1, max(0, (w + front_limit) / (2 * front_limit)))
                t0 = (rings_y[k] - y0) / height
                t1 = (rings_y[k + 1] - y0) / height
                uvs = [
                    lerp_uv(rect, u_of(a0), t0),
                    lerp_uv(rect, u_of(a1), t0),
                    lerp_uv(rect, u_of(a1), t1),
                    lerp_uv(rect, u_of(a0), t1),
                ]
            else:
                s0 = i / segs
                s1 = (i + 1) / segs
                t0 = k / 3
                t1 = (k + 1) / 3
                uvs = [
                    lerp_uv(rect, s0, t0),
                    lerp_uv(rect, s1, t0),
                    lerp_uv(rect, s1, t1),
                    lerp_uv(rect, s0, t1),
                ]
            quad = [rings[k][i], rings[k][i2], rings[k + 1][i2], rings[k + 1][i]]
            mesh.tri((quad[0], quad[1], quad[2]), (uvs[0], uvs[1], uvs[2]), jts, wts, interior)
            mesh.tri((quad[0], quad[2], quad[3]), (uvs[0], uvs[2], uvs[3]), jts, wts, interior)

    def cap(ring, y_cap, top):
        center = (base[0], y_cap, base[2])
        pts = [center]
        uvs = [lerp_uv(cap_uv, 0.5, 0.5)]
        order = range(segs) if top else range(segs - 1, -1, -1)
        # Rebuild as a fan in CCW-from-outside order; tri() flips via interior.
        ring_pts = rings[0] if not top else rings[-1]
        seq = list(ring_pts)
        if not top:
            seq = list(reversed(seq))
        for i, p in enumerate(seq + [seq[0]]):
            ang = math.atan2(p[2] - base[2], p[0] - base[0])
            u = 0.5 + 0.42 * math.cos(ang)
            v = 0.5 + 0.42 * math.sin(ang)
            if i == 0:
                pts.append(p)
                uvs.append(lerp_uv(cap_uv, u, v))
            else:
                pts.append(p)
                uvs.append(lerp_uv(cap_uv, u, v))
        mesh.fan(pts, uvs, jts, wts, interior)

    cap(rings[0], y0, top=False)
    cap(rings[-1], y0 + height, top=True)


def add_bandana(mesh):
    """Partial torus of boxes around the forehead, open at the back (+Z)."""
    jts = (JID["SKEL_Head"], 0, 0, 0)
    wts = (1.0, 0.0, 0.0, 0.0)
    cy = 1.70
    radius = 0.185
    segs = 10
    # Angles around Y. -Z is -pi/2. Cover the front 200 degrees.
    a0 = -math.pi / 2 - math.radians(100)
    a1 = -math.pi / 2 + math.radians(100)
    for i in range(segs):
        t0 = a0 + (a1 - a0) * i / segs
        t1 = a0 + (a1 - a0) * (i + 1) / segs
        tm = (t0 + t1) * 0.5
        p0 = (math.cos(t0) * radius, cy, math.sin(t0) * radius)
        p1 = (math.cos(t1) * radius, cy, math.sin(t1) * radius)
        inward = vnorm((math.cos(tm), 0.0, math.sin(tm)))
        center = (math.cos(tm) * radius, cy, math.sin(tm) * radius)
        # Box along the arc, thin radially, short vertically.
        tangent = vnorm(vsub(p1, p0))
        up = (0.0, 1.0, 0.0)
        radial = inward
        hx, hy, hz = 0.012, 0.028, vlen(vsub(p1, p0)) * 0.55
        # local: x radial, y up, z tangent
        def xf(p):
            return vadd(
                center,
                vadd(vadd(vmul(radial, p[0]), vmul(up, p[1])), vmul(tangent, p[2])),
            )
        # 6 quads of a thin box, flat, no chamfer (the band is already thin).
        faces = []
        # Build 8 corners.
        corners = []
        for sx in (-1.0, 1.0):
            for sy in (-1.0, 1.0):
                for sz in (-1.0, 1.0):
                    corners.append(xf((sx * hx, sy * hy, sz * hz)))
        # corner index bit: sx=bit0, sy=bit1, sz=bit2 but we nested sx,sy,sz with sz fastest? 
        # loop order sx, sy, sz -> index = ((sx+1)/2)*4 + ((sy+1)/2)*2 + (sz+1)/2
        def cid(sx, sy, sz):
            return (0 if sx < 0 else 4) + (0 if sy < 0 else 2) + (0 if sz < 0 else 1)
        quads = [
            (cid(1, -1, -1), cid(1, -1, 1), cid(1, 1, 1), cid(1, 1, -1)),
            (cid(-1, -1, 1), cid(-1, -1, -1), cid(-1, 1, -1), cid(-1, 1, 1)),
            (cid(-1, 1, -1), cid(1, 1, -1), cid(1, 1, 1), cid(-1, 1, 1)),
            (cid(-1, -1, 1), cid(1, -1, 1), cid(1, -1, -1), cid(-1, -1, -1)),
            (cid(-1, -1, 1), cid(-1, 1, 1), cid(1, 1, 1), cid(1, -1, 1)),
            (cid(1, -1, -1), cid(1, 1, -1), cid(-1, 1, -1), cid(-1, -1, -1)),
        ]
        s0 = i / segs
        s1 = (i + 1) / segs
        for q in quads:
            pts = [corners[k] for k in q]
            uvs = [
                lerp_uv(UV_BAND, s0, 0.15),
                lerp_uv(UV_BAND, s1, 0.15),
                lerp_uv(UV_BAND, s1, 0.85),
                lerp_uv(UV_BAND, s0, 0.85),
            ]
            mesh.tri((pts[0], pts[1], pts[2]), (uvs[0], uvs[1], uvs[2]), jts, wts, (0, cy, 0))
            mesh.tri((pts[0], pts[2], pts[3]), (uvs[0], uvs[2], uvs[3]), jts, wts, (0, cy, 0))


def build_meshes():
    body = Mesh()
    # Torso blocks, axis aligned.
    add_chamfer_box(
        body, (0, 1.00, 0), (0.22, 0.13, 0.11), 0.008, UV_TORSO,
        (0, 1.00, 0), "SKEL_Pelvis",
    )
    add_chamfer_box(
        body, (0, 1.29, 0), (0.25, 0.19, 0.13), 0.009, UV_TORSO,
        (0, 1.29, 0), "SKEL_Spine3",
    )
    # Legs.
    for side, thigh, calf, foot in (
        ("L", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot"),
        ("R", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot"),
    ):
        add_segment(
            body, WORLD[thigh], WORLD[calf], 0.17, 0.17, 0.008, UV_LEG, thigh,
            blend=("SKEL_Pelvis", 0.16, 0.78),
        )
        add_segment(body, WORLD[calf], WORLD[foot], 0.15, 0.15, 0.007, UV_LEG, calf)
        # Foot: ankle to a sole point on the ground, toes toward -Z.
        ankle = WORLD[foot]
        toe = (ankle[0], 0.045, ankle[2] - 0.10)
        add_segment(body, (ankle[0], 0.045, ankle[2] + 0.04), toe, 0.15, 0.09, 0.006, UV_LEG, foot, extra=0.0)
    # Arms.
    for upper, fore, hand, spine_blend in (
        ("SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_Spine3"),
        ("SKEL_R_UpperArm", "SKEL_R_Forearm", "SKEL_R_Hand", "SKEL_Spine3"),
    ):
        add_segment(
            body, WORLD[upper], WORLD[fore], 0.15, 0.15, 0.008, UV_ARM, upper,
            blend=(spine_blend, 0.18, 0.72),
        )
        add_segment(body, WORLD[fore], WORLD[hand], 0.13, 0.13, 0.007, UV_ARM, fore)
        # Hand brick continues past the wrist along the same direction.
        d = vnorm(vsub(WORLD[hand], WORLD[fore]))
        tip = vadd(WORLD[hand], vmul(d, 0.10))
        add_segment(body, WORLD[hand], tip, 0.12, 0.10, 0.005, UV_ARM, hand, extra=0.0)

    head_base = (0.0, 1.48, 0.0)
    add_cylinder(body, head_base, 0.16, 0.32, 0.012, 20, UV_HEAD, UV_FACE, UV_STUD, "SKEL_Head")
    add_cylinder(body, (0.0, 1.785, 0.0), 0.045, 0.05, 0.008, 12, UV_STUD, UV_STUD, UV_STUD, "SKEL_Head")

    band = Mesh()
    add_bandana(band)

    goat = Mesh()
    # Chin brick just in front of the cylinder, under the smile.
    add_chamfer_box(
        goat, (0.0, 1.56, -0.165), (0.035, 0.04, 0.012), 0.004, UV_GOAT,
        (0.0, 1.56, -0.1), "SKEL_Head",
    )
    return body, band, goat


# --- atlas -----------------------------------------------------------------

def _set(buf, x, y, rgb):
    if 0 <= x < W and 0 <= y < H:
        i = (y * W + x) * 3
        buf[i:i + 3] = bytes(rgb)


def _fill_uv(buf, rect, rgb):
    u0, v0, u1, v1 = rect
    x0 = int(u0 * W)
    x1 = int(u1 * W)
    # v up -> y down
    y0 = int((1 - v1) * H)
    y1 = int((1 - v0) * H)
    for y in range(y0, y1):
        for x in range(x0, x1):
            _set(buf, x, y, rgb)


def _disc(buf, cx, cy, rx, ry, rgb):
    for y in range(int(cy - ry) - 1, int(cy + ry) + 2):
        for x in range(int(cx - rx) - 1, int(cx + rx) + 2):
            if ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1.0:
                _set(buf, x, y, rgb)


def _studs(buf, rect, base, dark):
    u0, v0, u1, v1 = rect
    x0, x1 = int(u0 * W) + 8, int(u1 * W) - 8
    y0, y1 = int((1 - v1) * H) + 8, int((1 - v0) * H) - 8
    if x1 <= x0 or y1 <= y0:
        return
    step = 28
    for y in range(y0 + 10, y1, step):
        for x in range(x0 + 10, x1, step):
            _disc(buf, x, y, 6.5, 6.5, dark)
            _disc(buf, x, y - 1, 3.2, 3.2, tuple(min(255, c + 30) for c in base))


def _smile(buf):
    u0, v0, u1, v1 = UV_FACE
    x0, x1 = int(u0 * W), int(u1 * W)
    y0, y1 = int((1 - v1) * H), int((1 - v0) * H)
    cw, ch = x1 - x0, y1 - y0
    # Eyes: classic vertical ovals in the upper half.
    for ex, sx in ((0.36, 1), (0.64, 1)):
        _disc(buf, x0 + ex * cw, y0 + 0.38 * ch, 0.055 * cw, 0.09 * ch, (20, 20, 20))
    # Smile arc.
    for i in range(140):
        t = i / 139
        ang = math.pi * (0.15 + 0.70 * t)
        cx = x0 + cw * 0.50 + math.cos(ang) * cw * 0.20
        cy = y0 + ch * 0.58 + math.sin(ang) * ch * 0.12
        _disc(buf, cx, cy, 3.2, 3.2, (20, 20, 20))


def make_atlas():
    buf = bytearray(W * H * 3)
    for i in range(0, len(buf), 3):
        buf[i:i + 3] = b"\x1a\x1a\x1a"
    _fill_uv(buf, UV_HEAD, (245, 217, 10))
    _fill_uv(buf, UV_FACE, (255, 226, 40))
    _fill_uv(buf, UV_STUD, (250, 210, 20))
    _fill_uv(buf, UV_TORSO, (51, 95, 255))
    _fill_uv(buf, UV_LEG, (46, 125, 50))
    _fill_uv(buf, UV_ARM, (245, 196, 0))
    _fill_uv(buf, UV_BAND, (198, 40, 40))
    _fill_uv(buf, UV_GOAT, (42, 33, 28))
    _studs(buf, UV_HEAD, (245, 217, 10), (214, 176, 8))
    _studs(buf, UV_TORSO, (51, 95, 255), (28, 58, 190))
    _studs(buf, UV_LEG, (46, 125, 50), (24, 86, 32))
    _studs(buf, UV_ARM, (245, 196, 0), (196, 146, 0))
    # Crown stud ring.
    u0, v0, u1, v1 = UV_STUD
    cx = (u0 + u1) * 0.5 * W
    cy = (1 - (v0 + v1) * 0.5) * H
    _disc(buf, cx, cy, 58, 48, (230, 180, 10))
    _disc(buf, cx, cy - 4, 36, 30, (255, 236, 80))
    _disc(buf, cx, cy, 16, 13, (190, 140, 8))
    # Bandana fold.
    _fill_uv(buf, (0.02, 0.10, 0.38, 0.14), (150, 24, 28))
    _smile(buf)
    return bytes(buf)


def write_png(path, rgb):
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)
    raw = bytearray()
    for y in range(H):
        raw.append(0)
        raw += rgb[y * W * 3:(y + 1) * W * 3]
    ihdr = struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")
    path.write_bytes(png)


# --- glb -------------------------------------------------------------------

def pack_mesh(mesh):
    pos = b"".join(struct.pack("<3f", *p) for p in mesh.pos)
    nrm = b"".join(struct.pack("<3f", *n) for n in mesh.nrm)
    uv = b"".join(struct.pack("<2f", *t) for t in mesh.uv)
    joints = b"".join(struct.pack("<4H", *j) for j in mesh.joints)
    weights = b"".join(struct.pack("<4f", *w) for w in mesh.weights)
    idx = b"".join(struct.pack("<H", i) for i in mesh.idx)
    xs = [p[0] for p in mesh.pos]
    ys = [p[1] for p in mesh.pos]
    zs = [p[2] for p in mesh.pos]
    pmin = [min(xs), min(ys), min(zs)]
    pmax = [max(xs), max(ys), max(zs)]
    return {
        "pos": pos, "nrm": nrm, "uv": uv, "joints": joints, "weights": weights, "idx": idx,
        "count": len(mesh.pos), "icount": len(mesh.idx), "pmin": pmin, "pmax": pmax,
    }


def align(buf, n=4):
    return buf + b"\x00" * ((n - len(buf) % n) % n)


def build_glb(meshes, png):
    packed = [pack_mesh(m) for m in meshes]
    # Inverse bind, column-major, translation only.
    ibm = b""
    for name in JOINTS:
        tx, ty, tz = WORLD[name]
        ibm += struct.pack(
            "<16f",
            1, 0, 0, 0,
            0, 1, 0, 0,
            0, 0, 1, 0,
            -tx, -ty, -tz, 1,
        )
    blob = b""
    views = []

    def push(data, target=None):
        nonlocal blob
        blob = align(blob)
        off = len(blob)
        blob += data
        view = {"buffer": 0, "byteOffset": off, "byteLength": len(data)}
        if target:
            view["target"] = target
        views.append(view)
        return len(views) - 1

    accessors = []
    prims_per_mesh = []
    for pack in packed:
        v_pos = push(pack["pos"], 34962)
        v_nrm = push(pack["nrm"], 34962)
        v_uv = push(pack["uv"], 34962)
        v_j = push(pack["joints"], 34962)
        v_w = push(pack["weights"], 34962)
        v_i = push(pack["idx"], 34963)
        base = len(accessors)
        accessors += [
            {"bufferView": v_pos, "componentType": 5126, "count": pack["count"], "type": "VEC3",
             "min": pack["pmin"], "max": pack["pmax"]},
            {"bufferView": v_nrm, "componentType": 5126, "count": pack["count"], "type": "VEC3"},
            {"bufferView": v_uv, "componentType": 5126, "count": pack["count"], "type": "VEC2"},
            {"bufferView": v_j, "componentType": 5123, "count": pack["count"], "type": "VEC4"},
            {"bufferView": v_w, "componentType": 5126, "count": pack["count"], "type": "VEC4"},
            {"bufferView": v_i, "componentType": 5123, "count": pack["icount"], "type": "SCALAR"},
        ]
        prims_per_mesh.append({
            "attributes": {
                "POSITION": base, "NORMAL": base + 1, "TEXCOORD_0": base + 2,
                "JOINTS_0": base + 3, "WEIGHTS_0": base + 4,
            },
            "indices": base + 5,
            "material": 0,
        })
    v_ibm = push(ibm)
    accessors.append({
        "bufferView": v_ibm, "componentType": 5126, "count": 15, "type": "MAT4",
    })
    ibm_acc = len(accessors) - 1
    blob = align(blob)
    v_png = push(png)
    # Image bufferView must not include the trailing pad as part of the png,
    # but the BIN chunk itself is padded.
    bin_chunk = align(blob)

    nodes = []
    children = {n: [] for n in JOINTS}
    for name in JOINTS:
        p = PARENT[name]
        if p:
            children[p].append(JID[name])
    for name in JOINTS:
        node = {"name": name}
        parent = PARENT[name]
        wx, wy, wz = WORLD[name]
        if parent:
            px, py, pz = WORLD[parent]
            node["translation"] = [wx - px, wy - py, wz - pz]
        else:
            node["translation"] = [wx, wy, wz]
        if children[name]:
            node["children"] = children[name]
        nodes.append(node)
    # Mesh nodes.
    mesh_names = ["MESH_RobloxBody", "OPTIONAL_Bandana", "OPTIONAL_Goatee"]
    mesh_nodes = []
    for i, nm in enumerate(mesh_names):
        nodes.append({"name": nm, "mesh": i, "skin": 0})
        mesh_nodes.append(len(nodes) - 1)

    gltf = {
        "asset": {"version": "2.0", "generator": "generate_roblox_glb.py"},
        "scene": 0,
        "scenes": [{"nodes": [JID["SKEL_Pelvis"], *mesh_nodes]}],
        "nodes": nodes,
        "skins": [{
            "name": "RobloxR15",
            "skeleton": JID["SKEL_Pelvis"],
            "joints": list(range(15)),
            "inverseBindMatrices": ibm_acc,
        }],
        "meshes": [
            {"name": mesh_names[i], "primitives": [prims_per_mesh[i]]}
            for i in range(3)
        ],
        "materials": [{
            "name": "roblox_plastic",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 0},
                "metallicFactor": 0.0,
                "roughnessFactor": 0.82,
            },
            "doubleSided": False,
        }],
        "textures": [{"sampler": 0, "source": 0}],
        "samplers": [{"magFilter": 9729, "minFilter": 9729, "wrapS": 33071, "wrapT": 33071}],
        "images": [{"bufferView": v_png, "mimeType": "image/png"}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": len(bin_chunk)}],
    }
    js = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    js += b" " * ((4 - len(js) % 4) % 4)
    out = bytearray()
    out += struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(js) + 8 + len(bin_chunk))
    out += struct.pack("<I4s", len(js), b"JSON")
    out += js
    out += struct.pack("<I4s", len(bin_chunk), b"BIN\x00")
    out += bin_chunk
    return bytes(out), packed


def validate(glb, png, packed):
    assert glb[:4] == b"glTF"
    assert struct.unpack_from("<I", glb, 4)[0] == 2
    length = struct.unpack_from("<I", glb, 8)[0]
    assert length == len(glb) and length > 0
    o = 12
    jlen, jtyp = struct.unpack_from("<I4s", glb, o)
    assert jtyp == b"JSON"
    doc = json.loads(glb[o + 8:o + 8 + jlen].decode("utf-8").rstrip())
    assert doc["asset"]["version"] == "2.0"
    assert len(doc["skins"][0]["joints"]) == 15
    assert png[:8] == b"\x89PNG\r\n\x1a\n" and len(png) > 32
    verts = sum(p["count"] for p in packed)
    tris = sum(p["icount"] // 3 for p in packed)
    # Feet actually touch y=0 (sole of the foot brick).
    assert packed[0]["pmin"][1] < 0.02
    assert packed[0]["pmax"][1] > 1.80
    return verts, tris


def generate(out_dir: Path) -> tuple[Path, Path]:
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    body, band, goat = build_meshes()
    png = make_atlas()
    png_path = out / "roblox_jason_atlas.png"
    glb_path = out / "roblox_jason.glb"
    write_png(png_path, png)
    glb, packed = build_glb((body, band, goat), png_path.read_bytes())
    glb_path.write_bytes(glb)
    validate(glb, png_path.read_bytes(), packed)
    return glb_path, png_path


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default=".", help="Output directory for roblox_jason.glb and roblox_jason_atlas.png")
    args = ap.parse_args()
    glb_path, png_path = generate(Path(args.out))
    body, band, goat = build_meshes()
    _, packed = build_glb((body, band, goat), png_path.read_bytes())
    verts, tris = validate(glb_path.read_bytes(), png_path.read_bytes(), packed)
    print(f"glb {glb_path} ({glb_path.stat().st_size} bytes)")
    print(f"png {png_path} ({png_path.stat().st_size} bytes)")
    print(f"vertices {verts}, triangles {tris}, bones {len(JOINTS)}")
    print(f"bounds y {packed[0]['pmin'][1]:.3f} .. {packed[0]['pmax'][1]:.3f}")


if __name__ == "__main__":
    main()
