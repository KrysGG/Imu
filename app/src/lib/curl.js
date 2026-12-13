// Page curl ported from Foldchiyomi's TransitionCurl (webgpuviewer, MIT, (c) 2026 w):
// the fold geometry below follows its curl() line for line, and the fragment shader is its WGSL
// translated to GLSL ES 3.0 for WebGL2. Book mode (two spreads): only the outer half turns, hinged
// at the spine, and its back is the next spread's facing page.
//
// Canonical frame: the sheet is hinged on its left and turns leftward (left-to-right reading);
// right-to-left mirrors x in and out. Page A is the earlier page, the one that turns away; page B
// lies under it. t is 0 with A flat, 1 with A turned over. Distances are in surface widths, y
// scaled by height over width, so the roll stays round.

const RADIUS = 0.085; // curl radius at its largest, as a fraction of the sheet's width
const CORNER_SNAP = 0.14; // how close to top/bottom a grab counts as taking the corner
const AUTO_LIFT = 0.16; // how far a tap-driven turn lifts its corner, fraction of sheet height

const smoothstep = (x) => {
  const e = Math.min(1, Math.max(0, x));
  return e * e * (3 - 2 * e);
};
const clamp = (x, a, b) => Math.min(b, Math.max(a, x));

/**
 * Where the fold lies for one frame.
 * sheet: { hinge, y1, x2, y2 } normalised to the surface (canonical x).
 * gesture: { auto } for a tap/key turn, or { held, grabY, fingerDy, releaseT } for a drag:
 *   grabY where the pointer went down (0..1 of height), fingerDy its vertical travel (fraction of
 *   height), releaseT the t at which it was let go (null while held or for a cancelled turn).
 */
export function geometry(sheet, aspect, t, gesture) {
  const sx1 = sheet.hinge;
  const sx2 = sheet.x2;
  const sy1 = sheet.y1 * aspect;
  const sy2 = sheet.y2 * aspect;
  const width = sx2 - sx1;

  // Turned over is the outer edge mirrored across the hinge, two sheet widths off; the corner
  // starts at the finger's pace and gains toward the end.
  const travel = 2 * width;
  const pace = Math.min(1, 1 / travel);
  const eased = pace * t + (1 - pace) * t * t;
  const px = sx2 - travel * eased;

  const height = sheet.y2 - sheet.y1;
  let grab = gesture.auto ? sheet.y2 : clamp(gesture.grabY, sheet.y1, sheet.y2);
  if (grab - sheet.y1 < CORNER_SNAP * height) grab = sheet.y1;
  if (sheet.y2 - grab < CORNER_SNAP * height) grab = sheet.y2;
  const gy = grab * aspect;

  const fingerDy = (gesture.fingerDy ?? 0) * aspect;
  let dy;
  if (gesture.auto) dy = -AUTO_LIFT * (sy2 - sy1) * Math.sin(Math.PI * t);
  else if (gesture.held) dy = fingerDy * smoothstep(t / 0.06); // eased in: never starts lifted
  else if (gesture.releaseT == null) dy = 0;
  else {
    const tr = gesture.releaseT;
    const envelope = t <= tr ? (tr > 1e-4 ? t / tr : 0) : tr < 1 - 1e-4 ? (1 - t) / (1 - tr) : 0;
    dy = fingerDy * smoothstep(tr / 0.06) * envelope;
  }

  const p0x = sx2;
  const p0y = gy;
  let cx = px;
  let cy = gy + dy;
  // The hinge does not move: the corner stays within its own reach of both ends of it.
  for (let k = 0; k < 3; k++) {
    for (const hy of [sy1, sy2]) {
      const reach = Math.hypot(p0x - sx1, p0y - hy);
      const vx = cx - sx1;
      const vy = cy - hy;
      const l = Math.hypot(vx, vy);
      if (l > reach && l > 0) {
        cx = sx1 + (vx * reach) / l;
        cy = hy + (vy * reach) / l;
      }
    }
  }

  const lift = smoothstep(t / 0.05) * (1 - smoothstep((t - 0.9) / 0.1));
  const dx = p0x - cx;
  const dyc = p0y - cy;
  const dist = Math.hypot(dx, dyc);
  // Lying flat: a fold past the far edge leaves the whole sheet where it is.
  if (dist < 1e-5) return { axisX: sx2 + 10, axisY: 0, nx: 1, ny: 0, radius: 1e-4, lift: 0 };
  const nx = dx / dist;
  const ny = dyc / dist;
  const radius = Math.max(
    Math.min(RADIUS * Math.max(width, 0.3), dist * 0.2) * (1 - smoothstep((t - 0.8) / 0.2)),
    1e-4,
  );
  const back = Math.PI * radius * 0.5;
  const mx = (p0x + cx) * 0.5;
  const my = (p0y + cy) * 0.5;
  return { axisX: mx - nx * back, axisY: my - ny * back, nx, ny, radius, lift };
}

