// SPDX-License-Identifier: MIT. Original WebGL2 renderer and orbit camera.
import { Reader } from "./binary.js";
import { el, button, scope, viewRoot } from "./ui.js";
export function decodeMesh(payload) {
  const r = new Reader(payload);
  if (r.text(6) !== "VMESH1" || r.u16() !== 1)
    throw new Error("Invalid VMESH1 header");
  const flags = r.u32();
  if (flags & ~7) throw new Error("Unknown VMESH1 flags");
  const lod = r.u32(),
    name = r.str(),
    material = r.str(),
    count = r.u32();
  const positions = r.floats(count * 3),
    normals = flags & 1 ? r.floats(count * 3) : null,
    uvs = flags & 2 ? r.floats(count * 2) : null;
  let joints = null,
    weights = null;
  if (flags & 4) {
    const raw = r.take(count * 8);
    const d = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
    joints = new Uint16Array(count * 4);
    for (let i = 0; i < joints.length; i++)
      joints[i] = d.getUint16(i * 2, true);
    weights = r.floats(count * 4);
  }
  const n = r.u32();
  if (n * 4 > r.bytes.length - r.offset)
    throw new Error("Invalid mesh index count");
  const indices = new Uint32Array(n);
  for (let i = 0; i < n; i++) {
    indices[i] = r.u32();
    if (indices[i] >= count)
      throw new Error("Mesh index outside vertex buffer");
  }
  const min = Array.from(r.floats(3)),
    max = Array.from(r.floats(3));
  r.done();
  if (!count || !n || n % 3) throw new Error("Mesh has no valid triangles");
  if (min.some((v, i) => v > max[i])) throw new Error("Invalid mesh bounds");
  return {
    name,
    material,
    lod,
    positions,
    normals,
    uvs,
    joints,
    weights,
    indices,
    min,
    max,
    count,
  };
}
const sub = (a, b) => a.map((v, i) => v - b[i]),
  dot = (a, b) => a.reduce((s, v, i) => s + v * b[i], 0),
  cross = (a, b) => [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ],
  normalize = (a) => {
    const n = Math.hypot(...a) || 1;
    return a.map((v) => v / n);
  };
