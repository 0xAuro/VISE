/**
 * VISE Studio viewport — WebGL2, Z-up, right-handed, meters.
 * VMESH1 layout matches vise-studio-api mesh.rs (little-endian, no trailing bytes).
 *
 * magic 6s "VMESH1" | version u16=1 | flags u32 (bit0 normals, bit1 uvs, bit2 skin)
 * lod u32 | name u16+utf8 | material u16+utf8 | vertex_count u32
 * positions f32x3 | normals? | uvs f32x2? | joints u16x4? | weights f32x4?
 * index_count u32 | indices u32 | aabb_min f32x3 | aabb_max f32x3
 */

const FLAG_NORMALS = 1;
const FLAG_UVS = 2;
const FLAG_SKIN = 4;
const MAGIC = [0x56, 0x4d, 0x45, 0x53, 0x48, 0x31]; // VMESH1

export class VmeshError extends Error {
  constructor(message, offset = 0) {
    super(message);
    this.name = "VmeshError";
    this.offset = offset;
  }
}

class Reader {
  constructor(buffer) {
    this.view = new DataView(buffer);
    this.bytes = new Uint8Array(buffer);
    this.offset = 0;
  }
  remaining() {
    return this.view.byteLength - this.offset;
  }
  take(n) {
    const end = this.offset + n;
    if (n < 0 || end > this.view.byteLength) {
      throw new VmeshError(
        `need ${n} bytes at ${this.offset}, have ${this.remaining()}`,
        this.offset,
      );
    }
    const start = this.offset;
    this.offset = end;
    return start;
  }
  u16() {
    const o = this.take(2);
    return this.view.getUint16(o, true);
  }
  u32() {
    const o = this.take(4);
    return this.view.getUint32(o, true);
  }
  f32() {
    const o = this.take(4);
    return this.view.getFloat32(o, true);
  }
  f32s(count) {
    const o = this.take(count * 4);
    const out = new Float32Array(count);
    for (let i = 0; i < count; i++) out[i] = this.view.getFloat32(o + i * 4, true);
    return out;
  }
  str() {
    const start = this.offset;
    const len = this.u16();
    const o = this.take(len);
    const raw = this.bytes.subarray(o, o + len);
    const text = new TextDecoder("utf-8", { fatal: true });
    try {
      return text.decode(raw);
    } catch {
      throw new VmeshError("string is not utf-8", start);
    }
  }
}

/** @param {ArrayBuffer} arrayBuffer */
export function parseVmesh1(arrayBuffer) {
  if (!(arrayBuffer instanceof ArrayBuffer)) {
    if (ArrayBuffer.isView(arrayBuffer)) {
      arrayBuffer = arrayBuffer.buffer.slice(
        arrayBuffer.byteOffset,
        arrayBuffer.byteOffset + arrayBuffer.byteLength,
      );
    } else {
      throw new VmeshError("parseVmesh1 expected an ArrayBuffer");
    }
  }
  const r = new Reader(arrayBuffer);
  const magicAt = r.take(6);
  for (let i = 0; i < 6; i++) {
    if (r.bytes[magicAt + i] !== MAGIC[i]) {
      throw new VmeshError("VMESH1 magic mismatch", 0);
    }
  }
  const version = r.u16();
  if (version !== 1) throw new VmeshError(`unsupported VMESH1 version ${version}`, 6);
  const flags = r.u32();
  if (flags & ~(FLAG_NORMALS | FLAG_UVS | FLAG_SKIN)) {
    throw new VmeshError(`unknown VMESH1 flags 0x${flags.toString(16)}`, r.offset - 4);
  }
  const lod = r.u32();
  const name = r.str();
  const material = r.str();
  const vertexCount = r.u32();
  const positions = r.f32s(vertexCount * 3);
  const normals = flags & FLAG_NORMALS ? r.f32s(vertexCount * 3) : new Float32Array(0);
  const uvs = flags & FLAG_UVS ? r.f32s(vertexCount * 2) : new Float32Array(0);
  let joints = new Uint16Array(0);
  let weights = new Float32Array(0);
  if (flags & FLAG_SKIN) {
    const o = r.take(vertexCount * 8);
    joints = new Uint16Array(vertexCount * 4);
    for (let i = 0; i < joints.length; i++) joints[i] = r.view.getUint16(o + i * 2, true);
    weights = r.f32s(vertexCount * 4);
  }
  const indexCount = r.u32();
  const io = r.take(indexCount * 4);
  const indices = new Uint32Array(indexCount);
  for (let i = 0; i < indexCount; i++) {
    const index = r.view.getUint32(io + i * 4, true);
    if (vertexCount === 0 || index >= vertexCount) {
      throw new VmeshError(`index ${index} at slot ${i} is outside 0..${vertexCount}`, io + i * 4);
    }
    indices[i] = index;
  }
  const aabbMin = [r.f32(), r.f32(), r.f32()];
  const aabbMax = [r.f32(), r.f32(), r.f32()];
  if (r.remaining() !== 0) {
    throw new VmeshError(`${r.remaining()} trailing VMESH1 bytes`, r.offset);
  }
  return {
    name,
    material,
    lod,
    positions,
    normals,
    uvs,
    indices,
    joints,
    weights,
    aabb: { min: aabbMin, max: aabbMax },
  };
}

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
function clamp(v, a, b) {
  return Math.max(a, Math.min(b, v));
}

export function eulerXYZToQuat(e) {
  const x = e[0] * 0.5;
  const y = e[1] * 0.5;
  const z = e[2] * 0.5;
  const cx = Math.cos(x);
  const sx = Math.sin(x);
  const cy = Math.cos(y);
  const sy = Math.sin(y);
  const cz = Math.cos(z);
  const sz = Math.sin(z);
  return [
    sx * cy * cz + cx * sy * sz,
    cx * sy * cz - sx * cy * sz,
    cx * cy * sz + sx * sy * cz,
    cx * cy * cz - sx * sy * sz,
  ];
}

export function quatToEulerXYZ(q) {
  const x = q[0];
  const y = q[1];
  const z = q[2];
  const w = q[3];
  const sinr = 2 * (w * x + y * z);
  const cosr = 1 - 2 * (x * x + y * y);
  const ex = Math.atan2(sinr, cosr);
  const sinp = 2 * (w * y - z * x);
  let ey;
  if (Math.abs(sinp) >= 1) ey = Math.sign(sinp) * (Math.PI / 2);
  else ey = Math.asin(sinp);
  const siny = 2 * (w * z + x * y);
  const cosy = 1 - 2 * (y * y + z * z);
  const ez = Math.atan2(siny, cosy);
  return [ex, ey, ez];
}

function quatNormalize(q) {
  const l = Math.hypot(q[0], q[1], q[2], q[3]) || 1;
  return [q[0] / l, q[1] / l, q[2] / l, q[3] / l];
}

/** Column-major TRS. Quaternion is xyzw. */
export function mat4FromTRS(t, q, s) {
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
  const sx = s[0];
  const sy = s[1];
  const sz = s[2];
  const out = new Float32Array(16);
  out[0] = (1 - (yy + zz)) * sx;
  out[1] = (xy + wz) * sx;
  out[2] = (xz - wy) * sx;
  out[4] = (xy - wz) * sy;
  out[5] = (1 - (xx + zz)) * sy;
  out[6] = (yz + wx) * sy;
  out[8] = (xz + wy) * sz;
  out[9] = (yz - wx) * sz;
  out[10] = (1 - (xx + yy)) * sz;
  out[12] = t[0];
  out[13] = t[1];
  out[14] = t[2];
  out[15] = 1;
  return out;
}

function normalMatrix(m, out) {
  const a00 = m[0];
  const a01 = m[1];
  const a02 = m[2];
  const a10 = m[4];
  const a11 = m[5];
  const a12 = m[6];
  const a20 = m[8];
  const a21 = m[9];
  const a22 = m[10];
  const b01 = a22 * a11 - a12 * a21;
  const b11 = -a22 * a10 + a12 * a20;
  const b21 = a21 * a10 - a11 * a20;
  let det = a00 * b01 + a01 * b11 + a02 * b21;
  if (!det) det = 1;
  det = 1 / det;
  const i0 = b01 * det;
  const i1 = (-a22 * a01 + a02 * a21) * det;
  const i2 = (a12 * a01 - a02 * a11) * det;
  const i3 = b11 * det;
  const i4 = (a22 * a00 - a02 * a20) * det;
  const i5 = (-a12 * a00 + a02 * a10) * det;
  const i6 = b21 * det;
  const i7 = (-a21 * a00 + a01 * a20) * det;
  const i8 = (a11 * a00 - a01 * a10) * det;
  // inverse-transpose, column-major mat3
  out[0] = i0;
  out[1] = i3;
  out[2] = i6;
  out[3] = i1;
  out[4] = i4;
  out[5] = i7;
  out[6] = i2;
  out[7] = i5;
  out[8] = i8;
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

function transformPoint(m, p) {
  const x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
  const y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
  const z = m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14];
  return [x, y, z];
}

function perspective(fovyRad, aspect, near, far, out) {
  const f = 1 / Math.tan(fovyRad * 0.5);
  out.fill(0);
  out[0] = f / Math.max(aspect, 1e-4);
  out[5] = f;
  out[10] = (far + near) / (near - far);
  out[11] = -1;
  out[14] = (2 * far * near) / (near - far);
  return out;
}