const VERT = `#version 300 es
out vec2 v_uv;
void main() {
  vec2 corners[6] = vec2[](vec2(0,0), vec2(0,1), vec2(1,0), vec2(1,0), vec2(0,1), vec2(1,1));
  vec2 pos = corners[gl_VertexID];
  gl_Position = vec4(pos.x * 2.0 - 1.0, 1.0 - pos.y * 2.0, 0.0, 1.0);
  v_uv = pos;
}`;

const FRAG = `#version 300 es
precision highp float;
uniform vec4 u_sheet;  // the turning sheet, metric: hinge x, top, outer x, bottom
uniform vec4 u_axis;   // a point on the roll's axis, and the unit normal into the lifted part
uniform vec4 u_geom;   // roll radius, height over width, mirrored, book
uniform vec4 u_state;  // turn progress, shadow strength, A drawn, B drawn
uniform vec4 u_paper;  // paper, premultiplied
uniform sampler2D tex_a;
uniform sampler2D tex_b;
in vec2 v_uv;
out vec4 o;

const float PI = 3.14159265;
const vec4 SHEET_BACK = vec4(0.98, 0.98, 0.969, 1.0);

bool mirrored() { return u_geom.z > 0.5; }
bool book() { return u_geom.w > 0.5; }
vec2 tex_uv(vec2 m) { return vec2(mirrored() ? 1.0 - m.x : m.x, m.y / u_geom.y); }
vec4 sample_a(vec2 m) { return u_state.z < 0.5 ? vec4(0.0) : textureLod(tex_a, tex_uv(m), 0.0); }
vec4 sample_b(vec2 m) { return u_state.w < 0.5 ? vec4(0.0) : textureLod(tex_b, tex_uv(m), 0.0); }
vec4 on_paper(vec4 c) { return c + u_paper * (1.0 - c.a); }

float sheet_distance(vec2 p) {
  vec2 c = (u_sheet.xy + u_sheet.zw) * 0.5;
  vec2 half_size = (u_sheet.zw - u_sheet.xy) * 0.5;
  vec2 q = abs(p - c) - half_size;
  return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0);
}
bool in_sheet(vec2 p) { return sheet_distance(p) <= 0.0; }
vec4 shade_over(vec4 c, float a) { return vec4(c.rgb * (1.0 - a), c.a + a * (1.0 - c.a)); }
vec4 front_color(vec2 src) { return on_paper(sample_a(src)); }
// A single page's back: its own print showing faintly through the paper.
// In a book, the back of the turning half is where it lands: B's page mirrored across the spine.
vec4 back_color(vec2 src) {
  if (book()) return on_paper(sample_b(vec2(2.0 * u_sheet.x - src.x, src.y)));
  return mix(on_paper(sample_a(src)), SHEET_BACK, 0.86);
}
vec4 underlay(vec2 p) {
  if (in_sheet(p)) return sample_b(p);
  if (book()) return sample_a(p); // the half that stays put, until the flap covers it
  return mix(sample_a(p), sample_b(p), u_state.x);
}

void main() {
  vec2 q = vec2(mirrored() ? 1.0 - v_uv.x : v_uv.x, v_uv.y);
  vec2 p = vec2(q.x, q.y * u_geom.y);
  vec2 n = u_axis.zw;
  float r = u_geom.x;
  float lift = u_state.y;
  float d = dot(p - u_axis.xy, n);

  // Which layer of the sheet is on top here, and the point of the flat sheet it came from.
  // 0 nothing, 1 front lying flat, 2 front on the roll, 3 back on the roll, 4 back lying flat.
  int layer = 0;
  vec2 src = p;
  float theta = 0.0;
  if (d < 0.0) {
    vec2 flap = p + n * (PI * r - 2.0 * d);
    if (in_sheet(flap)) { layer = 4; src = flap; theta = PI; }
    else if (in_sheet(p)) { layer = 1; }
  } else if (d <= r) {
    float a1 = asin(clamp(d / r, 0.0, 1.0));
    vec2 upper = p + n * (r * (PI - a1) - d);
    vec2 lower = p + n * (r * a1 - d);
    if (in_sheet(upper)) { layer = 3; src = upper; theta = PI - a1; }
    else if (in_sheet(lower)) { layer = 2; src = lower; theta = a1; }
  }

  // Paper darkens into the fold, on both faces, easing off as the sheet lies flat again.
  float crease = 1.0 - 0.14 * lift * exp(min(d, 0.0) / (0.5 * r + 0.01));

  if (layer == 2) {
    float lit = 0.62 + 0.38 * cos(theta);
    vec4 c = front_color(src);
    o = vec4(c.rgb * lit * crease, c.a);
    return;
  }
  if (layer == 3 || layer == 4) {
    float lit = 0.62 + 0.38 * max(-cos(theta), 0.0);
    float g = (theta - 0.72 * PI) / 0.12;
    float gloss = 0.1 * lift * exp(-g * g);
    vec4 c = back_color(src);
    o = vec4(min(c.rgb * lit * crease + gloss * c.a, vec3(c.a)), c.a);
    return;
  }

  vec4 base;
  if (layer == 1) {
    vec4 c = front_color(p);
    base = vec4(c.rgb * crease, c.a);
  } else {
    base = underlay(p);
  }

  // The flap's shadow: soft, just past the edges of the part lying folded over.
  float shadow = 0.0;
  if (d < 0.0) {
    float edge = sheet_distance(p + n * (PI * r - 2.0 * d));
    shadow = 0.32 * lift * (1.0 - smoothstep(0.0, 0.035, edge));
  }
  // The roll's shadow on the page it uncovers, falling away from the curl.
  if (layer == 0 && d > 0.0) {
    vec2 foot = p - n * d + n * (0.5 * PI * r);
    float ends = 1.0 - smoothstep(0.0, 0.03, sheet_distance(foot));
    float thrown = 0.5 * lift * ends * exp(-max(d - 0.5 * r, 0.0) / (0.02 + 0.6 * r));
    shadow = 1.0 - (1.0 - shadow) * (1.0 - thrown);
  }
  if (shadow <= 0.0 && base.a <= 0.0) discard;
  o = shade_over(base, shadow);
}`;

