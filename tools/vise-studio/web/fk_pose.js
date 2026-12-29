// SPDX-License-Identifier: MIT. Z-up FK with multi-keyframe animation timeline & .zcd compiler.
import { el, button, copy } from "./ui.js";
export const pedBones = [
  ["SKEL_ROOT", 0, -1, [0, 0, 0]],
  ["SKEL_Pelvis", 11816, 0, [0, 0, 0.95]],
  ["SKEL_Spine0", 23553, 1, [0, 0, 0.12]],
  ["SKEL_Spine1", 24816, 2, [0, 0, 0.13]],
  ["SKEL_Spine2", 24817, 3, [0, 0, 0.13]],
  ["SKEL_Spine3", 24818, 4, [0, 0, 0.13]],
  ["SKEL_Neck_1", 39317, 5, [0, 0, 0.14]],
  ["SKEL_Head", 31086, 6, [0, 0, 0.16]],
  ["SKEL_L_UpperArm", 45509, 5, [0.18, 0, 0.04]],
  ["SKEL_L_Forearm", 61163, 8, [0.29, 0, 0]],
  ["SKEL_L_Hand", 18905, 9, [0.25, 0, 0]],
  ["SKEL_R_UpperArm", 40269, 5, [-0.18, 0, 0.04]],
  ["SKEL_R_Forearm", 28252, 11, [-0.29, 0, 0]],
  ["SKEL_R_Hand", 57005, 12, [-0.25, 0, 0]],
  ["SKEL_L_Thigh", 58271, 1, [0.11, 0, -0.07]],
  ["SKEL_L_Calf", 63931, 14, [0, 0, -0.43]],
  ["SKEL_L_Foot", 14201, 15, [0, 0, -0.4]],
  ["SKEL_R_Thigh", 51826, 1, [-0.11, 0, -0.07]],
  ["SKEL_R_Calf", 36864, 17, [0, 0, -0.43]],
  ["SKEL_R_Foot", 52301, 18, [0, 0, -0.4]],
];
const mul = (a, b) => [
  a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
  a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
  a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
  a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
];
const rotate = (q, v) =>
  mul(mul(q, [...v, 0]), [-q[0], -q[1], -q[2], q[3]]).slice(0, 3);
