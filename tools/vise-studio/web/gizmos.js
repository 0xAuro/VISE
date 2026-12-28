/**
 * Local-axis translate / rotate / scale gizmo for StudioViewport.
 * Translate (W), rotate (E), scale (R) while orbiting with a selection.
 * A second W, once translate is already active, is left for the viewport wireframe toggle.
 * Ctrl snaps translation and scale to 0.25 and rotation to 15°.
 */

const AXIS = [
  { id: 1, dir: [1, 0, 0], color: [0.9, 0.28, 0.27] },
  { id: 2, dir: [0, 1, 0], color: [0.28, 0.78, 0.42] },
  { id: 3, dir: [0, 0, 1], color: [0.32, 0.52, 0.95] },
];

const SNAP_M = 0.25;
const SNAP_RAD = (15 * Math.PI) / 180;

function sub3(a, b) {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}
function add3(a, b) {
  return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
}
function mul3(a, s) {
  return [a[0] * s, a[1] * s, a[2] * s];
}
function dot3(a, b) {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}
function cross3(a, b) {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}
function len3(a) {
  return Math.hypot(a[0], a[1], a[2]);
}
function norm3(a) {
  const l = len3(a) || 1;
  return [a[0] / l, a[1] / l, a[2] / l];
}

function quatMul(a, b) {
  return [
    a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
    a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
    a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
    a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
  ];
}

function quatNormalize(q) {
  const l = Math.hypot(q[0], q[1], q[2], q[3]) || 1;
  return [q[0] / l, q[1] / l, q[2] / l, q[3] / l];
}

function quatFromAxisAngle(axis, angle) {
  const h = angle * 0.5;
  const s = Math.sin(h);
  const n = norm3(axis);
  return [n[0] * s, n[1] * s, n[2] * s, Math.cos(h)];
}

function quatRotate(q, v) {
  const qx = q[0];
  const qy = q[1];
  const qz = q[2];
  const qw = q[3];
  const tx = 2 * (qy * v[2] - qz * v[1]);
  const ty = 2 * (qz * v[0] - qx * v[2]);
  const tz = 2 * (qx * v[1] - qy * v[0]);
  return [
    v[0] + qw * tx + (qy * tz - qz * ty),
    v[1] + qw * ty + (qz * tx - qx * tz),
    v[2] + qw * tz + (qx * ty - qy * tx),
  ];
}

function quatToEulerXYZ(q) {
  const x = q[0];
  const y = q[1];
  const z = q[2];
  const w = q[3];
  const ex = Math.atan2(2 * (w * x + y * z), 1 - 2 * (x * x + y * y));
  const sinp = 2 * (w * y - z * x);
  const ey = Math.abs(sinp) >= 1 ? Math.sign(sinp) * (Math.PI / 2) : Math.asin(sinp);
  const ez = Math.atan2(2 * (w * z + x * y), 1 - 2 * (y * y + z * z));
  return [ex, ey, ez];
}

function cloneTrs(t) {
  return {
    position: t.position.slice(),
    rotation: t.rotation.slice(),
    euler: (t.euler || quatToEulerXYZ(t.rotation)).slice(),
    scale: t.scale.slice(),
  };
}

function compile(gl, type, src) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(sh);
    gl.deleteShader(sh);
    throw new Error(log || "gizmo shader compile failed");
  }
  return sh;
}

function program(gl, vs, fs) {
  const p = gl.createProgram();
  const a = compile(gl, gl.VERTEX_SHADER, vs);
  const b = compile(gl, gl.FRAGMENT_SHADER, fs);
  gl.attachShader(p, a);
  gl.attachShader(p, b);
  gl.linkProgram(p);
  gl.deleteShader(a);
  gl.deleteShader(b);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    const log = gl.getProgramInfoLog(p);
    gl.deleteProgram(p);
    throw new Error(log || "gizmo program link failed");
  }
  return p;
}

const VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aColor;
layout(location=2) in float aAxis;
uniform mat4 uMVP;
out vec3 vColor;
out float vAxis;
void main() {
  vColor = aColor;
  vAxis = aAxis;
  gl_Position = uMVP * vec4(aPos, 1.0);
}`;

const FS = `#version 300 es
precision highp float;
in vec3 vColor;
in float vAxis;
out vec4 frag;
uniform int uHot;
void main() {
  vec3 c = vColor;
  if (uHot > 0 && int(vAxis + 0.5) == uHot) c = mix(c, vec3(1.0, 0.9, 0.35), 0.72);
  frag = vec4(c, 1.0);
}`;

function pushVert(arr, p, color, axis) {
  arr.push(p[0], p[1], p[2], color[0], color[1], color[2], axis);
}

function pushTri(arr, a, b, c, color, axis) {
  pushVert(arr, a, color, axis);
  pushVert(arr, b, color, axis);
  pushVert(arr, c, color, axis);
}

function cylinder(arr, axis, radius, y0, y1, color, id) {
  const steps = 10;
  const y = axis === 1 ? [0, 1, 0] : axis === 2 ? [0, 0, 1] : [1, 0, 0];
  // Build along +X then we emit directly in axis direction.
  const dir = AXIS[id - 1].dir;
  const tangent = Math.abs(dir[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1];
  const u = norm3(cross3(dir, tangent));
  const v = norm3(cross3(dir, u));
  for (let i = 0; i < steps; i++) {
    const a0 = (i / steps) * Math.PI * 2;
    const a1 = ((i + 1) / steps) * Math.PI * 2;
    const p0 = add3(mul3(u, Math.cos(a0) * radius), mul3(v, Math.sin(a0) * radius));
    const p1 = add3(mul3(u, Math.cos(a1) * radius), mul3(v, Math.sin(a1) * radius));
    const a = add3(p0, mul3(dir, y0));
    const b = add3(p1, mul3(dir, y0));
    const c = add3(p1, mul3(dir, y1));
    const d = add3(p0, mul3(dir, y1));
    pushTri(arr, a, b, c, color, id);
    pushTri(arr, a, c, d, color, id);
  }
  void y;
}

function cone(arr, dir, base, length, radius, color, id) {
  const tangent = Math.abs(dir[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1];
  const u = norm3(cross3(dir, tangent));
  const v = norm3(cross3(dir, u));
  const tip = mul3(dir, base + length);
  const steps = 10;
  for (let i = 0; i < steps; i++) {
    const a0 = (i / steps) * Math.PI * 2;
    const a1 = ((i + 1) / steps) * Math.PI * 2;
    const p0 = add3(mul3(dir, base), add3(mul3(u, Math.cos(a0) * radius), mul3(v, Math.sin(a0) * radius)));
    const p1 = add3(mul3(dir, base), add3(mul3(u, Math.cos(a1) * radius), mul3(v, Math.sin(a1) * radius)));
    pushTri(arr, p0, p1, tip, color, id);
  }
}

function ring(arr, dir, radius, tube, color, id) {
  const tangent = Math.abs(dir[2]) > 0.9 ? [0, 1, 0] : [0, 0, 1];
  const u = norm3(cross3(dir, tangent));
  const v = norm3(cross3(dir, u));
  const steps = 48;
  for (let i = 0; i < steps; i++) {
    const a0 = (i / steps) * Math.PI * 2;
    const a1 = ((i + 1) / steps) * Math.PI * 2;
    const c0 = add3(mul3(u, Math.cos(a0) * radius), mul3(v, Math.sin(a0) * radius));
    const c1 = add3(mul3(u, Math.cos(a1) * radius), mul3(v, Math.sin(a1) * radius));
    const side = norm3(sub3(c1, c0));
    const n0 = norm3(cross3(side, dir));
    const o0a = add3(c0, mul3(n0, tube));
    const o0b = add3(c0, mul3(n0, -tube));
    const o1a = add3(c1, mul3(n0, tube));
    const o1b = add3(c1, mul3(n0, -tube));
    pushTri(arr, o0a, o1a, o1b, color, id);
    pushTri(arr, o0a, o1b, o0b, color, id);
  }
}

function box(arr, center, he, color, id) {
  const [x, y, z] = [he, he, he];
  const c = center;
  const p = [
    [-x, -y, -z], [x, -y, -z], [x, y, -z], [-x, y, -z],
    [-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z],
  ].map((o) => [c[0] + o[0], c[1] + o[1], c[2] + o[2]]);
  const faces = [
    [0, 1, 2, 3], [4, 6, 5, 7], [0, 4, 5, 1],
    [2, 6, 7, 3], [0, 3, 7, 4], [1, 5, 6, 2],
  ];
  for (const f of faces) {
    pushTri(arr, p[f[0]], p[f[1]], p[f[2]], color, id);
    pushTri(arr, p[f[0]], p[f[2]], p[f[3]], color, id);
  }
}

function buildGeometry() {
  const translate = [];
  const rotate = [];
  const scale = [];
  for (const axis of AXIS) {
    cylinder(translate, axis.id, 0.025, 0.08, 0.72, axis.color, axis.id);
    cone(translate, axis.dir, 0.72, 0.22, 0.07, axis.color, axis.id);
    ring(rotate, axis.dir, 0.78, 0.02, axis.color, axis.id);
    cylinder(scale, axis.id, 0.02, 0.08, 0.7, axis.color, axis.id);
    box(scale, mul3(axis.dir, 0.78), 0.055, axis.color, axis.id);
  }
  box(scale, [0, 0, 0], 0.06, [0.85, 0.85, 0.9], 4);
  return {
    translate: new Float32Array(translate),
    rotate: new Float32Array(rotate),
    scale: new Float32Array(scale),
  };
}

function project(vp, p, width, height) {
  const x = vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12];
  const y = vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13];
  const w = vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15];
  if (w <= 1e-5) return null;
  return [((x / w) * 0.5 + 0.5) * width, (1 - ((y / w) * 0.5 + 0.5)) * height];
}

function distPointSeg(px, py, ax, ay, bx, by) {
  const abx = bx - ax;
  const aby = by - ay;
  const l2 = abx * abx + aby * aby || 1;
  let t = ((px - ax) * abx + (py - ay) * aby) / l2;
  t = Math.max(0, Math.min(1, t));
  const x = ax + abx * t;
  const y = ay + aby * t;
  return Math.hypot(px - x, py - y);
}

function axisParam(ro, rd, origin, axis) {
  const b = dot3(rd, axis);
  const w0 = sub3(ro, origin);
  const d = dot3(rd, w0);
  const e = dot3(axis, w0);
  const denom = 1 - b * b;
  if (Math.abs(denom) < 1e-6) return dot3(sub3(ro, origin), axis);
  return (b * d - e) / denom;
}

function rayPlane(ro, rd, origin, normal) {
  const denom = dot3(rd, normal);
  if (Math.abs(denom) < 1e-6) return null;
  const t = dot3(sub3(origin, ro), normal) / denom;
  if (t < 0) return null;
  return add3(ro, mul3(rd, t));
}

function signedAngle(axis, from, to) {
  const c = cross3(from, to);
  return Math.atan2(dot3(axis, c), dot3(from, to));
}

function mat4TRS(t, q, s) {
  const x = q[0];
  const y = q[1];
  const z = q[2];
  const w = q[3];
  const x2 = x + x;
  const y2 = y + y;
  const z2 = z + z;
  const xx = x * x2;
  const xy = x * y2;
  const xz = x * z2;
  const yy = y * y2;
  const yz = y * z2;
  const zz = z * z2;
  const wx = w * x2;
  const wy = w * y2;
  const wz = w * z2;
  const out = new Float32Array(16);
  out[0] = (1 - (yy + zz)) * s[0];
  out[1] = (xy + wz) * s[0];
  out[2] = (xz - wy) * s[0];
  out[4] = (xy - wz) * s[1];
  out[5] = (1 - (xx + zz)) * s[1];
  out[6] = (yz + wx) * s[1];
  out[8] = (xz + wy) * s[2];
  out[9] = (yz - wx) * s[2];
  out[10] = (1 - (xx + yy)) * s[2];
  out[12] = t[0];
  out[13] = t[1];
  out[14] = t[2];
  out[15] = 1;
  return out;
}

function mulMat4(a, b, out) {
  for (let c = 0; c < 4; c++) {
    const b0 = b[c * 4];
    const b1 = b[c * 4 + 1];
    const b2 = b[c * 4 + 2];
    const b3 = b[c * 4 + 3];
    out[c * 4] = a[0] * b0 + a[4] * b1 + a[8] * b2 + a[12] * b3;
    out[c * 4 + 1] = a[1] * b0 + a[5] * b1 + a[9] * b2 + a[13] * b3;
    out[c * 4 + 2] = a[2] * b0 + a[6] * b1 + a[10] * b2 + a[14] * b3;
    out[c * 4 + 3] = a[3] * b0 + a[7] * b1 + a[11] * b2 + a[15] * b3;
  }
  return out;
}

export class TransformGizmo {
  /**
   * @param {object} viewport StudioViewport duck type
   * @param {{onChange?: Function, onCommit?: Function, mode?: string}} [options]
   */
  constructor(viewport, options = {}) {
    if (!viewport || !viewport.canvas || !viewport.getViewProj) {
      throw new Error("TransformGizmo requires a StudioViewport");
    }
    this.viewport = viewport;
    this.onChange = typeof options.onChange === "function" ? options.onChange : null;
    this.onCommit = typeof options.onCommit === "function" ? options.onCommit : null;
    this.mode = options.mode || "translate";
    this.enabled = options.enabled !== false;
    this.hot = 0;
    this._drag = null;
    this._ctrl = false;
    this._alive = true;
    this._mvp = new Float32Array(16);
    this._layer = document.createElement("canvas");
    this._layer.setAttribute("data-vise-gizmo", "1");
    this._layer.style.cssText = "position:fixed;pointer-events:none;z-index:30;";
    document.body.appendChild(this._layer);
    const gl = this._layer.getContext("webgl2", {
      alpha: true,
      antialias: true,
      premultipliedAlpha: false,
      depth: false,
    });
    if (!gl) throw new Error("WebGL2 unavailable for gizmo");
    this.gl = gl;
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    this.prog = program(gl, VS, FS);
    this._uMVP = gl.getUniformLocation(this.prog, "uMVP");
    this._uHot = gl.getUniformLocation(this.prog, "uHot");
    const geo = buildGeometry();
    this._bufs = {
      translate: this._upload(geo.translate),
      rotate: this._upload(geo.rotate),
      scale: this._upload(geo.scale),
    };
    this._onDown = (e) => this._down(e);
    this._onMove = (e) => this._move(e);
    this._onUp = (e) => this._up(e);
    this._onKey = (e) => this._key(e);
    this._onKeyUp = (e) => {
      this._ctrl = e.ctrlKey;
    };
    viewport.canvas.addEventListener("pointerdown", this._onDown, true);
    window.addEventListener("pointermove", this._onMove);
    window.addEventListener("pointerup", this._onUp);
    window.addEventListener("keydown", this._onKey, true);
    window.addEventListener("keyup", this._onKeyUp);
    this._raf = requestAnimationFrame((t) => this._frame(t));
  }

  _upload(data) {
    const gl = this.gl;
    const vao = gl.createVertexArray();
    const buf = gl.createBuffer();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    const stride = 28;
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, stride, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, stride, 12);
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 1, gl.FLOAT, false, stride, 24);
    gl.bindVertexArray(null);
    return { vao, buf, count: data.length / 7 };
  }

  setMode(mode) {
    if (mode !== "translate" && mode !== "rotate" && mode !== "scale") {
      throw new Error(`unknown gizmo mode ${mode}`);
    }
    this.mode = mode;
    this.hot = 0;
  }

  setEnabled(value) {
    this.enabled = !!value;
    if (!this.enabled) this._cancel();
  }

  _typing(e) {
    const t = e.target;
    if (!t || !t.tagName) return false;
    return t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable;
  }

  _key(e) {
    this._ctrl = e.ctrlKey;
    if (!this.enabled || this._typing(e) || e.repeat || e.metaKey || e.altKey) return;
    const vp = this.viewport;
    if (vp.getCameraMode && vp.getCameraMode() === "fly") return;
    if (!vp.selectedId) return;
    if (e.code === "KeyW") {
      if (this.mode === "translate") return;
      this.setMode("translate");
      e.__viseGizmo = 1;
      e.preventDefault();
    } else if (e.code === "KeyE") {
      this.setMode("rotate");
      e.__viseGizmo = 1;
      e.preventDefault();
    } else if (e.code === "KeyR") {
      this.setMode("scale");
      e.__viseGizmo = 1;
      e.preventDefault();
    }
  }

  _size() {
    const frame = this.viewport.getCameraFrame();
    const trs = this.viewport.getTransform(this.viewport.selectedId);
    if (!trs) return 1;
    const dist = Math.max(0.4, len3(sub3(frame.eye, trs.position)));
    return dist * 0.18;
  }

  _axes(trs) {
    return [0, 1, 2].map((i) => {
      const local = [0, 0, 0];
      local[i] = 1;
      return norm3(quatRotate(trs.rotation, local));
    });
  }

  _ray(clientX, clientY) {
    const frame = this.viewport.getCameraFrame();
    const rect = this.viewport.canvas.getBoundingClientRect();
    const x = ((clientX - rect.left) / Math.max(rect.width, 1)) * 2 - 1;
    const y = 1 - ((clientY - rect.top) / Math.max(rect.height, 1)) * 2;
    const tan = Math.tan((frame.fov * Math.PI) / 360);
    const aspect = rect.width / Math.max(rect.height, 1);
    const dir = norm3(
      add3(add3(mul3(frame.right, x * tan * aspect), mul3(frame.up, y * tan)), frame.forward),
    );
    return { origin: frame.eye, dir };
  }

  _hit(clientX, clientY) {
    const id = this.viewport.selectedId;
    if (!this.enabled || id == null) return 0;
    const trs = this.viewport.getTransform(id);
    if (!trs) return 0;
    const rect = this.viewport.canvas.getBoundingClientRect();
    const mx = clientX - rect.left;
    const my = clientY - rect.top;
    const vp = this.viewport.getViewProj();
    const origin = trs.position;
    const axes = this._axes(trs);
    const size = this._size();
    const o = project(vp, origin, rect.width, rect.height);
    if (!o) return 0;
    let best = 0;
    let bestD = 12;
    if (this.mode === "scale" && Math.hypot(mx - o[0], my - o[1]) < 10) {
      best = 4;
      bestD = Math.hypot(mx - o[0], my - o[1]);
    }
    for (let i = 0; i < 3; i++) {
      if (this.mode === "rotate") {
        const tangent = Math.abs(axes[i][2]) > 0.9 ? [0, 1, 0] : [0, 0, 1];
        const u = norm3(cross3(axes[i], tangent));
        const v = norm3(cross3(axes[i], u));
        let prev = null;
        for (let s = 0; s <= 28; s++) {
          const a = (s / 28) * Math.PI * 2;
          const p = add3(origin, add3(mul3(u, Math.cos(a) * size * 0.78), mul3(v, Math.sin(a) * size * 0.78)));
          const sp = project(vp, p, rect.width, rect.height);
          if (prev && sp) {
            const d = distPointSeg(mx, my, prev[0], prev[1], sp[0], sp[1]);
            if (d < bestD) {
              bestD = d;
              best = i + 1;
            }
          }
          prev = sp;
        }
      } else {
        const end = add3(origin, mul3(axes[i], size * (this.mode === "scale" ? 0.78 : 0.94)));
        const se = project(vp, end, rect.width, rect.height);
        if (!se) continue;
        const d = distPointSeg(mx, my, o[0], o[1], se[0], se[1]);
        const limit = this.mode === "scale" ? 11 : 10;
        if (d < limit && d < bestD) {
          bestD = d;
          best = i + 1;
        }
      }
    }
    return best;
  }

  _down(e) {
    if (!this.enabled || e.button !== 0 || e.shiftKey) return;
    const hot = this._hit(e.clientX, e.clientY);
    if (!hot) return;
    const id = this.viewport.selectedId;
    const trs = this.viewport.getTransform(id);
    if (!trs) return;
    e.preventDefault();
    e.stopPropagation();
    this.viewport.suppressPointer?.(true);
    this.hot = hot;
    this._ctrl = e.ctrlKey;
    const ray = this._ray(e.clientX, e.clientY);
    const axes = this._axes(trs);
    const drag = {
      id,
      hot,
      before: cloneTrs(trs),
      axes,
      ray,
      pointer: e.pointerId,
    };
    if (this.mode === "translate") {
      const axis = axes[hot - 1];
      drag.t0 = axisParam(ray.origin, ray.dir, trs.position, axis);
      drag.size = this._size();
    } else if (this.mode === "rotate" && hot <= 3) {
      const axis = axes[hot - 1];
      const hit = rayPlane(ray.origin, ray.dir, trs.position, axis);
      drag.v0 = hit ? norm3(sub3(hit, trs.position)) : null;
      drag.angle = 0;
    } else if (this.mode === "scale") {
      if (hot === 4) {
        drag.t0 = dot3(sub3(ray.origin, trs.position), this.viewport.getCameraFrame().right);
      } else {
        const axis = axes[hot - 1];
        drag.t0 = axisParam(ray.origin, ray.dir, trs.position, axis);
        drag.size = this._size();
      }
    }
    this._drag = drag;
    this.viewport.canvas.setPointerCapture?.(e.pointerId);
  }

  _apply(next) {
    next.rotation = quatNormalize(next.rotation);
    next.euler = quatToEulerXYZ(next.rotation);
    this.viewport.setTransform(this._drag.id, next);
    if (this.onChange) this.onChange(cloneTrs(next));
  }

  _move(e) {
    if (!this._drag) {
      const hot = this._hit(e.clientX, e.clientY);
      if (hot !== this.hot) this.hot = hot;
      return;
    }
    this._ctrl = e.ctrlKey;
    const drag = this._drag;
    const ray = this._ray(e.clientX, e.clientY);
    const start = drag.before;
    const next = cloneTrs(start);
    if (this.mode === "translate" && drag.hot >= 1 && drag.hot <= 3) {
      const axis = drag.axes[drag.hot - 1];
      const t = axisParam(ray.origin, ray.dir, start.position, axis);
      let delta = t - drag.t0;
      const along = dot3(start.position, axis);
      let value = along + delta;
      if (this._ctrl) value = Math.round(value / SNAP_M) * SNAP_M;
      delta = value - along;
      next.position = add3(start.position, mul3(axis, delta));
      this._apply(next);
    } else if (this.mode === "rotate" && drag.v0 && drag.hot <= 3) {
      const axis = drag.axes[drag.hot - 1];
      const hit = rayPlane(ray.origin, ray.dir, start.position, axis);
      if (!hit) return;
      let ang = signedAngle(axis, drag.v0, norm3(sub3(hit, start.position)));
      if (this._ctrl) ang = Math.round(ang / SNAP_RAD) * SNAP_RAD;
      const q = quatFromAxisAngle(axis, ang);
      next.rotation = quatNormalize(quatMul(q, start.rotation));
      this._apply(next);
    } else if (this.mode === "scale") {
      if (drag.hot === 4) {
        const right = this.viewport.getCameraFrame().right;
        const t = dot3(sub3(ray.origin, start.position), right);
        let factor = 1 + (t - drag.t0) * 0.15;
        if (this._ctrl) {
          const snapped = Math.max(SNAP_M, Math.round((start.scale[0] * factor) / SNAP_M) * SNAP_M);
          factor = snapped / (start.scale[0] || 1);
        }
        factor = Math.max(0.05, factor);
        next.scale = start.scale.map((s) => s * factor);
      } else {
        const axis = drag.axes[drag.hot - 1];
        const t = axisParam(ray.origin, ray.dir, start.position, axis);
        const idx = drag.hot - 1;
        let value = start.scale[idx] + (t - drag.t0) / Math.max(drag.size || 1, 0.2);
        if (this._ctrl) value = Math.max(SNAP_M, Math.round(value / SNAP_M) * SNAP_M);
        value = Math.max(0.05, value);
        next.scale = start.scale.slice();
        next.scale[idx] = value;
      }
      this._apply(next);
    }
  }

  _up(e) {
    if (!this._drag) return;
    const drag = this._drag;
    this._drag = null;
    this.viewport.suppressPointer?.(false);
    const after = this.viewport.getTransform(drag.id);
    if (after && this.onCommit) this.onCommit(drag.before, cloneTrs(after));
    if (e) this.hot = this._hit(e.clientX, e.clientY);
  }

  _cancel() {
    if (!this._drag) return;
    const drag = this._drag;
    this.viewport.setTransform(drag.id, drag.before);
    this._drag = null;
    this.viewport.suppressPointer?.(false);
  }

  _placeLayer() {
    const rect = this.viewport.canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.floor(rect.width * dpr));
    const h = Math.max(1, Math.floor(rect.height * dpr));
    this._layer.style.left = `${rect.left}px`;
    this._layer.style.top = `${rect.top}px`;
    this._layer.style.width = `${rect.width}px`;
    this._layer.style.height = `${rect.height}px`;
    if (this._layer.width !== w || this._layer.height !== h) {
      this._layer.width = w;
      this._layer.height = h;
    }
  }

  _frame() {
    if (!this._alive) return;
    this._placeLayer();
    this._draw();
    this._raf = requestAnimationFrame(() => this._frame());
  }

  _draw() {
    const gl = this.gl;
    const w = this._layer.width;
    const h = this._layer.height;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (!this.enabled || this.viewport.selectedId == null) return;
    const trs = this.viewport.getTransform(this.viewport.selectedId);
    if (!trs) return;
    const size = this._size();
    const model = mat4TRS(trs.position, trs.rotation, [size, size, size]);
    const vp = this.viewport.getViewProj();
    mulMat4(vp, model, this._mvp);
    const part = this._bufs[this.mode];
    if (!part) return;
    gl.useProgram(this.prog);
    gl.uniformMatrix4fv(this._uMVP, false, this._mvp);
    gl.uniform1i(this._uHot, this.hot);
    gl.bindVertexArray(part.vao);
    gl.drawArrays(gl.TRIANGLES, 0, part.count);
    gl.bindVertexArray(null);
  }

  dispose() {
    this._alive = false;
    if (this._raf) cancelAnimationFrame(this._raf);
    this._cancel();
    const c = this.viewport.canvas;
    c.removeEventListener("pointerdown", this._onDown, true);
    window.removeEventListener("pointermove", this._onMove);
    window.removeEventListener("pointerup", this._onUp);
    window.removeEventListener("keydown", this._onKey, true);
    window.removeEventListener("keyup", this._onKeyUp);
    const gl = this.gl;
    for (const part of Object.values(this._bufs)) {
      gl.deleteBuffer(part.buf);
      gl.deleteVertexArray(part.vao);
    }
    gl.deleteProgram(this.prog);
    this._layer.remove();
  }
}
