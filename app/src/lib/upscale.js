// AI upscaling on the GPU with WebGPU, straight from the modules' model files: AnimeJaNai V3 (2×,
// ONNX) and Real-ESRGAN AnimeVideo v3 (4×, PyTorch .pth).
//
// Both are SRVGGNetCompact: Conv3×3+PReLU repeated, a last Conv to 3·s² channels, then
// depth-to-space (CRD, ×s) added to a nearest-neighbour ×s copy of the input, clamped to 0..1.
// Each frame: video → input buffer → conv layers (ping-pong buffers) → the last layer writes the
// ×s picture straight into the canvas. Channels are packed 4 to a vec4, weights as mat4x4.

import { invoke } from "@tauri-apps/api/core";

export const MODULE = "animejanai";
export const SMOOTH = "realesrgan";
const SMOOTH_FILE = "realesr-animevideov3.pth";
const F = (s) => `2x_AnimeJaNai_${s}.onnx`;
export const MODELS = {
  smooth: { label: "Smooth", best: SMOOTH_FILE }, // Real-ESRGAN AnimeVideo v3, 4×
  hd: { label: "HD V3", fast: F("HD_V3_SuperUltraCompact"), balanced: F("HD_V3_UltraCompact"), best: F("HD_V3_Compact") },
  sharp: {
    label: "HD V3 Sharp",
    fast: F("HD_V3Sharp1_SuperUltraCompact"),
    balanced: F("HD_V3Sharp1_UltraCompact"),
    best: F("HD_V3Sharp1_Compact"),
  },
  sd: { label: "SD", best: F("SD_V1beta34_Compact") },
};
export const TIERS = ["best", "balanced", "fast"];

const moduleOf = (name) => (name === SMOOTH_FILE ? SMOOTH : MODULE);

/** Whether a module's models are on disk (in the dev browser: whether the local test server has them). */
export async function moduleInstalled(id = MODULE) {
  if (window.__TAURI_INTERNALS__) return invoke("module_installed", { id });
  if (!import.meta.env.DEV) return false;
  const probe = id === SMOOTH ? SMOOTH_FILE : MODELS.hd.fast;
  return fetch(`http://127.0.0.1:7011/${probe}`, { method: "HEAD" }).then((r) => r.ok, () => false);
}

/** The model file's bytes: from the installed module in the app; in the dev browser, from a local test server. */
export async function modelBytes(name) {
  if (window.__TAURI_INTERNALS__) return new Uint8Array(await invoke("module_file", { id: moduleOf(name), name }));
  if (import.meta.env.DEV) {
    const r = await fetch(`http://127.0.0.1:7011/${name}`);
    if (r.ok) return new Uint8Array(await r.arrayBuffer());
  }
  throw new Error("The upscaling module isn't installed");
}

// ---- ONNX (protobuf) → layers -------------------------------------------------------------

function fields(b) {
  const out = [];
  let p = 0;
  const varint = () => {
    let v = 0;
    let s = 1;
    let x;
    do {
      x = b[p++];
      v += (x & 127) * s;
      s *= 128;
    } while (x & 128);
    return v;
  };
  while (p < b.length) {
    const key = varint();
    const wire = key & 7;
    const f = Math.floor(key / 8);
    if (wire === 0) out.push([f, varint()]);
    else if (wire === 2) {
      const n = varint();
      out.push([f, b.subarray(p, (p += n))]);
    } else if (wire === 5) p += 4;
    else if (wire === 1) p += 8;
    else throw new Error("Not a model file");
  }
  return out;
}
const get = (b, no) => fields(b).filter(([f]) => f === no).map(([, v]) => v);
const text = (u) => new TextDecoder().decode(u);

/** Layers from either model format. */
export const parseModel = (bytes) => (bytes[0] === 0x50 && bytes[1] === 0x4b ? parsePth(bytes) : parseOnnx(bytes));

/** The scale of a network: its last layer has 3·s² channels. */
export const scaleOf = (layers) => Math.round(Math.sqrt(layers.at(-1).cout / 3));

