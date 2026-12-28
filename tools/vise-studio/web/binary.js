// SPDX-License-Identifier: MIT. Frozen VISE wire formats; no third-party parsers.
export class Reader {
  constructor(payload) {
    const a =
      payload instanceof ArrayBuffer
        ? new Uint8Array(payload)
        : new Uint8Array(payload);
    this.bytes = a;
    this.v = new DataView(a.buffer, a.byteOffset, a.byteLength);
    this.offset = 0;
  }
  take(n) {
    if (
      !Number.isSafeInteger(n) ||
      n < 0 ||
      this.offset + n > this.bytes.length
    )
      throw new Error(`Truncated binary payload at ${this.offset}`);
    const b = this.bytes.subarray(this.offset, this.offset + n);
    this.offset += n;
    return b;
  }
  u16() {
    const o = this.offset;
    this.take(2);
    return this.v.getUint16(o, true);
  }
  u32() {
    const o = this.offset;
    this.take(4);
    return this.v.getUint32(o, true);
  }
  f32() {
    const o = this.offset;
    this.take(4);
    const n = this.v.getFloat32(o, true);
    if (!Number.isFinite(n)) throw new Error("Non-finite mesh coordinate");
    return n;
  }
  text(n) {
    return new TextDecoder("utf-8", { fatal: true }).decode(this.take(n));
  }
  str() {
    return this.text(this.u16());
  }
  floats(n) {
    if (n * 4 > this.bytes.length - this.offset)
      throw new Error("Invalid float buffer length");
    const a = new Float32Array(n);
    for (let i = 0; i < n; i++) a[i] = this.f32();
    return a;
  }
  done() {
    if (this.offset !== this.bytes.length)
      throw new Error("Unexpected trailing binary bytes");
  }
}
export function decodeImage(payload) {
  const r = new Reader(payload);
  let width,
    height,
    mip,
    mipCount,
    format,
    rgba,
    name = "";
  // Current shared API uses VIMG1 + u16 version; the v2 IPC spec also permits VIMG + u32 version.
  if (new TextDecoder().decode(r.bytes.subarray(0, 5)) === "VIMG1") {
    r.text(5);
    if (r.u16() !== 1) throw new Error("Unsupported VIMG1 version");
    width = r.u32();
    height = r.u32();
    mip = r.u32();
    mipCount = r.u32();
    const codec = r.str();
    const fallback = r.str();
    name = r.str();
    if (codec !== "rgba8") throw new Error(`Unsupported image codec: ${codec}`);
    format = fallback || codec;
    rgba = r.take(r.u32());
  } else {
    if (r.text(4) !== "VIMG" || r.u32() !== 1)
      throw new Error("Invalid VIMG header");
    width = r.u32();
    height = r.u32();
    mip = r.u32();
    mipCount = r.u32();
    format = r.text(r.u32());
    rgba = r.take(width * height * 4);
  }
  r.done();
  if (
    !width ||
    !height ||
    width * height * 4 !== rgba.length ||
    !mipCount ||
    mip >= mipCount
  )
    throw new Error("Invalid RGBA image dimensions or mip count");
  return {
    width,
    height,
    mip,
    mipCount,
    format,
    rgba: new Uint8ClampedArray(rgba),
    name,
  };
}
