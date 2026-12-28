// SPDX-License-Identifier: MIT
// Dependency-free headless Edge/Chromium smoke and screenshot suite.
import { createServer } from "node:http";
import { readFile, writeFile, mkdir, rm } from "node:fs/promises";
import { existsSync } from "node:fs";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import path from "node:path";
import assert from "node:assert/strict";
const web = fileURLToPath(new URL(".", import.meta.url));
const executable =
  process.env.CHROME_PATH ||
  [
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
    "/usr/bin/chromium",
    "/usr/bin/google-chrome",
  ].find(existsSync);
assert(executable, "Set CHROME_PATH to an Edge/Chromium executable.");
const artifacts = path.join(web, "artifacts");
await mkdir(artifacts, { recursive: true });
const profile = path.join(web, `.smoke-profile-${process.pid}`);
await mkdir(profile);
const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".woff2": "font/woff2",
};
const server = createServer(async (req, res) => {
  try {
    const requested = decodeURIComponent(
      new URL(req.url, "http://localhost").pathname,
    );
    const filename = path.resolve(
      web,
      "." + (requested === "/" ? "/index.html" : requested),
    );
    if (!filename.startsWith(web)) {
      res.writeHead(403);
      res.end();
      return;
    }
    const data = await readFile(filename);
    res.writeHead(200, {
      "Content-Type":
        types[path.extname(filename)] || "application/octet-stream",
    });
    res.end(data);
  } catch {
    res.writeHead(404);
    res.end();
  }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const origin = `http://127.0.0.1:${server.address().port}`;
const child = spawn(
  executable,
  [
    "--headless=new",
    "--no-first-run",
    "--no-default-browser-check",
    "--remote-debugging-port=0",
    `--user-data-dir=${profile}`,
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "about:blank",
  ],
  { windowsHide: true, stdio: "ignore" },
);
let socket,
  id = 0,
  pending = new Map(),
  errors = [],
  checks = 0;
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
function check(value, message) {
  assert(value, message);
  checks++;
}
async function send(method, params = {}) {
  const n = ++id;
  return new Promise((resolve, reject) => {
    pending.set(n, { resolve, reject });
    socket.send(JSON.stringify({ id: n, method, params }));
  });
}
async function evaluate(expression) {
  const r = await send("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
    userGesture: true,
  });
  if (r.exceptionDetails)
    throw new Error(
      r.exceptionDetails.exception?.description || r.exceptionDetails.text,
    );
  return r.result.value;
}
async function until(expression) {
  for (let i = 0; i < 150; i++) {
    if (await evaluate(expression)) return;
    await pause(80);
  }
  throw new Error("Timed out: " + expression);
}
async function screenshot(name) {
  const r = await send("Page.captureScreenshot", {
    format: "png",
    captureBeyondViewport: false,
  });
  await writeFile(
    path.join(artifacts, name + ".png"),
    Buffer.from(r.data, "base64"),
  );
}
async function settled() {
  await evaluate(
    "(async()=>{await window.__VISE_STUDIO__.current?.ready;await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));})()",
  );
}
try {
  let port;
  for (let i = 0; i < 150; i++) {
    try {
      port = Number(
        (
          await readFile(path.join(profile, "DevToolsActivePort"), "utf8")
        ).split("\n")[0],
      );
      if (port) break;
    } catch {}
    await pause(80);
  }
  assert(port, "Headless Edge did not start");
  const targets = await (
    await fetch(`http://127.0.0.1:${port}/json/list`)
  ).json();
  socket = new WebSocket(
    targets.find((t) => t.type === "page").webSocketDebuggerUrl,
  );
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  socket.onmessage = (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id) {
      const p = pending.get(msg.id);
      pending.delete(msg.id);
      msg.error
        ? p?.reject(new Error(msg.error.message))
        : p?.resolve(msg.result);
    }
    if (msg.method === "Runtime.exceptionThrown")
      errors.push(
        msg.params.exceptionDetails.exception?.description ||
          msg.params.exceptionDetails.text,
      );
  };
  await send("Runtime.enable");
  await send("Page.enable");
  await send("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 720,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await send("Page.navigate", { url: origin + "/?demo=1" });
  await until(
    '!!window.__VISE_STUDIO__ && window.__VISE_STUDIO__.state.viewer === "explorer_list"',
  );
  check(
    await evaluate('!document.querySelector("#gl,#hud,.vp-toolbar")'),
    "3D chrome must not exist on launch",
  );
  check(
    await evaluate('document.getElementById("console").hidden'),
    "Console must start hidden",
  );
  check(
    await evaluate('document.getElementById("palette").hidden'),
    "Palette must start hidden",
  );
  check(
    await evaluate(
      'document.querySelectorAll("#stage > [data-view]").length===1',
    ),
    "Exactly one viewer must mount",
  );
  const root = await evaluate("window.__VISE_STUDIO__.state.cwd");
  const open = async (file) => {
    await evaluate(
      `window.__VISE_STUDIO__.open(${JSON.stringify(root + "\\" + file)})`,
    );
    await settled();
  };
  for (const [width, height] of [
    [1280, 720],
    [1600, 900],
  ])
    for (const dpr of [1, 1.25]) {
      await send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: dpr,
        mobile: false,
      });
      await evaluate(
        `window.__VISE_STUDIO__.navigate(${JSON.stringify(root)},false)`,
      );
      await settled();
      const geometry = await evaluate(
        `(()=>{return ['.wordmark','#explorer .file-row svg','#status-text','#console-toggle'].map(s=>{const b=document.querySelector(s).getBoundingClientRect();return {s,left:b.left,right:b.right,top:b.top,bottom:b.bottom};});})()`,
      );
      for (const b of geometry)
        check(
          b.left >= 12 && b.right <= width && b.top >= 0 && b.bottom <= height,
          `${b.s} outside viewport at ${width}x${height}@${dpr}: ${JSON.stringify(b)}`,
        );
      check(
        await evaluate(
          "document.documentElement.scrollWidth===innerWidth && document.body.scrollWidth===innerWidth",
        ),
        "No horizontal shell overflow",
      );
      const suffix = `${width}x${height}-${dpr}`;
      await screenshot(`explorer-${suffix}`);
      await open("anim.rpf");
      check(
        await evaluate(
          'document.querySelectorAll("#stage > [data-view]").length===1 && !!document.querySelector("[data-view=archive_view]") && !document.querySelector("#hud,#gl,.vp-toolbar")',
        ),
        "Archive must exclusively mount",
      );
      await screenshot(`archive-${suffix}`);
      await open("ttdb_ui.ttpf");
      check(
        await evaluate(
          '!!document.querySelector("[data-view=texture_view]") && !document.querySelector("[data-view=archive_view],#hud,#gl,.vp-toolbar")',
        ),
        "Texture must replace archive",
      );
      check(
        await evaluate(
          'document.querySelector(".image-info").textContent.includes("512 × 256")',
        ),
        "First pool texture must decode automatically",
      );
      await screenshot(`texture-${suffix}`);
      await open("preview.obj");
      check(
        await evaluate(
          '!!document.querySelector("[data-view=model_view] #gl") && !!document.querySelector("#hud") && !document.querySelector("[data-view=texture_view]")',
        ),
        "Model must replace texture",
      );
      check(
        await evaluate('!document.querySelector(".model-message").textContent'),
        "WebGL2 renderer should load without errors",
      );
      await screenshot(`model-${suffix}`);
      await open("settings.json");
      check(
        await evaluate(
          '!!document.querySelector("[data-view=document_view]") && !document.querySelector("#hud,#gl,.vp-toolbar")',
        ),
        "Document must tear down model canvas and HUD",
      );
      await screenshot(`document-${suffix}`);
    }
  check(
    await evaluate(`(async()=>{
    const {fixtureMesh}=await import('/preview.js');
    const {decodeMesh}=await import('/model_view.js');
    const {Reader,decodeImage}=await import('/binary.js');
    const data=new Uint8Array(fixtureMesh());
    const r=new Reader(data);r.take(16);r.str();r.str();const n=r.u32();r.take(n*12);
    const split=r.offset, attributes=new Uint8Array(n*(12+8+8+16));
    const skinned=new Uint8Array(data.length+attributes.length);
    skinned.set(data.subarray(0,split));skinned.set(attributes,split);skinned.set(data.subarray(split),split+attributes.length);
    new DataView(skinned.buffer).setUint32(8,7,true);
    const m=decodeMesh(skinned);
    let rejected=0;for(const bad of [data.subarray(0,20),new Uint8Array([...data,0])]){try{decodeMesh(bad);}catch{rejected++;}}
    // Shared Rust VIMG1 header has u16 strings and an unaligned payload.
    const chunks=[],put=(v,n)=>{const b=new Uint8Array(n),d=new DataView(b.buffer);n===2?d.setUint16(0,v,true):d.setUint32(0,v,true);chunks.push(b);};
    const str=s=>{const b=new TextEncoder().encode(s);put(b.length,2);chunks.push(b);};
    chunks.push(new TextEncoder().encode('VIMG1'));put(1,2);[1,1,0,1].forEach(v=>put(v,4));str('rgba8');str('BC7');str('pixel');put(4,4);chunks.push(new Uint8Array([10,20,30,255]));
    const packed=new Uint8Array(chunks.reduce((s,b)=>s+b.length,0));let off=0;chunks.forEach(b=>{packed.set(b,off);off+=b.length;});
    const img=decodeImage(packed);
    return m.count===6&&m.normals.length===18&&m.uvs.length===12&&m.joints.length===24&&m.weights.length===24&&rejected===2&&img.rgba[2]===30;
  })()`),
    "Frozen VMESH1 flags, unaligned strings, VIMG1, and truncated payload validation",
  );

  await open("ttdb_ui.ttpf");
  await evaluate(`(async()=>{
    const {demoInvoke}=await import('/preview.js');window.__thumbActive=0;window.__thumbPeak=0;
    window.__VISE_MOCK__=async(command,args)=>{
      if(command==='decode_ttpf_entry_vimg1'&&args.maxDim===96){window.__thumbActive++;window.__thumbPeak=Math.max(window.__thumbPeak,window.__thumbActive);try{await new Promise(r=>setTimeout(r,20));return await demoInvoke(command,args);}finally{window.__thumbActive--;}}
      return demoInvoke(command,args);
    };
    [...document.querySelectorAll('.texture-rail .segments button')].find(b=>b.textContent==='Grid').click();
  })()`);
  await until("window.__thumbPeak>0 && window.__thumbActive===0");
  check(
    await evaluate(
      'window.__thumbPeak<=4 && document.querySelectorAll(".texture-entries.grid canvas").length===100',
    ),
    "Lazy thumbnail decode must cap concurrency at four",
  );
  check(
    await evaluate(
      `(()=>{const c=document.querySelector('.image-surface canvas'),before=c.toDataURL();document.querySelector('[aria-label="R channel"]').click();return before!==c.toDataURL();})()`,
    ),
    "Channel isolation must change rendered pixels",
  );
  await evaluate(
    `(()=>{const s=document.querySelector('[aria-label="Mip level"]');s.value='1';s.dispatchEvent(new Event('change'));})()`,
  );
  await settled();
  check(
    await evaluate(
      'document.querySelector(".image-info").textContent.includes("256 × 128")',
    ),
    "Mip selection must decode requested level",
  );
  await evaluate(
    'document.querySelector(".texture-paging button:last-child").click()',
  );
  await settled();
  check(
    await evaluate(
      'document.querySelector(".texture-paging span").textContent==="Page 2 of 101"',
    ),
    "Texture pagination must request the second hundred entries",
  );
  await evaluate(
    `(()=>{const s=document.querySelector('[aria-label="DXGI format filter"]');s.value='BC5_UNORM';s.dispatchEvent(new Event('change'));})()`,
  );
  await settled();
  check(
    await evaluate(
      '[...document.querySelectorAll(".texture-entry small")].every(n=>n.textContent.includes("BC5_UNORM"))',
    ),
    "DXGI format filtering must update the entry list",
  );
  await evaluate(
    `(()=>{const q=document.querySelector('[aria-label="Search texture key"]');q.value='ffffffffffffffff';q.dispatchEvent(new Event('input'));})()`,
  );
  await until(
    'document.querySelector(".texture-rail h2").textContent==="0 textures"',
  );
  check(
    await evaluate(
      'document.querySelectorAll(".texture-entry").length===0 && document.querySelector(".image-info").textContent.includes("No matching textures")',
    ),
    "Empty texture search must clear the selected image",
  );
  await open("settings.json");
  await evaluate('window.__VISE_STUDIO__.switchView("document_view","hex")');
  await settled();
  check(
    await evaluate('document.querySelectorAll(".hex-line").length===128'),
    "Hex page must contain 128 rows of 16 bytes",
  );
  await evaluate(
    'document.querySelector(".document-footer button:last-child").click()',
  );
  await pause(100);
  check(
    await evaluate(
      'document.querySelector(".hex-offset").textContent==="00000800"',
    ),
    "Next hex page must request offset 2048",
  );
  await evaluate("window.__VISE_STUDIO__.palette.open()");
  check(
    await evaluate(
      '!document.getElementById("palette").hidden && document.querySelectorAll(".palette-command").length===7',
    ),
    "Palette must expose seven working actions",
  );
  await evaluate(
    "window.__VISE_STUDIO__.palette.close();window.__VISE_STUDIO__.console.toggle()",
  );
  check(
    await evaluate(
      '!document.getElementById("console").hidden && document.getElementById("console").getBoundingClientRect().height===180',
    ),
    "Console must reserve exactly 180px",
  );
  await evaluate("window.__VISE_STUDIO__.console.toggle()");
  await evaluate(
    `(async()=>{await window.__VISE_STUDIO__.open(${JSON.stringify(root + "\\ttdb_ui.ttpf")});window.__VISE_STUDIO__.switchView('document_view','hex');await new Promise(r=>setTimeout(r,150));})()`,
  );
  check(
    await evaluate(
      'document.querySelectorAll("#stage > [data-view]").length===1 && !document.querySelector(".texture-layout,#hud,#gl")',
    ),
    "Late texture work must stay unmounted",
  );
  await send("Page.navigate", { url: origin + "/" });
  await until(
    '!!window.__VISE_STUDIO__ && window.__VISE_STUDIO__.state.viewer==="empty_view"',
  );
  check(
    await evaluate(
      '!document.querySelector("#gl,#hud,.vp-toolbar") && document.getElementById("console").hidden && document.getElementById("palette").hidden',
    ),
    "Empty launch must be clean",
  );
  await screenshot("empty-1600x900-1.25");
  const css = await readFile(path.join(web, "styles.css"), "utf8"),
    html = await readFile(path.join(web, "index.html"), "utf8");
  check(!/name=["']viewport/.test(html), "No viewport meta");
  check(!/\*\s*::?-webkit-scrollbar/.test(css), "No universal scrollbars");
  for (const name of ["outfit.woff2", "oswald.woff2"]) {
    const own = await readFile(path.join(web, "fonts", name));
    const manager = await readFile(
      path.join(web, "../../vise-manager/web/fonts", name),
    );
    check(
      own.equals(manager),
      `Font must match VISE Manager byte-for-byte: ${name}`,
    );
  }
  const registered = await readFile(
    path.join(web, "../src-tauri/src/lib.rs"),
    "utf8",
  );
  for (const command of [
    "studio_bootstrap",
    "browse_directory",
    "pick_folder",
    "pick_file",
    "inspect_asset",
    "read_file_hex",
    "open_ttpf_pool",
    "list_ttpf_entries",
    "decode_ttpf_entry_vimg1",
    "load_image_vimg1",
    "export_ttpf_png",
    "encode_dgtex_file",
    "load_mesh_vmesh1",
    "export_mesh_glb",
    "reveal_in_explorer",
    "hash_lookup",
    "devbridge_ping",
    "devbridge_reload",
  ]) {
    check(
      registered.includes("commands::" + command),
      `Native command must be registered: ${command}`,
    );
  }
  check(
    errors.length === 0,
    "Zero uncaught browser errors: " + errors.join("\n"),
  );
  console.log(
    `PASS · boot-smoke.mjs · ${checks} assertions · 21 screenshots · zero JS errors`,
  );
} finally {
  socket?.close();
  child.kill();
  server.close();
  await pause(500);
  await rm(profile, {
    recursive: true,
    force: true,
    maxRetries: 5,
    retryDelay: 300,
  }).catch(() => {});
}