function faceNormals(positions, indices) {
  const n = new Float32Array(positions.length);
  const counts = new Uint32Array(positions.length / 3);
  const triCount = Math.floor(indices.length / 3);
  for (let t = 0; t < triCount; t++) {
    const i0 = indices[t * 3];
    const i1 = indices[t * 3 + 1];
    const i2 = indices[t * 3 + 2];
    const a = [positions[i0 * 3], positions[i0 * 3 + 1], positions[i0 * 3 + 2]];
    const b = [positions[i1 * 3], positions[i1 * 3 + 1], positions[i1 * 3 + 2]];
    const c = [positions[i2 * 3], positions[i2 * 3 + 1], positions[i2 * 3 + 2]];
    const fn = cross3(sub3(b, a), sub3(c, a));
    for (const i of [i0, i1, i2]) {
      n[i * 3] += fn[0];
      n[i * 3 + 1] += fn[1];
      n[i * 3 + 2] += fn[2];
      counts[i]++;
    }
  }
  for (let i = 0; i < counts.length; i++) {
    const nx = n[i * 3];
    const ny = n[i * 3 + 1];
    const nz = n[i * 3 + 2];
    const l = Math.hypot(nx, ny, nz);
    if (l > 1e-8) {
      n[i * 3] = nx / l;
      n[i * 3 + 1] = ny / l;
      n[i * 3 + 2] = nz / l;
    } else {
      n[i * 3 + 2] = 1;
    }
  }
  return n;
}

function edgesFromIndices(indices) {
  const set = new Set();
  const add = (a, b) => {
    const lo = a < b ? a : b;
    const hi = a < b ? b : a;
    set.add(lo + ":" + hi);
  };
  for (let i = 0; i < indices.length; i += 3) {
    add(indices[i], indices[i + 1]);
    add(indices[i + 1], indices[i + 2]);
    add(indices[i + 2], indices[i]);
  }
  const lines = new Uint32Array(set.size * 2);
  let w = 0;
  for (const key of set) {
    const [a, b] = key.split(":");
    lines[w++] = Number(a);
    lines[w++] = Number(b);
  }
  return lines;
}

function aabbOfPositions(positions) {
  let min = [Infinity, Infinity, Infinity];
  let max = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < positions.length; i += 3) {
    min[0] = Math.min(min[0], positions[i]);
    min[1] = Math.min(min[1], positions[i + 1]);
    min[2] = Math.min(min[2], positions[i + 2]);
    max[0] = Math.max(max[0], positions[i]);
    max[1] = Math.max(max[1], positions[i + 1]);
    max[2] = Math.max(max[2], positions[i + 2]);
  }
  if (!Number.isFinite(min[0])) {
    min = [0, 0, 0];
    max = [0, 0, 0];
  }
  return { min, max };
}

function pushTri(dst, a, b, c, n, uvA, uvB, uvC) {
  const data = [
    [a, n, uvA],
    [b, n, uvB],
    [c, n, uvC],
  ];
  for (const [p, nn, uv] of data) dst.push(p[0], p[1], p[2], nn[0], nn[1], nn[2], uv[0], uv[1]);
}