const PAPER = [0.98, 0.98, 0.969, 1];

/** WebGL2 page-curl renderer on a canvas. Pages are uploaded fitted ("contain") to the canvas. */
export function createCurlRenderer(canvas, background = [0, 0, 0]) {
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, premultipliedAlpha: true });
  if (!gl) throw new Error("WebGL2 is not available");

  const compile = (type, src) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    return s;
  };
  const prog = gl.createProgram();
  gl.attachShader(prog, compile(gl.VERTEX_SHADER, VERT));
  gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, FRAG));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
  const loc = Object.fromEntries(
    ["u_sheet", "u_axis", "u_geom", "u_state", "u_paper", "tex_a", "tex_b"].map((n) => [n, gl.getUniformLocation(prog, n)]),
  );
  gl.bindVertexArray(gl.createVertexArray());
  gl.useProgram(prog);
  gl.uniform1i(loc.tex_a, 0);
  gl.uniform1i(loc.tex_b, 1);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); // the shader outputs premultiplied colour

  const scratch = document.createElement("canvas");
  const ctx2d = scratch.getContext("2d");

  return {
    /** Uploads an image fitted to the canvas. Returns { tex, rect: [x1, y1, x2, y2] } in 0..1. */
    upload(bitmap) {
      const W = canvas.width;
      const H = canvas.height;
      const s = Math.min(W / bitmap.width, H / bitmap.height);
      const w = Math.round(bitmap.width * s);
      const h = Math.round(bitmap.height * s);
      const x = Math.floor((W - w) / 2);
      const y = Math.floor((H - h) / 2);
      scratch.width = W;
      scratch.height = H;
      ctx2d.clearRect(0, 0, W, H);
      ctx2d.imageSmoothingQuality = "high";
      ctx2d.drawImage(bitmap, x, y, w, h);
      const tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, scratch);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      return { tex, rect: [x / W, y / H, (x + w) / W, (y + h) / H] };
    },

    release(page) {
      if (page) gl.deleteTexture(page.tex);
    },

    setBackground(rgb) {
      background = rgb;
    },

    dispose() {
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },

    /**
     * Draws one frame. a: the page turning away (or the page shown, when still); b: the page under
     * it, or null. t: turn progress. mirror: right-to-left reading. When both are spreads
     * ({ spine }: the spine's fraction across the image), only the outer half turns.
     */
    draw(a, b, t, mirror, gesture) {
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.clearColor(background[0], background[1], background[2], 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      const page = a ?? b;
      if (!page) return;

      const aspect = canvas.height / canvas.width;
      const r = mirror ? [1 - page.rect[2], page.rect[1], 1 - page.rect[0], page.rect[3]] : page.rect;
      const book = !!(a?.spine && b?.spine);
      const spine = book ? a.rect[0] + a.spine * (a.rect[2] - a.rect[0]) : 0;
      const sheet = { hinge: book ? (mirror ? 1 - spine : spine) : r[0], y1: r[1], x2: r[2], y2: r[3] };
      if (sheet.x2 - sheet.hinge <= 1e-4 || sheet.y2 - sheet.y1 <= 1e-4) return;
      const c = geometry(sheet, aspect, t, gesture);

      gl.uniform4f(loc.u_sheet, sheet.hinge, sheet.y1 * aspect, sheet.x2, sheet.y2 * aspect);
      gl.uniform4f(loc.u_axis, c.axisX, c.axisY, c.nx, c.ny);
      gl.uniform4f(loc.u_geom, c.radius, aspect, mirror ? 1 : 0, book ? 1 : 0);
      gl.uniform4f(loc.u_state, t, c.lift, a ? 1 : 0, b ? 1 : 0);
      gl.uniform4f(loc.u_paper, ...PAPER);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, (a ?? b).tex);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, (b ?? a).tex);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    },
  };
}