function quaternion(b) {
  const [x, y, z] = b.rotDeg.map((v) => (v * Math.PI) / 360),
    q = mul(
      mul([0, 0, Math.sin(z), Math.cos(z)], [0, Math.sin(y), 0, Math.cos(y)]),
      [Math.sin(x), 0, 0, Math.cos(x)],
    );
  if (q[3] < 0) for (let i = 0; i < 4; i++) q[i] *= -1;
  const angle = Math.acos(Math.min(1, q[3])),
    s = Math.sin(angle);
  return s < 1e-8
    ? [0, 0, 0, 1]
    : [
        ...q.slice(0, 3).map((v) => (v * Math.sin(angle * b.weight)) / s),
        Math.cos(angle * b.weight),
      ];
}
function blankBones() {
  return pedBones.map((b) => ({
    boneId: b[1],
    rotDeg: [0, 0, 0],
    scale: 1,
    weight: 1,
  }));
}
export function mountPose(ctx, host, inspector, life) {
  const list = el("div", "fk-bones pane-scroll"),
    center = el("div", "fk-center"),
    tools = el("div", "anim-toolbar"),
    surface = el("div", "fk-surface"),
    canvas = el("canvas", "fk-canvas"),
    timeline = el("div", "fk-timeline"),
    preview = el("pre", "fk-luau"),
    message = el(
      "p",
      "muted",
      "Drag to orbit · Click a joint or bone to select · Keyframes export as animated add-on .zcd",
    ),
    name = el("input");
  canvas.setAttribute("aria-label", "Interactive 3D ped skeleton");
  name.value = "fk_pose";
  name.setAttribute("aria-label", "Pose script name");
  name.maxLength = 80;

  let bones = blankBones();
  let totalFrames = 45,
    fps = 30,
    currentFrame = 0,
    playing = false,
    playLast = 0,
    playRaf = 0;
  let keyframes = [{ frame: 0, bones: structuredClone(bones) }];
  let selected = 8,
    yaw = 0.3,
    elevation = 0.12,
    drag = null,
    projected = [],
    positions = [],
    revision = 0;
  const safe = (fn) => () => ctx.run(fn);

  function saveCurrentKeyframe() {
    const f = Math.round(currentFrame);
    const existing = keyframes.find((k) => k.frame === f);
    if (existing) existing.bones = structuredClone(bones);
    else {
      keyframes.push({ frame: f, bones: structuredClone(bones) });
      keyframes.sort((a, b) => a.frame - b.frame);
    }
    renderTimeline();
  }
  function sampleFrame(frameVal) {
    if (!keyframes.length) return blankBones();
    if (keyframes.length === 1 || frameVal <= keyframes[0].frame)
      return structuredClone(keyframes[0].bones);
    const last = keyframes[keyframes.length - 1];
    if (frameVal >= last.frame) return structuredClone(last.bones);
    for (let i = 0; i < keyframes.length - 1; i++) {
      const a = keyframes[i],
        b = keyframes[i + 1];
      if (frameVal >= a.frame && frameVal <= b.frame) {
        const t = (frameVal - a.frame) / Math.max(1, b.frame - a.frame);
        return a.bones.map((ba, idx) => {
          const bb = b.bones[idx] || ba;
          return {
            boneId: ba.boneId,
            rotDeg: [0, 1, 2].map(
              (c) => ba.rotDeg[c] + (bb.rotDeg[c] - ba.rotDeg[c]) * t,
            ),
            scale: ba.scale + (bb.scale - ba.scale) * t,
            weight: ba.weight + (bb.weight - ba.weight) * t,
          };
        });
      }
    }
    return structuredClone(keyframes[0].bones);
  }
  function seekFrame(f) {
    currentFrame = Math.max(0, Math.min(totalFrames - 1, Math.round(f)));
    bones = sampleFrame(currentFrame);
    scrubber.value = String(currentFrame);
    frameReadout.textContent = `Frame ${currentFrame}/${totalFrames - 1} · ${keyframes.length} keys`;
    inspect();
    draw();
    ctx.run(generate);
  }

  async function build() {
    return ctx.invoke("studio_build_fk_pose_luau", {
      bones: structuredClone(bones),
    });
  }
  async function generate() {
    const id = ++revision;
    const code = await build();
    if (life.alive && id === revision) preview.textContent = code;
  }
  function changed() {
    saveCurrentKeyframe();
    draw();
    ctx.run(generate);
  }
  function preset(label) {
    playing = false;
    playBtn.textContent = "Play";
    playBtn.setAttribute("aria-pressed", "false");
    const make = (mut) => {
      const b = blankBones();
      mut(b);
      return b;
    };
    if (label === "Reset T-Pose") {
      totalFrames = 30;
      keyframes = [{ frame: 0, bones: blankBones() }];
    } else if (label === "Wave") {
      totalFrames = 60;
      keyframes = [
        {
          frame: 0,
          bones: make((b) => {
            b[11].rotDeg = [0, 25, 0];
            b[12].rotDeg = [0, 100, -15];
          }),
        },
        {
          frame: 20,
          bones: make((b) => {
            b[11].rotDeg = [0, 30, 10];
            b[12].rotDeg = [0, 105, 25];
            b[13].rotDeg = [0, 0, 20];
          }),
        },
        {
          frame: 40,
          bones: make((b) => {
            b[11].rotDeg = [0, 25, -8];
            b[12].rotDeg = [0, 95, -25];
            b[13].rotDeg = [0, 0, -20];
          }),
        },
        {
          frame: 59,
          bones: make((b) => {
            b[11].rotDeg = [0, 25, 0];
            b[12].rotDeg = [0, 100, -15];
          }),
        },
      ];
    } else if (label === "Hands Up") {
      totalFrames = 30;
      keyframes = [
        {
          frame: 0,
          bones: make((b) => {
            b[8].rotDeg = [0, -80, 0];
            b[11].rotDeg = [0, 80, 0];
          }),
        },
      ];
    } else if (label === "Salute") {
      totalFrames = 45;
      keyframes = [
        {
          frame: 0,
          bones: make((b) => {
            b[11].rotDeg = [0, 45, -25];
            b[12].rotDeg = [0, 100, -45];
          }),
        },
        {
          frame: 24,
          bones: make((b) => {
            b[11].rotDeg = [0, 48, -28];
            b[12].rotDeg = [0, 106, -50];
            b[13].rotDeg = [0, 0, -10];
          }),
        },
        {
          frame: 44,
          bones: make((b) => {
            b[11].rotDeg = [0, 45, -25];
            b[12].rotDeg = [0, 100, -45];
          }),
        },
      ];
    }
    scrubber.max = String(totalFrames - 1);
    currentFrame = 0;
    bones = structuredClone(keyframes[0].bones);
    renderTimeline();
    inspect();
    draw();
    ctx.run(generate);
  }

  for (const label of ["Reset T-Pose", "Wave", "Hands Up", "Salute"])
    tools.append(button(label, () => preset(label)));
  tools.append(
    el("span", "anim-sep"),
    name,
    button(
      "Export .zcd",
      safe(async () => {
        const res = await ctx.invoke("studio_export_zcd_from_pose", {
          name: name.value,
          bones: structuredClone(bones),
          fps,
          totalFrames,
          keyframes: structuredClone(keyframes),
        });
        if (life.alive && res.saved)
          message.textContent = `Exported add-on ${res.filename} (${res.byteSize} bytes · ${keyframes.length} keys)`;
      }),
    ),
    button(
      "Stage Add-on .zcd",
      safe(async () => {
        const staged = await ctx.invoke("studio_stage_addon_zcd_from_pose", {
          name: name.value,
          bones: structuredClone(bones),
          fps,
          totalFrames,
          keyframes: structuredClone(keyframes),
        });
        await ctx.refreshStaged();
        if (life.alive)
          message.textContent = `Non-replacing add-on ${staged.target} staged (${keyframes.length} keys)`;
      }),
      "accent",
    ),
    el("span", "anim-sep"),
    button(
      "Push Live",
      safe(async () => {
        const result = await ctx.invoke("studio_anim_live_sync", {
          action: "eval",
          payload: { code: await build() },
        });
        if (life.alive)
          message.textContent = result.reachable
            ? "Pose sent to DevBridge"
            : result.message || "DevBridge offline";
      }),
    ),
    button(
      "Copy Luau",
      safe(async () => copy(await build())),
    ),
    button(
      "Stage Pose Script",
      safe(async () => {
        await ctx.invoke("studio_stage_fk_pose", {
          name: name.value,
          bones: structuredClone(bones),
        });
        await ctx.refreshStaged();
        if (life.alive)
          message.textContent = `scripts/${name.value}.luau staged`;
      }),
    ),
  );

  // Keyframe Timeline bar
  const playBtn = button("Play", () => {
      playing = !playing;
      playBtn.textContent = playing ? "Pause" : "Play";
      playBtn.setAttribute("aria-pressed", String(playing));
      playLast = performance.now();
    }),
    addKeyBtn = button("+ Keyframe", () => {
      saveCurrentKeyframe();
      ctx.toast(`Saved keyframe at frame ${Math.round(currentFrame)}`);
    }),
    delKeyBtn = button("Delete Key", () => {
      if (keyframes.length <= 1) return;
      const f = Math.round(currentFrame);
      keyframes = keyframes.filter((k) => k.frame !== f);
      if (!keyframes.length)
        keyframes = [{ frame: 0, bones: structuredClone(bones) }];
      bones = sampleFrame(currentFrame);
      renderTimeline();
      inspect();
      draw();
    }),
    scrubber = el("input"),
    frameReadout = el("span", "mono muted"),
    keyTrack = el("div", "fk-key-pills");
  scrubber.type = "range";
  scrubber.min = "0";
  scrubber.max = String(totalFrames - 1);
  scrubber.value = "0";
  scrubber.setAttribute("aria-label", "Animation frame scrubber");
  scrubber.oninput = () => {
    playing = false;
    playBtn.textContent = "Play";
    playBtn.setAttribute("aria-pressed", "false");
    seekFrame(Number(scrubber.value));
  };
  timeline.append(playBtn, addKeyBtn, delKeyBtn, scrubber, frameReadout, keyTrack);
  function renderTimeline() {
    frameReadout.textContent = `Frame ${Math.round(currentFrame)}/${totalFrames - 1} · ${keyframes.length} keys`;
    keyTrack.replaceChildren();
    for (const kf of keyframes) {
      const pill = button(`f${kf.frame}`, () => seekFrame(kf.frame), "fk-key-pill");
      pill.classList.toggle("active", kf.frame === Math.round(currentFrame));
      keyTrack.append(pill);
    }
  }
  renderTimeline();

  function tickPlay(now) {
    if (!life.alive) return;
    if (playing && !host.hidden) {
      const dt = Math.min(0.1, (now - (playLast || now)) / 1000);
      playLast = now;
      currentFrame = (currentFrame + dt * fps) % totalFrames;
      bones = sampleFrame(currentFrame);
      scrubber.value = String(Math.round(currentFrame));
      frameReadout.textContent = `Frame ${Math.round(currentFrame)}/${totalFrames - 1} · ${keyframes.length} keys`;
      draw();
    } else {
      playLast = now;
    }
    playRaf = requestAnimationFrame(tickPlay);
  }
  playRaf = requestAnimationFrame(tickPlay);

  surface.append(canvas);
  center.append(tools, surface, timeline, message, preview);
  host.append(list, center);
  const rows = pedBones.map((b, i) => {
    const row = button(b[0], () => select(i), "model-row");
    row.dataset.boneId = b[1];
    row.append(el("small", "muted", b[1]));
    list.append(row);
    return row;
  });
  function select(i) {
    selected = i;
    inspect();
    draw();
  }
  function inspect() {
    if (host.hidden || !life.alive) return;
    rows.forEach((r, i) => r.classList.toggle("selected", i === selected));
    inspector.hidden = false;
    inspector.replaceChildren(
      el("div", "eyebrow", "FK BONE INSPECTOR"),
      el("h2", "", pedBones[selected][0]),
      el(
        "p",
        "muted",
        `Bone ID ${bones[selected].boneId} · Frame ${Math.round(currentFrame)}/${totalFrames - 1}`,
      ),
    );
    for (const [label, axis, min, max, step] of [
      ["Pitch", 1, -180, 180, 1],
      ["Yaw", 2, -180, 180, 1],
      ["Roll", 0, -180, 180, 1],
      ["Scale", "scale", 0.1, 3, 0.01],
      ["Weight", "weight", 0, 1, 0.01],
    ]) {
      const row = el("label", "anim-field fk-field"),
        input = el("input"),
        output = el("output"),
        b = bones[selected];
      input.type = "range";
      input.min = min;
      input.max = max;
      input.step = step;
      input.value = typeof axis === "number" ? Math.round(b.rotDeg[axis]) : b[axis];
      output.value = input.value + (typeof axis === "number" ? "°" : "");
      input.setAttribute("aria-label", label);
      input.oninput = () => {
        const value = Number(input.value);
        if (typeof axis === "number") b.rotDeg[axis] = value;
        else b[axis] = value;
        output.value = input.value + (typeof axis === "number" ? "°" : "");
        changed();
      };
      row.append(el("span", "", label), input, output);
      inspector.append(row);
    }
    inspector.append(
      button("Reset Bone", () => {
        bones[selected].rotDeg = [0, 0, 0];
        bones[selected].scale = 1;
        bones[selected].weight = 1;
        inspect();
        changed();
      }),
      el(
        "p",
        "muted",
        "Move the timeline scrubber and adjust bones to add keyframes. Export .zcd compiles all frames with smooth slerp interpolation.",
      ),
    );
  }
  function draw() {
    if (host.hidden || !life.alive) return;
    const w = surface.clientWidth,
      h = surface.clientHeight;
    if (!w || !h) return;
    const dpr = Math.min(2, devicePixelRatio || 1);
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    const g = canvas.getContext("2d");
    g.scale(dpr, dpr);
    g.fillStyle = "#0b0c18";
    g.fillRect(0, 0, w, h);
    const project = ([x, y, z]) => {
      const a = x * Math.cos(yaw) - y * Math.sin(yaw),
        b = x * Math.sin(yaw) + y * Math.cos(yaw),
        v = (z - 0.95) * Math.cos(elevation) - b * Math.sin(elevation),
        depth = b * Math.cos(elevation) + (z - 0.95) * Math.sin(elevation),
        k = (Math.min(w / 2.2, h / 2.15) * 4) / (4 + depth);
      return [w / 2 + a * k, h / 2 - v * k, depth];
    };
    g.strokeStyle = "#202238";
    g.lineWidth = 1;
    for (let n = -5; n <= 5; n++)
      for (const axis of [0, 1]) {
        const a = project(axis ? [n * 0.25, -1.25, 0] : [-1.25, n * 0.25, 0]),
          b = project(axis ? [n * 0.25, 1.25, 0] : [1.25, n * 0.25, 0]);
        g.beginPath();
        g.moveTo(...a.slice(0, 2));
        g.lineTo(...b.slice(0, 2));
        g.stroke();
      }
    const transforms = [];
    positions = pedBones.map((b, i) => {
      const parent = transforms[b[2]],
        pose = bones[i],
        q = quaternion(pose),
        offset = parent
          ? rotate(
              parent.q,
              b[3].map((v) => v * parent.scale),
            )
          : b[3],
        p = offset.map((v, k) => v + (parent?.p[k] || 0));
      transforms[i] = {
        p,
        q: parent ? mul(parent.q, q) : q,
        scale: (parent?.scale || 1) * (1 + (pose.scale - 1) * pose.weight),
      };
      return p;
    });
    projected = positions.map(project);
    for (let i = 1; i < pedBones.length; i++) {
      g.strokeStyle = i === selected ? "#fff" : "#58e5ee";
      g.lineWidth = i === selected ? 5 : 3;
      g.beginPath();
      g.moveTo(...projected[pedBones[i][2]].slice(0, 2));
      g.lineTo(...projected[i].slice(0, 2));
      g.stroke();
    }
    for (let i = 0; i < transforms.length; i++) {
      const t = transforms[i],
        endpoint = project(
          rotate(t.q, [0, -0.07 * t.scale, 0]).map((v, k) => v + t.p[k]),
        );
      g.strokeStyle = i === selected ? "#fff" : "#a35d9f";
      g.lineWidth = 2;
      g.beginPath();
      g.moveTo(...projected[i].slice(0, 2));
      g.lineTo(...endpoint.slice(0, 2));
      g.stroke();
    }
    [...projected.keys()]
      .sort((a, b) => projected[b][2] - projected[a][2])
      .forEach((i) => {
        g.fillStyle = i === selected ? "#fff" : "#fa55bd";
        g.beginPath();
        g.arc(
          projected[i][0],
          projected[i][1],
          i === selected ? 6 : 4,
          0,
          Math.PI * 2,
        );
        g.fill();
      });
    canvas.dataset.selected = String(bones[selected].boneId);
    canvas.dataset.positions = JSON.stringify(positions);
  }
  life.on(canvas, "pointerdown", (e) => {
    drag = { x: e.clientX, y: e.clientY, yaw, elevation, moved: false };
    canvas.setPointerCapture(e.pointerId);
  });
  life.on(canvas, "pointermove", (e) => {
    if (!drag) return;
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y;
    if (Math.hypot(dx, dy) > 3) drag.moved = true;
    if (drag.moved) {
      yaw = drag.yaw + dx * 0.008;
      elevation = Math.max(-1.2, Math.min(1.2, drag.elevation + dy * 0.008));
      draw();
    }
  });
  life.on(canvas, "pointerup", (e) => {
    if (drag && !drag.moved) {
      const r = canvas.getBoundingClientRect(),
        x = e.clientX - r.left,
        y = e.clientY - r.top;
      let best = 12,
        index = -1;
      projected.forEach((p, i) => {
        const d = Math.hypot(x - p[0], y - p[1]);
        if (d < best) {
          best = d;
          index = i;
        }
      });
      if (index < 0) {
        best = 12;
        projected.forEach((p, i) => {
          const a = projected[pedBones[i][2]] || p,
            dx = p[0] - a[0],
            dy = p[1] - a[1],
            t = Math.max(
              0,
              Math.min(
                1,
                ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy || 1),
              ),
            ),
            distance = Math.hypot(x - a[0] - t * dx, y - a[1] - t * dy);
          if (distance < best) {
            best = distance;
            index = i;
          }
        });
      }
      if (index >= 0) select(index);
    }
    drag = null;
  });
  life.on(canvas, "pointercancel", () => {
    drag = null;
  });
  const observer = new ResizeObserver(draw);
  observer.observe(surface);
  life.add(() => {
    ++revision;
    playing = false;
    cancelAnimationFrame(playRaf);
    observer.disconnect();
  });
  return {
    activate() {
      inspect();
      draw();
      ctx.run(generate);
    },
  };
}