function pedestalMesh() {
  const raw = [];
  const x0 = -0.55;
  const x1 = 0.55;
  const y0 = -0.55;
  const y1 = 0.55;
  const z0 = 0;
  const z1 = 0.42;
  const face = (a, b, c, d) => {
    const n = norm3(cross3(sub3(b, a), sub3(d, a)));
    pushTri(raw, a, b, c, n, [0, 0], [1, 0], [1, 1]);
    pushTri(raw, a, c, d, n, [0, 0], [1, 1], [0, 1]);
  };
  face([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
  face([x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]);
  face([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]);
  face([x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]);
  face([x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]);
  face([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]);
  const apex = [0, 0, 1.25];
  const ring = [
    [x0 * 0.72, y0 * 0.72, z1],
    [x1 * 0.72, y0 * 0.72, z1],
    [x1 * 0.72, y1 * 0.72, z1],
    [x0 * 0.72, y1 * 0.72, z1],
  ];
  for (let i = 0; i < 4; i++) {
    const a = ring[i];
    const b = ring[(i + 1) % 4];
    const n = norm3(cross3(sub3(b, a), sub3(apex, a)));
    pushTri(raw, a, b, apex, n, [0, 0], [1, 0], [0.5, 1]);
  }
  const count = raw.length / 8;
  const positions = new Float32Array(count * 3);
  const normals = new Float32Array(count * 3);
  const uvs = new Float32Array(count * 2);
  const indices = new Uint32Array(count);
  for (let i = 0; i < count; i++) {
    positions[i * 3] = raw[i * 8];
    positions[i * 3 + 1] = raw[i * 8 + 1];
    positions[i * 3 + 2] = raw[i * 8 + 2];
    normals[i * 3] = raw[i * 8 + 3];
    normals[i * 3 + 1] = raw[i * 8 + 4];
    normals[i * 3 + 2] = raw[i * 8 + 5];
    uvs[i * 2] = raw[i * 8 + 6];
    uvs[i * 2 + 1] = raw[i * 8 + 7];
    indices[i] = i;
  }
  return {
    name: "calibration_prop",
    material: "studio_demo",
    lod: 0,
    positions,
    normals,
    uvs,
    indices,
    joints: new Uint16Array(0),
    weights: new Float32Array(0),
    aabb: aabbOfPositions(positions),
  };
}

function packRawMesh(name, raw) {
  const count = raw.length / 8;
  const positions = new Float32Array(count * 3);
  const normals = new Float32Array(count * 3);
  const uvs = new Float32Array(count * 2);
  const indices = new Uint32Array(count);
  for (let i = 0; i < count; i++) {
    positions[i * 3] = raw[i * 8];
    positions[i * 3 + 1] = raw[i * 8 + 1];
    positions[i * 3 + 2] = raw[i * 8 + 2];
    normals[i * 3] = raw[i * 8 + 3];
    normals[i * 3 + 1] = raw[i * 8 + 4];
    normals[i * 3 + 2] = raw[i * 8 + 5];
    uvs[i * 2] = raw[i * 8 + 6];
    uvs[i * 2 + 1] = raw[i * 8 + 7];
    indices[i] = i;
  }
  return {
    name,
    material: "studio_demo",
    lod: 0,
    positions,
    normals,
    uvs,
    indices,
    joints: new Uint16Array(0),
    weights: new Float32Array(0),
    aabb: aabbOfPositions(positions),
  };
}

function pushBox(raw, lo, hi) {
  const face = (a, b, c, d) => {
    const n = norm3(cross3(sub3(b, a), sub3(d, a)));
    pushTri(raw, a, b, c, n, [0, 0], [1, 0], [1, 1]);
    pushTri(raw, a, c, d, n, [0, 0], [1, 1], [0, 1]);
  };
  const [x0, y0, z0] = lo;
  const [x1, y1, z1] = hi;
  face([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
  face([x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]);
  face([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]);
  face([x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]);
  face([x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]);
  face([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]);
}

function proceduralCalib(kind) {
  const raw = [];
  if (kind === "pillar") pushBox(raw, [-0.2, -0.2, 0], [0.2, 0.2, 2.5]);
  else if (kind === "cube") pushBox(raw, [-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
  else {
    pushBox(raw, [-0.9, -2.2, 0.25], [0.9, 2.2, 0.85]);
    pushBox(raw, [-0.75, -0.4, 0.85], [0.75, 1.3, 1.55]);
  }
  return packRawMesh("calib_" + (kind || "vehicle_proxy"), raw);
}

function markerMesh() {
  const p = [];
  const n = [];
  const uv = [];
  const idx = [];
  const apex = [
    [0, 0, 0.55],
    [0, 0, -0.15],
  ];
  const ring = 6;
  for (let pole = 0; pole < 2; pole++) {
    for (let i = 0; i < ring; i++) {
      const a0 = (i / ring) * Math.PI * 2;
      const a1 = ((i + 1) / ring) * Math.PI * 2;
      const b = [Math.cos(a0) * 0.28, Math.sin(a0) * 0.28, 0.15];
      const c = [Math.cos(a1) * 0.28, Math.sin(a1) * 0.28, 0.15];
      const top = apex[pole];
      const base = p.length / 3;
      const nn = norm3(cross3(sub3(c, b), sub3(top, b)));
      p.push(...b, ...c, ...top);
      n.push(...nn, ...nn, ...nn);
      uv.push(0, 0, 1, 0, 0.5, 1);
      idx.push(base, base + 1, base + 2);
    }
  }
  return {
    positions: new Float32Array(p),
    normals: new Float32Array(n),
    uvs: new Float32Array(uv),
    indices: new Uint32Array(idx),
  };
}

function buildGrid() {
  const extent = 50;
  const verts = [];
  const col = (r, g, b) => [r / 255, g / 255, b / 255];
  const minor = col(44, 41, 64);
  const major = col(78, 74, 112);
  const xAxis = col(196, 82, 82);
  const yAxis = col(82, 184, 120);
  const push = (a, b, c) => {
    verts.push(a[0], a[1], a[2], c[0], c[1], c[2], b[0], b[1], b[2], c[0], c[1], c[2]);
  };
  for (let i = -extent; i <= extent; i++) {
    if (i === 0) continue;
    const c = i % 10 === 0 ? major : minor;
    const z = 0;
    push([-extent, i, z], [extent, i, z], c);
    push([i, -extent, z], [i, extent, z], c);
  }
  push([-extent, 0, 0.002], [extent, 0, 0.002], xAxis);
  push([0, -extent, 0.002], [0, extent, 0.002], yAxis);
  return new Float32Array(verts);
}

const MESH_VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNrm;
layout(location=2) in vec2 aUv;
uniform mat4 uM;
uniform mat4 uVP;
uniform mat3 uN;
out vec3 vN;
out vec3 vW;
out vec2 vUv;
void main() {
  vec4 w = uM * vec4(aPos, 1.0);
  vW = w.xyz;
  vN = uN * aNrm;
  vUv = aUv;
  gl_Position = uVP * w;
}`;

const MESH_FS = `#version 300 es
precision highp float;
in vec3 vN;
in vec3 vW;
in vec2 vUv;
out vec4 frag;
uniform int uMode;
uniform vec3 uAlbedo;
uniform vec3 uSunDir;
uniform vec3 uSunCol;
uniform vec3 uSky;
uniform vec3 uGround;
uniform vec3 uCam;
void main() {
  vec3 N = normalize(vN);
  if (uMode == 2) {
    frag = vec4(N * 0.5 + 0.5, 1.0);
    return;
  }
  if (uMode == 3) {
    vec2 uv = vUv;
    if (dot(uv, uv) < 1e-8) uv = vW.xy * 0.5;
    float c = step(0.5, fract(uv.x * 8.0));
    float d = step(0.5, fract(uv.y * 8.0));
    float k = abs(c - d);
    vec3 a = vec3(0.10, 0.09, 0.14);
    vec3 b = vec3(0.90, 0.86, 0.74);
    frag = vec4(mix(a, b, k), 1.0);
    return;
  }
  vec3 albedo = uAlbedo;
  if (uMode == 1) {
    frag = vec4(pow(albedo, vec3(1.0 / 2.2)), 1.0);
    return;
  }
  vec3 L = normalize(uSunDir);
  vec3 fillL = normalize(vec3(-0.65, -0.4, 0.62));
  float ndl = max(dot(N, L), 0.0);
  float fill = max(dot(N, fillL), 0.0);
  float hemi = N.z * 0.5 + 0.5;
  vec3 amb = mix(uGround, uSky, clamp(hemi, 0.0, 1.0));
  vec3 V = normalize(uCam - vW);
  vec3 H = normalize(L + V);
  float spec = pow(max(dot(N, H), 0.0), 48.0) * ndl;
  float rim = pow(1.0 - max(dot(N, V), 0.0), 2.2);
  vec3 fillCol = vec3(0.45, 0.55, 0.75);
  vec3 rimCol = vec3(1.0, 0.62, 0.82);
  vec3 col = albedo * (amb * 0.72 + uSunCol * ndl + fillCol * fill * 0.38) + vec3(spec * 0.55) + rim * rimCol * 0.42;
  frag = vec4(pow(max(col, vec3(0.0)), vec3(1.0 / 2.2)), 1.0);
}`;

const COLOR_VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aColor;
uniform mat4 uMVP;
out vec3 vColor;
out float vFade;
void main() {
  vColor = aColor;
  float dist = length(aPos.xy);
  float edge = 1.0 - smoothstep(16.0, 46.0, dist);
  vFade = aPos.z > 0.4 ? 1.0 : edge;
  gl_Position = uMVP * vec4(aPos, 1.0);
}`;

const COLOR_FS = `#version 300 es
precision highp float;
in vec3 vColor;
in float vFade;
out vec4 frag;
uniform float uAlpha;
void main() {
  frag = vec4(vColor, uAlpha * vFade);
}`;

const FLAT_VS = `#version 300 es
layout(location=0) in vec3 aPos;
uniform mat4 uMVP;
void main() {
  gl_Position = uMVP * vec4(aPos, 1.0);
}`;

const FLAT_FS = `#version 300 es
precision highp float;
uniform vec3 uColor;
out vec4 frag;
void main() {
  frag = vec4(uColor, 1.0);
}`;

const MARKER_VS = `#version 300 es
layout(location=0) in vec3 aPos;
layout(location=1) in vec3 aNrm;
layout(location=2) in vec3 iPos;
layout(location=3) in vec3 iColor;
uniform mat4 uVP;
out vec3 vN;
out vec3 vColor;
void main() {
  vN = aNrm;
  vColor = iColor;
  gl_Position = uVP * vec4(aPos + iPos, 1.0);
}`;

const MARKER_FS = `#version 300 es
precision highp float;
in vec3 vN;
in vec3 vColor;
out vec4 frag;
uniform vec3 uSunDir;
uniform vec3 uSky;
void main() {
  float ndl = max(dot(normalize(vN), normalize(uSunDir)), 0.0);
  vec3 col = vColor * (0.35 + 0.75 * ndl) + uSky * 0.08;
  frag = vec4(col, 1.0);
}`;

function compile(gl, type, src) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(sh);
    gl.deleteShader(sh);
    throw new Error(log || "shader compile failed");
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
    throw new Error(log || "program link failed");
  }
  return p;
}

const LOD_COLORS = [
  [0.72, 0.58, 0.42],
  [0.42, 0.62, 0.78],
  [0.55, 0.72, 0.48],
  [0.72, 0.48, 0.58],
  [0.62, 0.52, 0.78],
  [0.78, 0.66, 0.4],
];

function lodColor(lod) {
  return LOD_COLORS[Math.abs(lod | 0) % LOD_COLORS.length];
}

function hashColor(id) {
  let h = 2166136261;
  const s = String(id);
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  const r = ((h >>> 0) & 255) / 255;
  const g = ((h >>> 8) & 255) / 255;
  const b = ((h >>> 16) & 255) / 255;
  return [0.35 + r * 0.6, 0.35 + g * 0.55, 0.4 + b * 0.55];
}

function rayAabb(ro, rd, min, max) {
  let tmin = 0;
  let tmax = 1e12;
  for (let i = 0; i < 3; i++) {
    const inv = 1 / (Math.abs(rd[i]) < 1e-12 ? 1e-12 * Math.sign(rd[i] || 1) : rd[i]);
    let t0 = (min[i] - ro[i]) * inv;
    let t1 = (max[i] - ro[i]) * inv;
    if (t0 > t1) {
      const tmp = t0;
      t0 = t1;
      t1 = tmp;
    }
    tmin = Math.max(tmin, t0);
    tmax = Math.min(tmax, t1);
    if (tmax < tmin) return null;
  }
  return tmin;
}

function rayTri(orig, dir, ax, ay, az, bx, by, bz, cx, cy, cz) {
  const abx = bx - ax;
  const aby = by - ay;
  const abz = bz - az;
  const acx = cx - ax;
  const acy = cy - ay;
  const acz = cz - az;
  const px = dir[1] * acz - dir[2] * acy;
  const py = dir[2] * acx - dir[0] * acz;
  const pz = dir[0] * acy - dir[1] * acx;
  const det = abx * px + aby * py + abz * pz;
  if (Math.abs(det) < 1e-8) return null;
  const inv = 1 / det;
  const tx = orig[0] - ax;
  const ty = orig[1] - ay;
  const tz = orig[2] - az;
  const u = (tx * px + ty * py + tz * pz) * inv;
  if (u < 0 || u > 1) return null;
  const qx = ty * abz - tz * aby;
  const qy = tz * abx - tx * abz;
  const qz = tx * aby - ty * abx;
  const v = (dir[0] * qx + dir[1] * qy + dir[2] * qz) * inv;
  if (v < 0 || u + v > 1) return null;
  const t = (acx * qx + acy * qy + acz * qz) * inv;
  return t > 1e-4 ? t : null;
}

function raySphere(ro, rd, c, rad) {
  const lx = c[0] - ro[0];
  const ly = c[1] - ro[1];
  const lz = c[2] - ro[2];
  const tca = lx * rd[0] + ly * rd[1] + lz * rd[2];
  const d2 = lx * lx + ly * ly + lz * lz - tca * tca;
  const r2 = rad * rad;
  if (d2 > r2) return null;
  const thc = Math.sqrt(r2 - d2);
  const t0 = tca - thc;
  if (t0 > 1e-4) return t0;
  const t1 = tca + thc;
  return t1 > 1e-4 ? t1 : null;
}

function parseClock(value) {
  if (typeof value === "number" && Number.isFinite(value)) {
    const m = ((Math.round(value) % 1440) + 1440) % 1440;
    return m;
  }
  const text = String(value ?? "12:00").trim();
  const m = /^(\d{1,2}):(\d{2})$/.exec(text);
  if (!m) return 12 * 60;
  const hh = clamp(Number(m[1]), 0, 23);
  const mm = clamp(Number(m[2]), 0, 59);
  return hh * 60 + mm;
}

function sunFromMinutes(mins) {
  const h = mins / 60;
  const az = ((h - 12) / 24) * Math.PI * 2;
  const elev01 = Math.sin(((h - 6) / 12) * Math.PI);
  const el = elev01 * ((72 * Math.PI) / 180);
  const ce = Math.cos(el);
  const dir = norm3([Math.sin(az) * ce, Math.cos(az) * ce, Math.sin(el)]);
  const day = clamp(elev01, 0, 1);
  const sun = [1.0 * (0.12 + 1.45 * day), (0.78 + 0.18 * day) * (0.12 + 1.35 * day), (0.55 + 0.25 * day) * (0.1 + 1.1 * day)];
  const sky = [
    0.04 + 0.42 * day,
    0.05 + 0.48 * day,
    0.09 + 0.58 * day,
  ];
  const ground = [0.11 + 0.05 * day, 0.09 + 0.04 * day, 0.08 + 0.03 * day];
  return { dir, sun, sky, ground, day, minutes: mins };
}

function identityTransform() {
  return {
    position: [0, 0, 0],
    rotation: [0, 0, 0, 1],
    euler: [0, 0, 0],
    scale: [1, 1, 1],
  };
}

function cloneTrs(t) {
  return {
    position: t.position.slice(),
    rotation: t.rotation.slice(),
    euler: t.euler.slice(),
    scale: t.scale.slice(),
  };
}

/**
 * Z-up orbit / fly viewport.
 * Default eye (8, -12, 6), target origin, fov 50°, near 0.05, far 8000.
 */
export class StudioViewport {
  constructor(canvas, options = {}) {
    if (!canvas || typeof canvas.getContext !== "function") {
      throw new Error("StudioViewport requires a canvas element");
    }
    this.canvas = canvas;
    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: true,
      depth: true,
      stencil: false,
      powerPreference: "high-performance",
    });
    if (!gl) throw new Error("WebGL2 unavailable");
    this.gl = gl;
    this.onHud = typeof options.onHud === "function" ? options.onHud : null;
    this.onPick = typeof options.onPick === "function" ? options.onPick : null;
    this.demoEnabled = options.demo !== false;

    this.fovDeg = 50;
    this.near = 0.05;
    this.far = 8000;
    this.mode = "orbit";
    this.shading = "lit";
    this.wireframe = false;
    this.showBones = false;
    this.showAabb = true;
    this.selectedId = null;
    this._suppress = false;

    this.target = [0, 0, 0];
    this.distance = Math.hypot(8, 12, 6);
    this.yaw = Math.atan2(8, 12);
    this.pitch = Math.atan2(6, Math.hypot(8, 12));
    this.eye = [8, -12, 6];
    this.flyEye = [8, -12, 6];
    this.flyYaw = Math.atan2(-8, 12);
    this.flyPitch = Math.asin(clamp(-6 / this.distance, -1, 1));
    this.right = [1, 0, 0];
    this.up = [0, 0, 1];
    this.forward = [0, 1, 0];

    this._keys = new Set();
    this._shift = false;
    this._dragging = null;
    this._moved = false;
    this._downX = 0;
    this._downY = 0;
    this._alive = true;
    this._nodes = new Map();
    this._entities = [];
    this._skeleton = new Float32Array(0);
    this._triangles = 0;
    this._fps = 0;
    this._frameMs = 0;
    this._frames = 0;
    this._fpsStamp = 0;
    this._last = 0;
    this.clockMinutes = parseClock(options.clock ?? "12:00");
    this._sun = sunFromMinutes(this.clockMinutes);

    this._view = new Float32Array(16);
    this._proj = new Float32Array(16);
    this._vp = new Float32Array(16);
    this._n3 = new Float32Array(9);
    this._mvp = new Float32Array(16);

    this._initGl();
    this._initDom();
    this._bind();
    if (this.demoEnabled) this._ensureDemo();
    this._syncCamera();
    this._raf = requestAnimationFrame((t) => this._frame(t));
  }

  _initGl() {
    const gl = this.gl;
    this.meshProg = program(gl, MESH_VS, MESH_FS);
    this.colorProg = program(gl, COLOR_VS, COLOR_FS);
    this.flatProg = program(gl, FLAT_VS, FLAT_FS);
    this.markerProg = program(gl, MARKER_VS, MARKER_FS);
    this._uMesh = {
      M: gl.getUniformLocation(this.meshProg, "uM"),
      VP: gl.getUniformLocation(this.meshProg, "uVP"),
      N: gl.getUniformLocation(this.meshProg, "uN"),
      mode: gl.getUniformLocation(this.meshProg, "uMode"),
      albedo: gl.getUniformLocation(this.meshProg, "uAlbedo"),
      sunDir: gl.getUniformLocation(this.meshProg, "uSunDir"),
      sunCol: gl.getUniformLocation(this.meshProg, "uSunCol"),
      sky: gl.getUniformLocation(this.meshProg, "uSky"),
      ground: gl.getUniformLocation(this.meshProg, "uGround"),
      cam: gl.getUniformLocation(this.meshProg, "uCam"),
    };
    this._uColor = {
      MVP: gl.getUniformLocation(this.colorProg, "uMVP"),
      alpha: gl.getUniformLocation(this.colorProg, "uAlpha"),
    };
    this._uMarker = {
      VP: gl.getUniformLocation(this.markerProg, "uVP"),
      sunDir: gl.getUniformLocation(this.markerProg, "uSunDir"),
      sky: gl.getUniformLocation(this.markerProg, "uSky"),
    };
    this._uFlat = {
      MVP: gl.getUniformLocation(this.flatProg, "uMVP"),
      color: gl.getUniformLocation(this.flatProg, "uColor"),
    };
    const grid = buildGrid();
    this._grid = this._colorVao(grid);
    this._gridCount = grid.length / 6;
    const sky = new Float32Array([
      -1, -1, 1, 0.07, 0.06, 0.10,
      1, -1, 1, 0.07, 0.06, 0.10,
      -1, 1, 1, 0.28, 0.16, 0.28,
      1, 1, 1, 0.16, 0.18, 0.32,
    ]);
    this._sky = this._colorVao(sky);
    const marker = markerMesh();
    this._marker = this._meshGpu(marker);
    this._markerInstanceBuf = gl.createBuffer();
    this._markerCount = 0;
    const ident = new Float32Array(16);
    ident[0] = ident[5] = ident[10] = ident[15] = 1;
    this._ident = ident;
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
  }

  _colorVao(interleaved) {
    const gl = this.gl;
    const vao = gl.createVertexArray();
    const buf = gl.createBuffer();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, interleaved, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
    gl.bindVertexArray(null);
    return { vao, buf, count: interleaved.length / 6 };
  }

  _meshGpu(mesh) {
    const gl = this.gl;
    const vCount = mesh.positions.length / 3;
    const normals = mesh.normals && mesh.normals.length === mesh.positions.length
      ? mesh.normals
      : faceNormals(mesh.positions, mesh.indices);
    const uvs = mesh.uvs && mesh.uvs.length === vCount * 2 ? mesh.uvs : new Float32Array(vCount * 2);
    const interleaved = new Float32Array(vCount * 8);
    for (let i = 0; i < vCount; i++) {
      interleaved[i * 8] = mesh.positions[i * 3];
      interleaved[i * 8 + 1] = mesh.positions[i * 3 + 1];
      interleaved[i * 8 + 2] = mesh.positions[i * 3 + 2];
      interleaved[i * 8 + 3] = normals[i * 3];
      interleaved[i * 8 + 4] = normals[i * 3 + 1];
      interleaved[i * 8 + 5] = normals[i * 3 + 2];
      interleaved[i * 8 + 6] = uvs[i * 2];
      interleaved[i * 8 + 7] = uvs[i * 2 + 1];
    }
    const vao = gl.createVertexArray();
    const buf = gl.createBuffer();
    const ibo = gl.createBuffer();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, interleaved, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 32, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 32, 12);
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 2, gl.FLOAT, false, 32, 24);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
    gl.bindVertexArray(null);
    const lines = edgesFromIndices(mesh.indices);
    const lbo = gl.createBuffer();
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, lbo);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, lines, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);
    let nrmLines = null;
    if (vCount > 0 && vCount <= 8000) {
      const ln = new Float32Array(vCount * 12);
      for (let i = 0; i < vCount; i++) {
        const px = mesh.positions[i * 3];
        const py = mesh.positions[i * 3 + 1];
        const pz = mesh.positions[i * 3 + 2];
        const nx = normals[i * 3];
        const ny = normals[i * 3 + 1];
        const nz = normals[i * 3 + 2];
        const s = 0.12;
        ln[i * 12] = px;
        ln[i * 12 + 1] = py;
        ln[i * 12 + 2] = pz;
        ln[i * 12 + 3] = 0.35;
        ln[i * 12 + 4] = 0.75;
        ln[i * 12 + 5] = 1;
        ln[i * 12 + 6] = px + nx * s;
        ln[i * 12 + 7] = py + ny * s;
        ln[i * 12 + 8] = pz + nz * s;
        ln[i * 12 + 9] = 0.9;
        ln[i * 12 + 10] = 0.95;
        ln[i * 12 + 11] = 1;
      }
      nrmLines = this._colorVao(ln);
    }
    return {
      vao,
      buf,
      ibo,
      lbo,
      indexCount: mesh.indices.length,
      lineCount: lines.length,
      nrmLines,
      normals,
    };
  }

  _initDom() {
    const canvas = this.canvas;
    canvas.style.touchAction = "none";
    const parent = canvas.parentElement;
    if (parent && getComputedStyle(parent).position === "static") {
      parent.style.position = "relative";
    }
    this.badge = document.createElement("div");
    this.badge.setAttribute("data-vise-badge", "empty");
    this.badge.textContent = "No VMESH1 loaded · calibration grid";
    this.badge.style.cssText = [
      "position:absolute",
      "left:12px",
      "bottom:12px",
      "padding:6px 10px",
      "border-radius:4px",
      "font:12px/1.3 ui-sans-serif,system-ui,sans-serif",
      "letter-spacing:0.01em",
      "color:#c8c4d8",
      "background:rgba(18,16,28,0.78)",
      "border:1px solid rgba(90,84,120,0.45)",
      "pointer-events:none",
      "z-index:5",
    ].join(";");
    (parent || canvas).appendChild(this.badge);
    this._clockInput = null;
  }

  _bind() {
    const c = this.canvas;
    this._onDown = (e) => this._pointerDown(e);
    this._onMove = (e) => this._pointerMove(e);
    this._onUp = (e) => this._pointerUp(e);
    this._onWheel = (e) => this._wheel(e);
    this._onKey = (e) => this._key(e);
    this._onKeyUp = (e) => this._keyUp(e);
    this._onCtx = (e) => e.preventDefault();
    this._onDbl = (e) => this._dbl(e);
    this._onResize = () => this.resize();
    c.addEventListener("pointerdown", this._onDown);
    c.addEventListener("pointermove", this._onMove);
    window.addEventListener("pointerup", this._onUp);
    c.addEventListener("wheel", this._onWheel, { passive: false });
    c.addEventListener("contextmenu", this._onCtx);
    c.addEventListener("dblclick", this._onDbl);
    window.addEventListener("keydown", this._onKey);
    window.addEventListener("keyup", this._onKeyUp);
    this._onClock = (e) => {
      if (e && e.detail != null) this.setClock(e.detail.clock ?? e.detail);
    };
    window.addEventListener("vise-timecycle", this._onClock);
    if (typeof ResizeObserver === "function") {
      this._ro = new ResizeObserver(() => this.resize());
      this._ro.observe(c);
    } else {
      window.addEventListener("resize", this._onResize);
    }
  }

  resize() {
    const c = this.canvas;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.floor(c.clientWidth * dpr));
    const h = Math.max(1, Math.floor(c.clientHeight * dpr));
    if (c.width !== w || c.height !== h) {
      c.width = w;
      c.height = h;
    }
    this.gl.viewport(0, 0, c.width, c.height);
  }

  setClock(value) {
    this.clockMinutes = parseClock(value);
    this._sun = sunFromMinutes(this.clockMinutes);
    return this.clockMinutes;
  }

  setShading(mode) {
    const allowed = ["lit", "unlit", "normals", "uv", "lod"];
    if (!allowed.includes(mode)) throw new Error(`unknown shading ${mode}`);
    this.shading = mode;
  }

  setDebugFlag(name, value) {
    if (name === "wireframe") this.wireframe = !!value;
    else if (name === "bones") this.showBones = !!value;
    else if (name === "aabb") this.showAabb = !!value;
    else throw new Error(`unknown debug flag ${name}`);
  }

  getCameraMode() {
    return this.mode;
  }

  setMode(mode) {
    if (mode !== "orbit" && mode !== "fly") throw new Error("mode must be orbit or fly");
    if (mode === this.mode) return;
    if (mode === "fly") {
      this.flyEye = this.eye.slice();
      const f = this.forward;
      this.flyYaw = Math.atan2(f[0], f[1]);
      this.flyPitch = Math.asin(clamp(f[2], -1, 1));
    } else {
      this.target = add3(this.eye, mul3(this.forward, Math.max(this.distance, 2)));
      const off = sub3(this.eye, this.target);
      this.distance = Math.max(0.2, len3(off));
      const r = Math.hypot(off[0], off[1]) || 1e-4;
      this.pitch = Math.atan2(off[2], r);
      this.yaw = Math.atan2(off[0], -off[1]);
    }
    this.mode = mode;
  }

  suppressPointer(value) {
    this._suppress = !!value;
    if (value) this._dragging = null;
  }

  addMesh(id, source, transform) {
    const mesh = this._coerceMesh(source);
    return this._addNode(id, mesh, transform, "mesh");
  }

  /** Lit calibration stand-in so the viewport is interactive before a game file is open. */
  showProcedural(kind) {
    for (const id of [...this._nodes.keys()]) {
      if (String(id).startsWith("calib")) this.remove(id);
    }
    const mesh = proceduralCalib(kind);
    const node = this._addNode("calib:" + kind, mesh, null, "mesh");
    this.select(node.id);
    this.frameSelection();
    this.setShading("lit");
    return node;
  }

  addNode(node) {
    const id = node.id;
    const mesh = this._coerceMesh(node.mesh || node);
    return this._addNode(id, mesh, node.transform, node.kind || "mesh");
  }

  _coerceMesh(source) {
    if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) return parseVmesh1(source);
    if (source && source.positions && source.indices) return source;
    throw new Error("mesh source must be VMESH1 bytes or a parsed mesh");
  }

  _addNode(id, mesh, transform, kind) {
    this._dropDemo();
    if (this._nodes.has(id)) this.remove(id);
    const trs = this._normalizeTransform(transform);
    const gpu = this._meshGpu(mesh);
    const aabb = mesh.aabb || aabbOfPositions(mesh.positions);
    const node = {
      id,
      kind,
      name: mesh.name || String(id),
      material: mesh.material || "",
      lod: mesh.lod | 0,
      positions: mesh.positions,
      indices: mesh.indices,
      aabb,
      ...trs,
      gpu,
      color: kind === "demo" || String(id).startsWith("calib") ? [0.96, 0.72, 0.84] : hashColor(mesh.material || id),
      triangles: Math.floor(mesh.indices.length / 3),
      demo: kind === "demo",
      accent: kind === "demo" || String(id).startsWith("calib"),
    };
    node.matrix = mat4FromTRS(node.position, node.rotation, node.scale);
    this._nodes.set(id, node);
    this._refreshBadge();
    return node;
  }

  _normalizeTransform(transform) {
    const base = identityTransform();
    if (!transform) return base;
    if (transform.position) base.position = transform.position.slice(0, 3);
    if (transform.scale) base.scale = transform.scale.slice(0, 3);
    if (transform.rotation && transform.rotation.length === 4) {
      base.rotation = quatNormalize(transform.rotation.slice(0, 4));
      base.euler = quatToEulerXYZ(base.rotation);
    } else if (transform.euler) {
      base.euler = transform.euler.slice(0, 3);
      base.rotation = eulerXYZToQuat(base.euler);
    } else if (transform.rotation && transform.rotation.length === 3) {
      base.euler = transform.rotation.slice(0, 3);
      base.rotation = eulerXYZToQuat(base.euler);
    }
    return base;
  }

  remove(id) {
    const node = this._nodes.get(id);
    if (!node) {
      this._entities = this._entities.filter((e) => e.id !== id);
      this._uploadMarkers();
      if (this.selectedId === id) this.select(null);
      return;
    }
    this._destroyGpu(node.gpu);
    this._nodes.delete(id);
    if (this.selectedId === id) this.select(null);
    if (this.demoEnabled && this._userMeshCount() === 0) this._ensureDemo();
    this._refreshBadge();
  }

  clearMeshes() {
    for (const [id, node] of this._nodes) {
      if (node.demo) continue;
      this._destroyGpu(node.gpu);
      this._nodes.delete(id);
    }
    this._entities = [];
    this._uploadMarkers();
    this._skeleton = new Float32Array(0);
    if (this.selectedId && !this._nodes.has(this.selectedId)) this.select(null);
    if (this.demoEnabled) this._ensureDemo();
    this._refreshBadge();
  }

  _destroyGpu(gpu) {
    const gl = this.gl;
    gl.deleteBuffer(gpu.buf);
    gl.deleteBuffer(gpu.ibo);
    gl.deleteBuffer(gpu.lbo);
    gl.deleteVertexArray(gpu.vao);
    if (gpu.nrmLines) {
      gl.deleteBuffer(gpu.nrmLines.buf);
      gl.deleteVertexArray(gpu.nrmLines.vao);
    }
  }

  _userMeshCount() {
    let n = 0;
    for (const node of this._nodes.values()) if (!node.demo) n++;
    return n;
  }

  _ensureDemo() {
    if (this._nodes.has("__demo")) return;
    const mesh = pedestalMesh();
    const trs = identityTransform();
    const gpu = this._meshGpu(mesh);
    const node = {
      id: "__demo",
      kind: "demo",
      name: mesh.name,
      material: mesh.material,
      lod: 0,
      positions: mesh.positions,
      indices: mesh.indices,
      aabb: mesh.aabb,
      ...trs,
      gpu,
      color: [0.58, 0.55, 0.68],
      triangles: Math.floor(mesh.indices.length / 3),
      demo: true,
      matrix: mat4FromTRS(trs.position, trs.rotation, trs.scale),
    };
    this._nodes.set("__demo", node);
    this._refreshBadge();
  }

  _dropDemo() {
    const demo = this._nodes.get("__demo");
    if (!demo) return;
    this._destroyGpu(demo.gpu);
    this._nodes.delete("__demo");
    if (this.selectedId === "__demo") this.selectedId = null;
  }

  _refreshBadge() {
    if (!this.badge) return;
    const users = this._userMeshCount();
    const markers = this._entities.length;
    if (users === 0 && markers === 0) {
      this.badge.hidden = false;
      this.badge.setAttribute("data-vise-badge", "empty");
      this.badge.textContent = "No VMESH1 loaded · calibration grid";
    } else {
      this.badge.hidden = false;
      this.badge.setAttribute("data-vise-badge", "scene");
      this.badge.textContent = `${users} mesh${users === 1 ? "" : "es"} · ${markers} marker${markers === 1 ? "" : "s"}`;
    }
  }

  /**
   * World .zmap entity proxy markers.
   * @param {{id: string, position: number[], archetype?: string}[]} list
   */
  setEntities(list) {
    this._entities = (list || []).map((e) => ({
      id: e.id,
      position: (e.position || [e.x || 0, e.y || 0, e.z || 0]).slice(0, 3),
      archetype: e.archetype || e.type || "entity",
      color: hashColor(e.archetype || e.type || e.id),
    }));
    this._uploadMarkers();
    if (this._entities.length) this._dropDemo();
    else if (this.demoEnabled && this._userMeshCount() === 0) this._ensureDemo();
    this._refreshBadge();
  }

  _uploadMarkers() {
    const gl = this.gl;
    const data = new Float32Array(this._entities.length * 6);
    this._entities.forEach((e, i) => {
      data[i * 6] = e.position[0];
      data[i * 6 + 1] = e.position[1];
      data[i * 6 + 2] = e.position[2];
      data[i * 6 + 3] = e.color[0];
      data[i * 6 + 4] = e.color[1];
      data[i * 6 + 5] = e.color[2];
    });
    gl.bindBuffer(gl.ARRAY_BUFFER, this._markerInstanceBuf);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.DYNAMIC_DRAW);
    this._markerCount = this._entities.length;
    if (!this._markerVaoReady) {
      const vao = this._marker.vao;
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, this._markerInstanceBuf);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 3, gl.FLOAT, false, 24, 0);
      gl.vertexAttribDivisor(2, 1);
      gl.enableVertexAttribArray(3);
      gl.vertexAttribPointer(3, 3, gl.FLOAT, false, 24, 12);
      gl.vertexAttribDivisor(3, 1);
      gl.bindVertexArray(null);
      this._markerVaoReady = true;
    }
  }

  /**
   * Skeleton overlay. Accepts joint list `{position, parent}` or flat xyz pairs.
   */
  setSkeleton(source) {
    if (!source) {
      this._skeleton = new Float32Array(0);
      return;
    }
    if (source instanceof Float32Array) {
      this._skeleton = source;
      this._uploadSkeleton();
      return;
    }
    if (Array.isArray(source) && source.length && Array.isArray(source[0])) {
      const out = [];
      for (const seg of source) {
        const a = seg[0];
        const b = seg[1];
        out.push(a[0], a[1], a[2], 0.95, 0.78, 0.35, b[0], b[1], b[2], 0.98, 0.9, 0.55);
      }
      this._skeleton = new Float32Array(out);
      this._uploadSkeleton();
      return;
    }
    const joints = source.joints || source;
    const out = [];
    for (let i = 0; i < joints.length; i++) {
      const j = joints[i];
      const parent = j.parent;
      if (parent == null || parent < 0 || !joints[parent]) continue;
      const a = joints[parent].position || joints[parent].head;
      const b = j.position || j.head;
      out.push(a[0], a[1], a[2], 0.95, 0.78, 0.35, b[0], b[1], b[2], 0.98, 0.9, 0.55);
    }
    this._skeleton = new Float32Array(out);
    this._uploadSkeleton();
  }

  _uploadSkeleton() {
    const gl = this.gl;
    if (!this._boneVao) {
      this._boneVao = gl.createVertexArray();
      this._boneBuf = gl.createBuffer();
      gl.bindVertexArray(this._boneVao);
      gl.bindBuffer(gl.ARRAY_BUFFER, this._boneBuf);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
      gl.bindVertexArray(null);
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, this._boneBuf);
    gl.bufferData(gl.ARRAY_BUFFER, this._skeleton, gl.DYNAMIC_DRAW);
  }

  getNode(id) {
    return this._nodes.get(id) || null;
  }

  getTransform(id) {
    const node = this._nodes.get(id);
    if (node) {
      return cloneTrs(node);
    }
    const marker = this._entities.find((e) => e.id === id);
    if (!marker) return null;
    const t = identityTransform();
    t.position = marker.position.slice();
    return t;
  }

  setTransform(id, transform) {
    const node = this._nodes.get(id);
    if (node) {
      const next = this._normalizeTransform({
        position: transform.position || node.position,
        rotation: transform.rotation || node.rotation,
        euler: transform.euler,
        scale: transform.scale || node.scale,
      });
      if (transform.rotation && transform.rotation.length === 4) {
        next.rotation = quatNormalize(transform.rotation.slice(0, 4));
        next.euler = quatToEulerXYZ(next.rotation);
      }
      node.position = next.position;
      node.rotation = next.rotation;
      node.euler = next.euler;
      node.scale = next.scale;
      node.matrix = mat4FromTRS(node.position, node.rotation, node.scale);
      return this.getTransform(id);
    }
    const marker = this._entities.find((e) => e.id === id);
    if (marker && transform.position) {
      marker.position = transform.position.slice(0, 3);
      this._uploadMarkers();
      return this.getTransform(id);
    }
    return null;
  }

  select(id) {
    if (id != null && !this._nodes.has(id) && !this._entities.some((e) => e.id === id)) id = null;
    this.selectedId = id;
    if (this.onPick) this.onPick(id);
    return id;
  }

  frameSelection() {
    const id = this.selectedId;
    if (id == null) {
      this.frameAabb([-1, -1, 0], [1, 1, 1.2]);
      return;
    }
    const node = this._nodes.get(id);
    if (node) {
      const world = this._worldAabb(node);
      this.frameAabb(world.min, world.max);
      return;
    }
    const marker = this._entities.find((e) => e.id === id);
    if (marker) {
      const p = marker.position;
      this.frameAabb([p[0] - 0.6, p[1] - 0.6, p[2] - 0.2], [p[0] + 0.6, p[1] + 0.6, p[2] + 1]);
    }
  }

  frameAabb(min, max) {
    const center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, (min[2] + max[2]) * 0.5];
    const extent = Math.max(len3(sub3(max, min)) * 0.5, 0.35);
    const dist = clamp(extent / Math.sin((this.fovDeg * Math.PI) / 360) * 1.15, 0.4, 6000);
    if (this.mode === "orbit") {
      this.target = center;
      this.distance = dist;
    } else {
      this._syncCamera();
      this.flyEye = sub3(center, mul3(this.forward, dist));
    }
    this._syncCamera();
  }

  _worldAabb(node) {
    const min = node.aabb.min;
    const max = node.aabb.max;
    const corners = [
      [min[0], min[1], min[2]],
      [max[0], min[1], min[2]],
      [min[0], max[1], min[2]],
      [max[0], max[1], min[2]],
      [min[0], min[1], max[2]],
      [max[0], min[1], max[2]],
      [min[0], max[1], max[2]],
      [max[0], max[1], max[2]],
    ];
    const wmin = [Infinity, Infinity, Infinity];
    const wmax = [-Infinity, -Infinity, -Infinity];
    for (const c of corners) {
      const w = transformPoint(node.matrix, c);
      for (let i = 0; i < 3; i++) {
        wmin[i] = Math.min(wmin[i], w[i]);
        wmax[i] = Math.max(wmax[i], w[i]);
      }
    }
    return { min: wmin, max: wmax };
  }

  getCameraFrame() {
    return {
      eye: this.eye.slice(),
      right: this.right.slice(),
      up: this.up.slice(),
      forward: this.forward.slice(),
      fov: this.fovDeg,
      aspect: this.canvas.width / Math.max(1, this.canvas.height),
      target: this.target.slice(),
      mode: this.mode,
    };
  }

  getViewProj() {
    return new Float32Array(this._vp);
  }

  get view() {
    return this._view;
  }

  get projection() {
    return this._proj;
  }

  _syncCamera() {
    if (this.mode === "orbit") {
      this.pitch = clamp(this.pitch, -1.45, 1.45);
      this.distance = clamp(this.distance, 0.15, 7000);
      const cp = Math.cos(this.pitch);
      const sp = Math.sin(this.pitch);
      this.eye = [
        this.target[0] + this.distance * cp * Math.sin(this.yaw),
        this.target[1] - this.distance * cp * Math.cos(this.yaw),
        this.target[2] + this.distance * sp,
      ];
      this.forward = norm3(sub3(this.target, this.eye));
    } else {
      this.flyPitch = clamp(this.flyPitch, -1.45, 1.45);
      const cp = Math.cos(this.flyPitch);
      this.forward = norm3([
        Math.sin(this.flyYaw) * cp,
        Math.cos(this.flyYaw) * cp,
        Math.sin(this.flyPitch),
      ]);
      this.eye = this.flyEye.slice();
      this.distance = Math.max(len3(sub3(this.eye, this.target)), 0.5);
    }
    let upRef = [0, 0, 1];
    if (Math.abs(dot3(this.forward, upRef)) > 0.98) upRef = [0, 1, 0];
    this.right = norm3(cross3(this.forward, upRef));
    this.up = norm3(cross3(this.right, this.forward));
  }

  _lookAt(out) {
    const eye = this.eye;
    const zx = -this.forward[0];
    const zy = -this.forward[1];
    const zz = -this.forward[2];
    const xx = this.right[0];
    const xy = this.right[1];
    const xz = this.right[2];
    const yx = this.up[0];
    const yy = this.up[1];
    const yz = this.up[2];
    out[0] = xx;
    out[1] = yx;
    out[2] = zx;
    out[3] = 0;
    out[4] = xy;
    out[5] = yy;
    out[6] = zy;
    out[7] = 0;
    out[8] = xz;
    out[9] = yz;
    out[10] = zz;
    out[11] = 0;
    out[12] = -(xx * eye[0] + xy * eye[1] + xz * eye[2]);
    out[13] = -(yx * eye[0] + yy * eye[1] + yz * eye[2]);
    out[14] = -(zx * eye[0] + zy * eye[1] + zz * eye[2]);
    out[15] = 1;
  }

  _ray(clientX, clientY) {
    const rect = this.canvas.getBoundingClientRect();
    const x = ((clientX - rect.left) / Math.max(rect.width, 1)) * 2 - 1;
    const y = 1 - ((clientY - rect.top) / Math.max(rect.height, 1)) * 2;
    const tan = Math.tan((this.fovDeg * Math.PI) / 360);
    const aspect = rect.width / Math.max(rect.height, 1);
    const dir = norm3(
      add3(add3(mul3(this.right, x * tan * aspect), mul3(this.up, y * tan)), this.forward),
    );
    return { origin: this.eye.slice(), dir };
  }

  _pick(clientX, clientY) {
    const ray = this._ray(clientX, clientY);
    let best = null;
    let bestT = Infinity;
    for (const node of this._nodes.values()) {
      const world = this._worldAabb(node);
      const pad = 0.02;
      const hitA = rayAabb(
        ray.origin,
        ray.dir,
        [world.min[0] - pad, world.min[1] - pad, world.min[2] - pad],
        [world.max[0] + pad, world.max[1] + pad, world.max[2] + pad],
      );
      if (hitA == null || hitA > bestT) continue;
      const t = this._rayMesh(ray, node, bestT);
      if (t != null && t < bestT) {
        bestT = t;
        best = node.id;
      }
    }
    for (const e of this._entities) {
      const t = raySphere(ray.origin, ray.dir, e.position, 0.45);
      if (t != null && t < bestT) {
        bestT = t;
        best = e.id;
      }
    }
    return best;
  }

  _rayMesh(ray, node, limit) {
    const m = node.matrix;
    const pos = node.positions;
    const idx = node.indices;
    const maxTris = Math.min(idx.length / 3, 80000);
    let best = null;
    for (let t = 0; t < maxTris; t++) {
      const i0 = idx[t * 3];
      const i1 = idx[t * 3 + 1];
      const i2 = idx[t * 3 + 2];
      const a = transformPoint(m, [pos[i0 * 3], pos[i0 * 3 + 1], pos[i0 * 3 + 2]]);
      const b = transformPoint(m, [pos[i1 * 3], pos[i1 * 3 + 1], pos[i1 * 3 + 2]]);
      const c = transformPoint(m, [pos[i2 * 3], pos[i2 * 3 + 1], pos[i2 * 3 + 2]]);
      const hit = rayTri(ray.origin, ray.dir, a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]);
      if (hit != null && hit < limit && (best == null || hit < best)) best = hit;
    }
    return best;
  }

  _pointerDown(e) {
    if (this._suppress) return;
    if (e.button === 1 || (e.button === 0 && e.shiftKey)) {
      this._dragging = "pan";
    } else if (e.button === 0 && this.mode === "orbit") {
      this._dragging = "orbit";
    } else if (e.button === 2 && this.mode === "fly") {
      this._dragging = "fly";
    } else if (e.button === 2 && this.mode === "orbit") {
      return;
    } else {
      return;
    }
    this._moved = false;
    this._downX = e.clientX;
    this._downY = e.clientY;
    this._lastX = e.clientX;
    this._lastY = e.clientY;
    this.canvas.setPointerCapture?.(e.pointerId);
  }

  _pointerMove(e) {
    if (!this._dragging) return;
    const dx = e.clientX - this._lastX;
    const dy = e.clientY - this._lastY;
    this._lastX = e.clientX;
    this._lastY = e.clientY;
    if (Math.hypot(e.clientX - this._downX, e.clientY - this._downY) > 3) this._moved = true;
    if (this._dragging === "orbit") {
      this.yaw -= dx * 0.005;
      this.pitch += dy * 0.004;
    } else if (this._dragging === "fly") {
      this.flyYaw -= dx * 0.004;
      this.flyPitch -= dy * 0.0035;
    } else if (this._dragging === "pan") {
      this._syncCamera();
      const k = this.distance * 0.0016;
      const pan = sub3(mul3(this.right, -dx * k), mul3(this.up, -dy * k));
      if (this.mode === "orbit") this.target = add3(this.target, pan);
      else this.flyEye = add3(this.flyEye, pan);
    }
  }

  _pointerUp(e) {
    const was = this._dragging;
    const moved = this._moved;
    this._dragging = null;
    if (e.button === 0 && was === "orbit" && !moved && !this._suppress) {
      const id = this._pick(e.clientX, e.clientY);
      this.select(id);
    }
  }

  _dbl(e) {
    if (this._suppress) return;
    const id = this._pick(e.clientX, e.clientY);
    if (id != null) this.select(id);
    this.frameSelection();
  }

  _wheel(e) {
    e.preventDefault();
    const zoom = Math.exp(e.deltaY * 0.0011);
    if (this.mode === "orbit") this.distance *= zoom;
    else {
      this._syncCamera();
      this.flyEye = add3(this.flyEye, mul3(this.forward, (1 - zoom) * Math.max(this.distance * 0.15, 0.4)));
    }
  }

  _typingTarget(e) {
    const t = e.target;
    if (!t) return false;
    const tag = t.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || t.isContentEditable;
  }

  _key(e) {
    if (this._typingTarget(e) || e.metaKey) return;
    if (e.repeat && ["KeyW", "KeyA", "KeyS", "KeyD", "KeyQ", "KeyE"].includes(e.code) && this.mode === "fly") {
      this._keys.add(e.code);
      return;
    }
    this._shift = e.shiftKey;
    const fly = this.mode === "fly";
    if (fly && ["KeyW", "KeyA", "KeyS", "KeyD", "KeyQ", "KeyE"].includes(e.code)) {
      this._keys.add(e.code);
      e.preventDefault();
      return;
    }
    if (e.code === "KeyP" && !e.repeat) {
      this.setMode(this.mode === "orbit" ? "fly" : "orbit");
      return;
    }
    if (e.code === "KeyF" && !e.repeat) {
      this.frameSelection();
      return;
    }
    if (e.code === "KeyW" && !e.repeat) {
      if (e.__viseGizmo) return;
      this.wireframe = !this.wireframe;
      return;
    }
    if (e.repeat) return;
    if (e.code === "KeyN") this.shading = this.shading === "normals" ? "lit" : "normals";
    else if (e.code === "KeyU") this.shading = this.shading === "uv" ? "lit" : "uv";
    else if (e.code === "KeyL") this.shading = this.shading === "lod" ? "lit" : "lod";
    else if (e.code === "KeyB") this.showBones = !this.showBones;
  }

  _keyUp(e) {
    this._keys.delete(e.code);
    this._shift = e.shiftKey;
  }

  _flyIntegrate(dt) {
    if (this.mode !== "fly" || this._keys.size === 0) return;
    this._syncCamera();
    let speed = 8;
    const distBoost = clamp(this.distance * 0.35, 2, 80);
    speed = Math.max(speed, distBoost);
    if (this._shift) speed *= 4;
    const step = speed * dt;
    let move = [0, 0, 0];
    if (this._keys.has("KeyW")) move = add3(move, this.forward);
    if (this._keys.has("KeyS")) move = sub3(move, this.forward);
    if (this._keys.has("KeyD")) move = add3(move, this.right);
    if (this._keys.has("KeyA")) move = sub3(move, this.right);
    if (this._keys.has("KeyE")) move = add3(move, [0, 0, 1]);
    if (this._keys.has("KeyQ")) move = sub3(move, [0, 0, 1]);
    if (len3(move) < 1e-6) return;
    this.flyEye = add3(this.flyEye, mul3(norm3(move), step));
  }

  _shadingMode() {
    if (this.shading === "unlit") return 1;
    if (this.shading === "normals") return 2;
    if (this.shading === "uv") return 3;
    if (this.shading === "lod") return 4;
    return 0;
  }

  _frame(now) {
    if (!this._alive) return;
    const dt = this._last ? Math.min(0.05, (now - this._last) / 1000) : 0.016;
    this._last = now;
    this._frameMs = this._frameMs ? this._frameMs * 0.85 + dt * 1000 * 0.15 : dt * 1000;
    this._frames++;
    if (!this._fpsStamp) this._fpsStamp = now;
    if (now - this._fpsStamp >= 500) {
      this._fps = (this._frames * 1000) / (now - this._fpsStamp);
      this._frames = 0;
      this._fpsStamp = now;
    }
    this._flyIntegrate(dt);
    this._syncCamera();
    this._draw();
    this._emitHud();
    this._raf = requestAnimationFrame((t) => this._frame(t));
  }

  _draw() {
    const gl = this.gl;
    const w = this.canvas.width;
    const h = this.canvas.height;
    if (w < 1 || h < 1) return;
    gl.viewport(0, 0, w, h);
    const sky = this._sun.sky;
    gl.clearColor(sky[0] * 0.22, sky[1] * 0.22, sky[2] * 0.28, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    perspective((this.fovDeg * Math.PI) / 180, w / h, this.near, this.far, this._proj);
    this._lookAt(this._view);
    mulMat4(this._proj, this._view, this._vp);

    gl.disable(gl.DEPTH_TEST);
    gl.useProgram(this.colorProg);
    gl.uniformMatrix4fv(this._uColor.MVP, false, this._ident);
    gl.uniform1f(this._uColor.alpha, 1);
    gl.bindVertexArray(this._sky.vao);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.DEPTH_TEST);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.uniformMatrix4fv(this._uColor.MVP, false, this._vp);
    gl.uniform1f(this._uColor.alpha, 0.9);
    gl.bindVertexArray(this._grid.vao);
    gl.drawArrays(gl.LINES, 0, this._gridCount);
    gl.disable(gl.BLEND);
    gl.bindVertexArray(null);

    const mode = this._shadingMode();
    gl.useProgram(this.meshProg);
    const u = this._uMesh;
    gl.uniformMatrix4fv(u.VP, false, this._vp);
    gl.uniform1i(u.mode, mode === 4 ? 0 : mode);
    gl.uniform3fv(u.sunDir, this._sun.dir);
    gl.uniform3fv(u.sunCol, this._sun.sun);
    gl.uniform3fv(u.sky, this._sun.sky);
    gl.uniform3fv(u.ground, this._sun.ground);
    gl.uniform3fv(u.cam, this.eye);
    this._triangles = 0;
    gl.enable(gl.CULL_FACE);
    for (const node of this._nodes.values()) {
      gl.uniformMatrix4fv(u.M, false, node.matrix);
      normalMatrix(node.matrix, this._n3);
      gl.uniformMatrix3fv(u.N, false, this._n3);
      const albedo = this.shading === "lod" ? lodColor(node.lod) : node.color;
      const selected = node.id === this.selectedId;
      const tint = selected ? albedo.map((c, i) => Math.min(1, c + (i === 0 ? 0.12 : 0.06))) : albedo;
      gl.uniform3fv(u.albedo, tint);
      if (this.shading === "lod") gl.uniform1i(u.mode, 0);
      else gl.uniform1i(u.mode, mode);
      gl.bindVertexArray(node.gpu.vao);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, node.gpu.ibo);
      gl.drawElements(gl.TRIANGLES, node.gpu.indexCount, gl.UNSIGNED_INT, 0);
      this._triangles += node.triangles;
      if (this.wireframe || node.accent) {
        gl.useProgram(this.flatProg);
        mulMat4(this._vp, node.matrix, this._mvp);
        gl.uniformMatrix4fv(this._uFlat.MVP, false, this._mvp);
        const wc = this.wireframe
          ? (selected ? [0.95, 0.9, 0.62] : [0.55, 0.62, 0.78])
          : [1.0, 0.62, 0.82];
        gl.uniform3fv(this._uFlat.color, wc);
        gl.bindVertexArray(node.gpu.vao);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, node.gpu.lbo);
        gl.drawElements(gl.LINES, node.gpu.lineCount, gl.UNSIGNED_INT, 0);
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, node.gpu.ibo);
        gl.useProgram(this.meshProg);
        gl.uniformMatrix4fv(u.VP, false, this._vp);
        gl.uniform3fv(u.sunDir, this._sun.dir);
        gl.uniform3fv(u.sunCol, this._sun.sun);
        gl.uniform3fv(u.sky, this._sun.sky);
        gl.uniform3fv(u.ground, this._sun.ground);
        gl.uniform3fv(u.cam, this.eye);
      }
      if (this.shading === "normals" && node.gpu.nrmLines) {
        gl.useProgram(this.colorProg);
        mulMat4(this._vp, node.matrix, this._mvp);
        gl.uniformMatrix4fv(this._uColor.MVP, false, this._mvp);
        gl.uniform1f(this._uColor.alpha, 1);
        gl.bindVertexArray(node.gpu.nrmLines.vao);
        gl.drawArrays(gl.LINES, 0, node.gpu.nrmLines.count);
        gl.useProgram(this.meshProg);
        gl.uniformMatrix4fv(u.VP, false, this._vp);
        gl.uniform3fv(u.sunDir, this._sun.dir);
        gl.uniform3fv(u.sunCol, this._sun.sun);
        gl.uniform3fv(u.sky, this._sun.sky);
        gl.uniform3fv(u.ground, this._sun.ground);
        gl.uniform3fv(u.cam, this.eye);
      }
    }

    if (this._markerCount > 0) {
      gl.useProgram(this.markerProg);
      gl.uniformMatrix4fv(this._uMarker.VP, false, this._vp);
      gl.uniform3fv(this._uMarker.sunDir, this._sun.dir);
      gl.uniform3fv(this._uMarker.sky, this._sun.sky);
      gl.bindVertexArray(this._marker.vao);
      gl.drawElementsInstanced(
        gl.TRIANGLES,
        this._marker.indexCount,
        gl.UNSIGNED_INT,
        0,
        this._markerCount,
      );
      this._triangles += this._markerCount * Math.floor(this._marker.indexCount / 3);
    }

    if (this.showAabb) this._drawAabbs();
    if (this.showBones && this._skeleton.length) {
      if (!this._boneVao) this._uploadSkeleton();
      gl.useProgram(this.colorProg);
      gl.uniformMatrix4fv(this._uColor.MVP, false, this._vp);
      gl.uniform1f(this._uColor.alpha, 1);
      gl.bindVertexArray(this._boneVao);
      gl.drawArrays(gl.LINES, 0, this._skeleton.length / 6);
    }
    gl.bindVertexArray(null);
  }

  _drawAabbs() {
    const gl = this.gl;
    const lines = [];
    const pushBox = (min, max, color) => {
      const c = [
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], max[1], min[2]],
        [min[0], max[1], min[2]],
        [min[0], min[1], max[2]],
        [max[0], min[1], max[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
      ];
      const edges = [
        [0, 1], [1, 2], [2, 3], [3, 0],
        [4, 5], [5, 6], [6, 7], [7, 4],
        [0, 4], [1, 5], [2, 6], [3, 7],
      ];
      for (const [a, b] of edges) {
        lines.push(c[a][0], c[a][1], c[a][2], color[0], color[1], color[2]);
        lines.push(c[b][0], c[b][1], c[b][2], color[0], color[1], color[2]);
      }
    };
    for (const node of this._nodes.values()) {
      if (node.demo && node.id !== this.selectedId) continue;
      const world = this._worldAabb(node);
      const col = node.id === this.selectedId ? [0.95, 0.84, 0.4] : [0.45, 0.42, 0.58];
      pushBox(world.min, world.max, col);
    }
    if (!lines.length) return;
    if (!this._aabbDyn) {
      this._aabbDyn = this._colorVao(new Float32Array(lines));
    }
    const glBuf = new Float32Array(lines);
    gl.bindBuffer(gl.ARRAY_BUFFER, this._aabbDyn.buf);
    gl.bufferData(gl.ARRAY_BUFFER, glBuf, gl.DYNAMIC_DRAW);
    this._aabbDyn.count = glBuf.length / 6;
    gl.useProgram(this.colorProg);
    gl.uniformMatrix4fv(this._uColor.MVP, false, this._vp);
    gl.uniform1f(this._uColor.alpha, 1);
    gl.bindVertexArray(this._aabbDyn.vao);
    gl.drawArrays(gl.LINES, 0, this._aabbDyn.count);
  }

  _emitHud() {
    if (!this.onHud) return;
    const flags = [];
    if (this.wireframe) flags.push("wire");
    if (this.showBones) flags.push("bones");
    this.onHud({
      fps: this._fps,
      frameMs: this._frameMs,
      camX: this.eye[0],
      camY: this.eye[1],
      camZ: this.eye[2],
      triangles: this._triangles,
      selectedId: this.selectedId,
      mode: flags.length ? `${this.mode}/${this.shading}+${flags.join("+")}` : `${this.mode}/${this.shading}`,
    });
  }

  dispose() {
    this._alive = false;
    if (this._raf) cancelAnimationFrame(this._raf);
    const c = this.canvas;
    c.removeEventListener("pointerdown", this._onDown);
    c.removeEventListener("pointermove", this._onMove);
    window.removeEventListener("pointerup", this._onUp);
    c.removeEventListener("wheel", this._onWheel);
    c.removeEventListener("contextmenu", this._onCtx);
    c.removeEventListener("dblclick", this._onDbl);
    window.removeEventListener("keydown", this._onKey);
    window.removeEventListener("keyup", this._onKeyUp);
    window.removeEventListener("vise-timecycle", this._onClock);
    window.removeEventListener("resize", this._onResize);
    this._ro?.disconnect();
    this.badge?.remove();
    for (const node of this._nodes.values()) this._destroyGpu(node.gpu);
    this._nodes.clear();
    const gl = this.gl;
    gl.deleteProgram(this.meshProg);
    gl.deleteProgram(this.colorProg);
    gl.deleteProgram(this.flatProg);
    gl.deleteProgram(this.markerProg);
  }
}