function check(layers) {
  const s = scaleOf(layers);
  const ok =
    layers.length > 2 &&
    layers[0].cin === 3 &&
    (s === 2 || s === 4) &&
    layers.at(-1).cout === 3 * s * s &&
    !layers.at(-1).slope &&
    layers.slice(0, -1).every((l) => l.slope?.length === l.cout && l.cout % 4 === 0) &&
    layers.every(
      (l, n) =>
        Number.isInteger(l.cin) &&
        l.w.length === l.cout * l.cin * 9 &&
        l.b.length === l.cout &&
        (n === 0 || l.cin === layers[n - 1].cout),
    );
  if (!ok) throw new Error("Unexpected model layout");
  return layers;
}

/**
 * A PyTorch state dict (.pth: an uncompressed zip of a pickle plus one file per tensor) of an
 * SRVGGNetCompact: body.0 conv, body.1 PReLU, body.2 conv, … body.N conv. Only the tensor names and
 * their storage keys are read from the pickle (nothing in it is run); every size is then checked
 * against the layer shapes.
 */
function parsePth(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // zip central directory → { name: bytes }
  let end = bytes.length - 22;
  while (end >= 0 && v.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw new Error("Not a model file");
  const files = new Map();
  for (let p = v.getUint32(end + 16, true), n = v.getUint16(end + 10, true); n--; ) {
    if (v.getUint32(p, true) !== 0x02014b50 || v.getUint16(p + 10, true) !== 0) throw new Error("Not a model file");
    const size = v.getUint32(p + 24, true);
    const nameLen = v.getUint16(p + 28, true);
    const name = text(bytes.subarray(p + 46, p + 46 + nameLen));
    const local = v.getUint32(p + 42, true);
    const start = local + 30 + v.getUint16(local + 26, true) + v.getUint16(local + 28, true);
    files.set(name.slice(name.indexOf("/") + 1), bytes.subarray(start, start + size));
    p += 46 + nameLen + v.getUint16(p + 30, true) + v.getUint16(p + 32, true);
  }
  const pkl = files.get("data.pkl");
  if (!pkl) throw new Error("Not a model file");
  // The pickle's strings in order (BINUNICODE: 'X' + u32 length + utf-8).
  const strs = [];
  for (let i = 0; i < pkl.length - 5; i++) {
    if (pkl[i] !== 0x58) continue;
    const n = pkl[i + 1] | (pkl[i + 2] << 8) | (pkl[i + 3] << 16) | (pkl[i + 4] << 24);
    if (n <= 0 || n > 200 || i + 5 + n > pkl.length) continue;
    strs.push(text(pkl.subarray(i + 5, i + 5 + n)));
    i += 4 + n;
  }
  const tensors = new Map();
  strs.forEach((s, k) => {
    if (!/^body\.\d+\.(weight|bias)$/.test(s)) return;
    const key = strs.slice(k + 1).find((t) => /^\d+$/.test(t));
    const raw = files.get(`data/${key}`);
    if (raw) tensors.set(s, new Float32Array(raw.slice().buffer));
  });
  const layers = [];
  for (let n = 0; tensors.has(`body.${n}.weight`); n++) {
    const w = tensors.get(`body.${n}.weight`);
    const b = tensors.get(`body.${n}.bias`);
    if (b) layers.push({ cin: w.length / b.length / 9, cout: b.length, w, b });
    else if (layers.length) layers.at(-1).slope = w;
  }
  return check(layers);
}

/** @returns {{cin:number, cout:number, w:Float32Array, b:Float32Array, slope?:Float32Array}[]} */
function parseOnnx(bytes) {
  const graph = get(bytes, 7)[0];
  const tensors = new Map();
  for (const t of get(graph, 5)) {
    const raw = get(t, 9)[0];
    if (get(t, 2)[0] === 1 && raw) tensors.set(text(get(t, 8)[0]), new Float32Array(raw.slice().buffer));
  }
  const layers = [];
  for (const n of get(graph, 1)) {
    const op = text(get(n, 4)[0]);
    const [, a, b] = get(n, 1).map(text);
    if (op === "Conv") {
      const w = tensors.get(a);
      const bias = tensors.get(b);
      layers.push({ cin: w.length / bias.length / 9, cout: bias.length, w, b: bias });
    } else if (op === "PRelu") layers.at(-1).slope = tensors.get(a);
  }
  return check(layers);
}

/** Plain JS version of the network, for checking the GPU on a small picture. rgb: [3][h][w] */
export function reference(layers, rgb, w, h) {
  let x = rgb;
  for (const l of layers) {
    const y = Array.from({ length: l.cout }, () => new Float32Array(w * h));
    for (let o = 0; o < l.cout; o++)
      for (let py = 0; py < h; py++)
        for (let px = 0; px < w; px++) {
          let s = l.b[o];
          for (let i = 0; i < l.cin; i++)
            for (let ky = 0; ky < 3; ky++)
              for (let kx = 0; kx < 3; kx++) {
                const yy = py + ky - 1;
                const xx = px + kx - 1;
                if (yy >= 0 && xx >= 0 && yy < h && xx < w) s += l.w[((o * l.cin + i) * 3 + ky) * 3 + kx] * x[i][yy * w + xx];
              }
          y[o][py * w + px] = l.slope && s < 0 ? s * l.slope[o] : s;
        }
    x = y;
  }
  // depth-to-space (CRD) + nearest ×s input, clamped
  const s = scaleOf(layers);
  const out = Array.from({ length: 3 }, () => new Float32Array(s * s * w * h));
  for (let c = 0; c < 3; c++)
    for (let Y = 0; Y < s * h; Y++)
      for (let X = 0; X < s * w; X++) {
        const p = Math.floor(Y / s) * w + Math.floor(X / s);
        const v = x[c * s * s + (Y % s) * s + (X % s)][p] + rgb[c][p];
        out[c][Y * s * w + X] = Math.min(1, Math.max(0, v));
      }
  return out;
}

// ---- WebGPU --------------------------------------------------------------------------------

/** Weights as mat4x4 blocks, [tap][in group][out group]; column c = input channel, row r = output. */
function pack(l) {
  const CI = Math.ceil(l.cin / 4);
  const CO = l.cout / 4;
  const m = new Float32Array(9 * CI * CO * 16);
  for (let k = 0; k < 9; k++)
    for (let i = 0; i < CI; i++)
      for (let o = 0; o < CO; o++)
        for (let c = 0; c < 4; c++)
          for (let r = 0; r < 4; r++) {
            const ic = i * 4 + c;
            if (ic < l.cin) m[((k * CI + i) * CO + o) * 16 + c * 4 + r] = l.w[((o * 4 + r) * l.cin + ic) * 9 + k];
          }
  const bp = new Float32Array(CO * 8);
  bp.set(l.b);
  if (l.slope) bp.set(l.slope, CO * 4);
  return { CI, CO, m, bp };
}

const HEAD = (f16) => `${f16 ? "enable f16;\nalias T = f16;" : "alias T = f32;"}
struct Dims { w: u32, h: u32 }
@group(0) @binding(0) var<uniform> d: Dims;`;

const INPUT = (f16) => `${HEAD(f16)}
@group(0) @binding(1) var frame: texture_external;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4<T>>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) g: vec3u) {
  if (g.x >= d.w || g.y >= d.h) { return; }
  let c = textureLoad(frame, g.xy);
  dst[g.y * d.w + g.x] = vec4<T>(vec3<T>(c.rgb), T(0));
}`;

/**
 * One conv layer, unrolled: each thread does PX pixels in a row, so every weight it loads is used
 * PX times, and each input pixel it loads serves all three kernel columns. The last layer writes
 * its S×S output pixels straight to the canvas.
 */
function CONV(f16, CI, CO, last, PX, WG) {
  const O = [...Array(CO).keys()];
  const J = [...Array(PX).keys()];
  const C = [...Array(PX + 2).keys()]; // input columns x0-1 … x0+PX
  const each = (f, sep = "\n") => J.map(f).join(sep);
  const S = Math.round(Math.sqrt((CO * 4) / 3)); // last layer: 3·S² channels
  const at = (ch, j) => `a${ch >> 2}_${j}[${ch & 3}]`;
  const shuffle = (j) =>
    [...Array(S * S).keys()]
      .map((k) => {
        const [i, jj] = [Math.floor(k / S), k % S];
        const rgbOf = [0, 1, 2].map((c) => at(c * S * S + i * S + jj, j)).join(", ");
        return `    textureStore(out, vec2u((x0 + ${j}u) * ${S}u + ${jj}u, g.y * ${S}u + ${i}u), vec4f(clamp(vec3<f32>(vec3<T>(${rgbOf}) + base.rgb), vec3f(0), vec3f(1)), 1));`;
      })
      .join("\n");
  return `${HEAD(f16)}
@group(0) @binding(1) var<storage, read> src: array<vec4<T>>;
@group(0) @binding(2) var<storage, read> wt: array<mat4x4<T>>;
@group(0) @binding(3) var<storage, read> bp: array<vec4<T>>;
${last ? `@group(0) @binding(4) var<storage, read> rgb: array<vec4<T>>;
@group(0) @binding(5) var out: texture_storage_2d<rgba8unorm, write>;` : `@group(0) @binding(4) var<storage, read_write> dst: array<vec4<T>>;`}
@compute @workgroup_size(${WG[0]}, ${WG[1]})
fn main(@builtin(global_invocation_id) g: vec3u) {
  let x0 = g.x * ${PX}u;
  if (x0 >= d.w || g.y >= d.h) { return; }
  let plane = d.w * d.h;
  let W = i32(d.w);
${O.map((o) => each((j) => `  var a${o}_${j} = bp[${o}u];`)).join("\n")}
  for (var ky = 0; ky < 3; ky++) {
    let y = i32(g.y) + ky - 1;
    if (y < 0 || y >= i32(d.h)) { continue; }
    let row = u32(y) * d.w;
${C.map((c) => `    let c${c} = i32(x0) + ${c - 1};
    let ok${c} = c${c} >= 0 && c${c} < W;
    let q${c} = row + u32(clamp(c${c}, 0, W - 1));`).join("\n")}
    for (var i = 0u; i < ${CI}u; i++) {
      let off = i * plane;
${C.map((c) => `      let v${c} = select(vec4<T>(T(0)), src[off + q${c}], ok${c});`).join("\n")}
${[0, 1, 2]
  .map(
    (kx) => `      {
        let b = ((u32(ky) * 3u + ${kx}u) * ${CI}u + i) * ${CO}u;
${O.map((o) => `        { let m = wt[b + ${o}u]; ${each((j) => `a${o}_${j} += m * v${j + kx};`, " ")} }`).join("\n")}
      }`,
  )
  .join("\n")}
    }
  }
${each((j) => `  if (x0 + ${j}u < d.w) {
    let p = g.y * d.w + x0 + ${j}u;
${
  last
    ? `    let base = rgb[p];
${shuffle(j)}`
    : O.map((o) => `    dst[${o}u * plane + p] = select(a${o}_${j} * bp[${CO + o}u], a${o}_${j}, a${o}_${j} >= vec4<T>(T(0)));`).join("\n")
}
  }`)}
}`;
}

export const supported = () => !!navigator.gpu;

/** A network the shape of a real model with dummy weights, for timing without the module. */
function dummyNet(width, convs) {
  const layers = [];
  for (let k = 0, cin = 3; k < convs; k++) {
    const cout = k === convs - 1 ? 12 : width;
    const l = { cin, cout, w: new Float32Array(cout * cin * 9).fill(0.01), b: new Float32Array(cout) };
    if (k < convs - 1) l.slope = new Float32Array(cout).fill(0.1);
    layers.push(l);
    cin = cout;
  }
  return layers;
}

let gpuCheck = null;
/**
 * Which GPU upscaling would run on, and whether it's fast enough: times the lightest and heaviest
 * models on a 480p frame (about a second). Checked once per app run.
 * @returns {Promise<{level: "good"|"limited"|"slow"|"none", gpu: string, note: string, ms?: {fast: number, best: number}}>}
 */
export function checkGpu() {
  return (gpuCheck ??= (async () => {
    const none = (note, gpu = "") => ({ level: "none", gpu, note });
    if (!navigator.gpu) return none("This system doesn't offer WebGPU, so upscaling can't run here.");
    const a = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
    if (!a) return none("No GPU is available to WebGPU, so upscaling can't run here.");
    const i = a.info ?? {};
    const vendor = { nvidia: "NVIDIA", amd: "AMD", intel: "Intel", apple: "Apple", qualcomm: "Qualcomm" }[i.vendor] ?? i.vendor;
    const gpu = i.description || [vendor, i.architecture && `(${i.architecture})`].filter(Boolean).join(" ") || "Unknown GPU";
    if (i.isFallbackAdapter || /swiftshader|basic render|llvmpipe|software/i.test(`${i.vendor} ${i.description}`))
      return none("Only software rendering is available (no usable GPU), so upscaling won't work.", gpu);
    let up;
    try {
      const canvas = document.createElement("canvas");
      up = await createUpscaler(canvas);
      const still = new OffscreenCanvas(640, 480);
      still.getContext("2d").fillRect(0, 0, 640, 480);
      const frame = new VideoFrame(still, { timestamp: 0 });
      const time = async (layers, runs) => {
        up.load(layers);
        await up.render(frame); // first run builds the shaders
        const t = [];
        for (let n = 0; n < runs; n++) t.push(await up.render(frame));
        return t.sort((x, y) => x - y)[Math.floor(runs / 2)];
      };
      const fast = await time(dummyNet(24, 10), 5);
      // A GPU that's slow on the light model would take seconds on the heavy one: estimate it.
      const best = fast > 25 ? fast * 13.6 : await time(dummyNet(64, 18), 3);
      frame.close();
      const ms = { fast, best };
      const slowMaths = up.f16 ? "" : " It also lacks half-precision maths, which roughly halves the speed.";
      // 24 fps leaves 41.7 ms a frame; keep some room for decoding and the page.
      if (best <= 36) return { level: "good", gpu, ms, note: "Fast enough for the highest quality on older (480p–576p) anime." };
      if (fast <= 36)
        return { level: "limited", gpu, ms, note: `Works, but at lower quality: Auto picks what this GPU can keep up with.${slowMaths}` };
      return { level: "slow", gpu, ms, note: `Probably too slow for smooth upscaling: it might not work well on this hardware.${slowMaths}` };
    } catch (e) {
      return none(`Upscaling failed to start on this GPU (${e?.message ?? e}), so it might not work on this hardware.`, gpu);
    } finally {
      up?.destroy();
    }
  })());
}

/**
 * @param {HTMLCanvasElement} canvas gets the 2× picture
 */
export async function createUpscaler(canvas, { px = 3, wg = [16, 4] } = {}) {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) throw new Error("WebGPU isn't available on this GPU");
  const f16 = adapter.features.has("shader-f16") && typeof Float16Array === "function";
  const device = await adapter.requestDevice({
    requiredFeatures: f16 ? ["shader-f16"] : [],
    requiredLimits: {
      maxStorageBufferBindingSize: adapter.limits.maxStorageBufferBindingSize,
      maxBufferSize: adapter.limits.maxBufferSize,
    },
  });
  let lost = false;
  device.lost.then(() => (lost = true));
  const ctx = canvas.getContext("webgpu");
  const S = f16 ? 8 : 16; // bytes per vec4
  const toT = (a) => (f16 ? new Float16Array(a) : a);
  const pipes = new Map();
  const pipe = (code) => {
    if (!pipes.has(code))
      pipes.set(code, device.createComputePipeline({ layout: "auto", compute: { module: device.createShaderModule({ code }), entryPoint: "main" } }));
    return pipes.get(code);
  };
  const storage = (data) => {
    const b = device.createBuffer({ size: Math.max(16, data.byteLength), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
    device.queue.writeBuffer(b, 0, data);
    return b;
  };

  let net = null; // [{CI, CO, wt, bp, pipe}]
  let scale = 2;
  let size = null; // { w, h, dims, rgb, a, b, binds }

  function free() {
    for (const b of [size?.dims, size?.rgb, size?.a, size?.b]) b?.destroy();
    size = null;
  }

  function alloc(w, h) {
    free();
    const widest = Math.max(...net.map((l) => l.CO));
    const dims = device.createBuffer({ size: 8, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    device.queue.writeBuffer(dims, 0, new Uint32Array([w, h]));
    const buf = (groups) => device.createBuffer({ size: w * h * groups * S, usage: GPUBufferUsage.STORAGE });
    const rgb = buf(1);
    const a = buf(widest);
    const b = buf(widest);
    // Layer n reads rgb (n = 0) or the previous layer's buffer and writes the other one.
    const binds = net.slice(0, -1).map((l, n) =>
      device.createBindGroup({
        layout: l.pipe.getBindGroupLayout(0),
        entries: [
          { binding: 0, resource: { buffer: dims } },
          { binding: 1, resource: { buffer: n === 0 ? rgb : n % 2 ? a : b } },
          { binding: 2, resource: { buffer: l.wt } },
          { binding: 3, resource: { buffer: l.bp } },
          { binding: 4, resource: { buffer: n % 2 ? b : a } },
        ],
      }),
    );
    size = { w, h, dims, rgb, a, b, binds, lastSrc: (net.length - 1) % 2 ? a : b };
    canvas.width = w * scale;
    canvas.height = h * scale;
    ctx.configure({ device, format: "rgba8unorm", usage: GPUTextureUsage.STORAGE_BINDING, alphaMode: "opaque" });
  }

  return {
    f16,
    get scale() {
      return scale;
    },
    /** Swap in a model (ONNX bytes, or already-parsed layers). */
    load(model) {
      for (const l of net ?? []) l.wt.destroy(), l.bp.destroy();
      const layers = Array.isArray(model) ? model : parseModel(model);
      scale = scaleOf(layers);
      net = layers.map((l, n) => {
        const { CI, CO, m, bp } = pack(l);
        return { CI, CO, wt: storage(toT(m)), bp: storage(toT(bp)), pipe: pipe(CONV(f16, CI, CO, n === layers.length - 1, px, wg)) };
      });
      free();
      return layers;
    },
    /** Upscales the video's current frame onto the canvas; resolves with the GPU time in ms. */
    async render(source) {
      if (lost) throw new Error("The GPU was reset");
      const w = source.videoWidth ?? source.displayWidth;
      const h = source.videoHeight ?? source.displayHeight;
      if (!net || !w || !h) return 0;
      if (size?.w !== w || size?.h !== h) alloc(w, h);
      const t0 = performance.now();
      const input = pipe(INPUT(f16));
      const last = net.at(-1);
      const enc = device.createCommandEncoder();
      const pass = enc.beginComputePass();
      const groups = [Math.ceil(w / 8), Math.ceil(h / 8)];
      const convGroups = [Math.ceil(w / wg[0] / px), Math.ceil(h / wg[1])];
      pass.setPipeline(input);
      pass.setBindGroup(
        0,
        device.createBindGroup({
          layout: input.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: { buffer: size.dims } },
            { binding: 1, resource: device.importExternalTexture({ source }) },
            { binding: 2, resource: { buffer: size.rgb } },
          ],
        }),
      );
      pass.dispatchWorkgroups(...groups);
      net.slice(0, -1).forEach((l, n) => {
        pass.setPipeline(l.pipe);
        pass.setBindGroup(0, size.binds[n]);
        pass.dispatchWorkgroups(...convGroups);
      });
      pass.setPipeline(last.pipe);
      pass.setBindGroup(
        0,
        device.createBindGroup({
          layout: last.pipe.getBindGroupLayout(0),
          entries: [
            { binding: 0, resource: { buffer: size.dims } },
            { binding: 1, resource: { buffer: size.lastSrc } },
            { binding: 2, resource: { buffer: last.wt } },
            { binding: 3, resource: { buffer: last.bp } },
            { binding: 4, resource: { buffer: size.rgb } },
            { binding: 5, resource: ctx.getCurrentTexture().createView() },
          ],
        }),
      );
      pass.dispatchWorkgroups(...convGroups);
      pass.end();
      device.queue.submit([enc.finish()]);
      await device.queue.onSubmittedWorkDone();
      return performance.now() - t0;
    },
    destroy() {
      free();
      for (const l of net ?? []) l.wt.destroy(), l.bp.destroy();
      device.destroy();
    },
  };
}