function multiply(a, b) {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++)
    for (let r = 0; r < 4; r++)
      for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return o;
}
function camera(eye, target, aspect, near, far) {
  const z = normalize(sub(eye, target)),
    x = normalize(cross([0, 0, 1], z)),
    y = cross(z, x);
  const view = new Float32Array([
    x[0],
    y[0],
    z[0],
    0,
    x[1],
    y[1],
    z[1],
    0,
    x[2],
    y[2],
    z[2],
    0,
    -dot(x, eye),
    -dot(y, eye),
    -dot(z, eye),
    1,
  ]);
  const f = 1 / Math.tan(Math.PI / 8);
  const p = new Float32Array([
    f / aspect,
    0,
    0,
    0,
    0,
    f,
    0,
    0,
    0,
    0,
    (far + near) / (near - far),
    -1,
    0,
    0,
    (2 * far * near) / (near - far),
    0,
  ]);
  return multiply(p, view);
}
function buildNormals(mesh) {
  if (mesh.normals) return mesh.normals;
  const n = new Float32Array(mesh.positions.length),
    p = mesh.positions;
  for (let i = 0; i < mesh.indices.length; i += 3) {
    const ids = Array.from(mesh.indices.subarray(i, i + 3)),
      a = ids.map((j) => Array.from(p.subarray(j * 3, j * 3 + 3))),
      v = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    ids.forEach((j) => v.forEach((x, k) => (n[j * 3 + k] += x)));
  }
  for (let i = 0; i < n.length; i += 3)
    n.set(normalize(Array.from(n.subarray(i, i + 3))), i);
  return n;
}
export function mount(ctx) {
  const root = viewRoot("model_view"),
    life = scope(root),
    canvas = el("canvas");
  canvas.id = "gl";
  canvas.tabIndex = 0;
  canvas.setAttribute(
    "aria-label",
    "3D model. Drag to orbit, right-drag to pan, wheel to zoom.",
  );
  const hud = el("div");
  hud.id = "hud";
  hud.append(el("strong", "", ctx.asset.name), el("span", "", "Loading mesh…"));
  const message = el("div", "notice model-message");
  message.hidden = true;
  const hint = el(
    "div",
    "model-hint",
    "LMB orbit · RMB / Shift pan · Wheel zoom · F frame",
  );
  const toolbar = el("div", "vp-toolbar"),
    mode = el("select");
  mode.setAttribute("aria-label", "Render mode");
  ["Lit", "Clay", "Wireframe"].forEach((v) => {
    const o = el("option", "", v);
    o.value = v;
    mode.append(o);
  });
  let mesh,
    gl,
    program,
    vao,
    indexBuffer,
    wireBuffer,
    gridVao,
    boundsVao,
    frameId = 0,
    radius = 1,
    target = [0, 0, 0],
    distance = 4,
    yaw = 0.8,
    pitch = 0.4,
    turntable = false,
    grid = true,
    bounds = false,
    drag = null,
    lastTime = 0;
  const resources = [];
  const control = [];
  const frame = button("Frame", () => {
    if (mesh) {
      target = mesh.min.map((v, i) => (v + mesh.max[i]) / 2);
      distance = radius * 3.1;
      yaw = 0.8;
      pitch = 0.4;
    }
  });
  const boundsBtn = button("Bounds", () => {
    bounds = !bounds;
    boundsBtn.setAttribute("aria-pressed", String(bounds));
  });
  boundsBtn.setAttribute("aria-pressed", "false");
  const gridBtn = button("Grid", () => {
    grid = !grid;
    gridBtn.setAttribute("aria-pressed", String(grid));
  });
  gridBtn.setAttribute("aria-pressed", "true");
  const turnBtn = button("Turntable", () => {
    turntable = !turntable;
    turnBtn.setAttribute("aria-pressed", String(turntable));
  });
  turnBtn.setAttribute("aria-pressed", "false");
  const exportBtn = button(
    "Export GLB",
    () =>
      ctx.run(async () => {
        const result = await ctx.invoke("export_mesh_glb", {
          sourcePath: ctx.asset.path,
          outPath: null,
        });
        ctx.log(
          result.saved
            ? `Exported ${result.path || ctx.asset.name}`
            : "Export canceled",
        );
      }),
    "accent",
  );
  toolbar.append(
    frame,
    mode,
    boundsBtn,
    gridBtn,
    turnBtn,
    exportBtn,
    button("Open Model", ctx.pickModel),
  );
  control.push(frame, mode, boundsBtn, gridBtn, turnBtn, exportBtn);
  control.forEach((b) => (b.disabled = true));
  root.append(canvas, hud, message, hint, toolbar);
  ctx.stage.append(root);
  function fail(error) {
    if (!life.alive) return;
    message.textContent = String(error.message || error);
    message.hidden = false;
    message.classList.add("error");
    ctx.log(message.textContent);
    hud.lastChild.textContent = "Mesh unavailable";
  }
  function compile(type, source) {
    const s = gl.createShader(type);
    gl.shaderSource(s, source);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS))
      throw new Error(gl.getShaderInfoLog(s));
    resources.push(() => gl.deleteShader(s));
    return s;
  }
  function buffer(data, target = gl.ARRAY_BUFFER) {
    const b = gl.createBuffer();
    gl.bindBuffer(target, b);
    gl.bufferData(target, data, gl.STATIC_DRAW);
    resources.push(() => gl.deleteBuffer(b));
    return b;
  }
  function makeVao(positions, normals) {
    const v = gl.createVertexArray();
    gl.bindVertexArray(v);
    buffer(positions);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    if (normals) {
      buffer(normals);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 0, 0);
    } else {
      gl.disableVertexAttribArray(1);
      gl.vertexAttrib3f(1, 0, 0, 1);
    }
    resources.push(() => gl.deleteVertexArray(v));
    return v;
  }
  function init() {
    gl = canvas.getContext("webgl2", { antialias: true, alpha: false });
    if (!gl)
      throw new Error(
        "WebGL2 is unavailable on this device. Geometry was decoded successfully.",
      );
    program = gl.createProgram();
    resources.push(() => gl.deleteProgram(program));
    gl.attachShader(
      program,
      compile(
        gl.VERTEX_SHADER,
        `#version 300 es
layout(location=0) in vec3 position;layout(location=1) in vec3 normal;uniform mat4 mvp;out vec3 n;void main(){n=normal;gl_Position=mvp*vec4(position,1.0);}`,
      ),
    );
    gl.attachShader(
      program,
      compile(
        gl.FRAGMENT_SHADER,
        `#version 300 es
precision highp float;in vec3 n;uniform vec3 color;uniform int lit;out vec4 result;void main(){float l=lit==1?.28+.72*max(dot(normalize(n),normalize(vec3(.5,-.6,1.0))),0.0):1.0;result=vec4(color*l,1.0);}`,
      ),
    );
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS))
      throw new Error(gl.getProgramInfoLog(program));
    gl.useProgram(program);
    vao = makeVao(mesh.positions, buildNormals(mesh));
    indexBuffer = buffer(mesh.indices, gl.ELEMENT_ARRAY_BUFFER);
    const wires = new Uint32Array(mesh.indices.length * 2);
    for (let i = 0; i < mesh.indices.length; i += 3) {
      const [a, b, c] = mesh.indices.subarray(i, i + 3);
      wires.set([a, b, b, c, c, a], i * 2);
    }
    wireBuffer = buffer(wires, gl.ELEMENT_ARRAY_BUFFER);
    const floor = mesh.min[2],
      cx = (mesh.min[0] + mesh.max[0]) / 2,
      cy = (mesh.min[1] + mesh.max[1]) / 2,
      step = radius / 5,
      lines = [];
    for (let i = -10; i <= 10; i++) {
      lines.push(
        cx + i * step,
        cy - 10 * step,
        floor,
        cx + i * step,
        cy + 10 * step,
        floor,
        cx - 10 * step,
        cy + i * step,
        floor,
        cx + 10 * step,
        cy + i * step,
        floor,
      );
    }
    gridVao = makeVao(new Float32Array(lines));
    const p = [];
    for (let i = 0; i < 8; i++)
      p.push([
        i & 1 ? mesh.max[0] : mesh.min[0],
        i & 2 ? mesh.max[1] : mesh.min[1],
        i & 4 ? mesh.max[2] : mesh.min[2],
      ]);
    const b = [];
    for (let i = 0; i < 8; i++)
      for (const bit of [1, 2, 4])
        if (!(i & bit)) b.push(...p[i], ...p[i | bit]);
    boundsVao = makeVao(new Float32Array(b));
    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
  }
  function render(time) {
    if (!life.alive || !gl || !program) return;
    const dt = lastTime ? Math.min((time - lastTime) / 1000, 0.1) : 0;
    lastTime = time;
    if (turntable) yaw += dt * 0.4;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr)),
      h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.055, 0.052, 0.085, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.useProgram(program);
    const eye = [
      target[0] + distance * Math.cos(pitch) * Math.cos(yaw),
      target[1] + distance * Math.cos(pitch) * Math.sin(yaw),
      target[2] + distance * Math.sin(pitch),
    ];
    gl.uniformMatrix4fv(
      gl.getUniformLocation(program, "mvp"),
      false,
      camera(
        eye,
        target,
        w / h,
        Math.max(radius * 0.001, distance / 10000),
        Math.max(radius * 1000, distance * 10),
      ),
    );
    const color = gl.getUniformLocation(program, "color"),
      lit = gl.getUniformLocation(program, "lit");
    gl.uniform1i(lit, 0);
    if (grid) {
      gl.bindVertexArray(gridVao);
      gl.uniform3f(color, 0.18, 0.17, 0.23);
      gl.drawArrays(gl.LINES, 0, 84);
    }
    gl.bindVertexArray(vao);
    gl.uniform3f(color, 0.78, 0.76, 0.83);
    gl.uniform1i(lit, mode.value === "Wireframe" ? 0 : 1);
    if (mode.value === "Lit") gl.uniform3f(color, 0.87, 0.64, 0.73);
    if (mode.value === "Wireframe") {
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, wireBuffer);
      gl.drawElements(gl.LINES, mesh.indices.length * 2, gl.UNSIGNED_INT, 0);
    } else {
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indexBuffer);
      gl.drawElements(gl.TRIANGLES, mesh.indices.length, gl.UNSIGNED_INT, 0);
    }
    if (bounds) {
      gl.bindVertexArray(boundsVao);
      gl.uniform1i(lit, 0);
      gl.uniform3f(color, 1, 0.46, 0.67);
      gl.drawArrays(gl.LINES, 0, 24);
    }
    frameId = window.requestAnimationFrame(render);
  }
  life.on(canvas, "contextmenu", (e) => e.preventDefault());
  life.on(canvas, "pointerdown", (e) => {
    canvas.focus();
    drag = { x: e.clientX, y: e.clientY, pan: e.button === 2 || e.shiftKey };
    canvas.setPointerCapture?.(e.pointerId);
  });
  life.on(canvas, "pointermove", (e) => {
    if (!drag || !mesh) return;
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y;
    drag.x = e.clientX;
    drag.y = e.clientY;
    if (drag.pan) {
      const k = distance / (canvas.clientHeight || 600);
      target[0] +=
        (-Math.sin(yaw) * dx + Math.cos(yaw) * Math.sin(pitch) * dy) * k;
      target[1] +=
        (Math.cos(yaw) * dx + Math.sin(yaw) * Math.sin(pitch) * dy) * k;
      target[2] += Math.cos(pitch) * dy * k;
    } else {
      yaw -= dx * 0.007;
      pitch = Math.max(-1.5, Math.min(1.5, pitch + dy * 0.007));
    }
  });
  life.on(canvas, "pointerup", () => (drag = null));
  life.on(canvas, "pointercancel", () => (drag = null));
  life.on(canvas, "lostpointercapture", () => (drag = null));
  life.on(
    canvas,
    "wheel",
    (e) => {
      e.preventDefault();
      distance = Math.min(
        radius * 10000,
        Math.max(radius * 0.03, distance * Math.exp(e.deltaY * 0.001)),
      );
    },
    { passive: false },
  );
  life.on(canvas, "keydown", (e) => {
    if (e.key.toLowerCase() === "f") {
      e.preventDefault();
      frame.click();
    }
  });
  life.add(() => {
    window.cancelAnimationFrame(frameId);
    if (gl) {
      resources.reverse().forEach((dispose) => dispose());
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    }
    mesh = null;
  });
  life.ready = (async () => {
    try {
      const payload = await ctx.invoke("load_mesh_vmesh1", {
        path: ctx.asset.path,
      });
      if (!life.alive) return;
      mesh = decodeMesh(payload);
      radius = Math.max(
        0.001,
        Math.hypot(...mesh.min.map((v, i) => mesh.max[i] - v)) / 2,
      );
      target = mesh.min.map((v, i) => (v + mesh.max[i]) / 2);
      distance = radius * 3.1;
      hud.lastChild.textContent = `${mesh.count.toLocaleString()} verts · ${(mesh.indices.length / 3).toLocaleString()} tris · 1 submesh`;
      hud.append(el("div", "", `${mesh.material} · LOD ${mesh.lod}`));
      if (/\.(zdr|zdd|zft)$/i.test(ctx.asset.path)) {
        message.textContent =
          "Drawable bounds preview. The current backend extracts bounds, not surface geometry. GLB export contains these bounds.";
        message.hidden = false;
      }
      init();
      control.forEach((b) => (b.disabled = false));
      frameId = window.requestAnimationFrame(render);
      ctx.log(
        `Loaded ${ctx.asset.name} · ${mesh.count.toLocaleString()} vertices`,
      );
    } catch (e) {
      fail(e);
    }
  })();
  return life;
}
