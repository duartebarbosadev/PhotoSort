'use strict';
// What the intro films share: the frame, the palette, the drawn app window, the
// photos, the pointer and the camera. Each film (film.html, organize.html) loads
// this, then says what happens when.
const W = 1920, H = 1080, CX = 960, CY = 432;

// The drawn app window, and the area inside it between its title bar and step tabs.
const WX = 330, WY = 64, WW = 1260, WH = 736, TOP = WY + 46, FOOT = WY + WH - 58;
const TABS = ['Organize', 'Easy Delete', 'Fix Rotation', 'Pick Best', 'Cull', 'Review'];
// The step tabs sit side by side in one pill in the middle of the footer, each
// as wide as its name needs.
const TAB_W = [100, 114, 118, 100, 62, 86];
const TABS_X = CX - TAB_W.reduce((a, b) => a + b, 0) / 2;
const TAB = k => ({ x: TABS_X + TAB_W.slice(0, k).reduce((a, b) => a + b, 0) + TAB_W[k] / 2, y: FOOT + 29 });

// The app's own colours (src/ui/theme.rs).
const BG = '#181818', PANEL = '#1E1E1E', CARD = '#2A2A2A', LINE = '#393939';
const INK = '#EAEAEA', MUTED = '#A8A8A8', FAINT = '#8C8C8C';
// Blue marks what is selected and what can be pressed: lighter as text, deeper as
// a fill. Orange is only for what PhotoSort suggests, gold for stars and folders.
const ACCENT = '#69B3FF', ACCENT_FILL = '#0F6FD1', ON_ACCENT = '#FFFFFF', FOCUS = '#2E93F5';
const SUGGEST = '#FF9D33', ON_SUGGEST = '#1A0D00', GOLD = '#FFD047';
const RED = '#E5554F', GREEN = '#5DBE7E', ON_MARK = '#000000';
const FONT = 'Inter, sans-serif';

// A "photo" is a sky, a sun and two hills in one of these moods.
const PALS = [
  { sky: ['#F8C47C', '#EE7B4D'], sun: '#FFF0CC', hills: ['#B9483B', '#7C2D33'] }, // sunset
  { sky: ['#9BE0E2', '#3F8FC4'], sun: '#F6FDFF', hills: ['#2C6A9E', '#1C4370'] }, // sea
  { sky: ['#DCEBAE', '#7DB877'], sun: '#FDF9DA', hills: ['#3F8558', '#255A43'] }, // forest
];

const canvas = document.getElementById('film');
const c = canvas.getContext('2d');
const icon = new Image();

// ---- maths ---------------------------------------------------------------
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const seg = (t, a, b) => clamp((t - a) / (b - a));
const lerp = (a, b, p) => a + (b - a) * p;
const eoc = t => 1 - Math.pow(1 - t, 3);
const eic = t => t * t * t;
const eio = t => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
function rng(seed) {
  let a = seed * 2654435761 >>> 0;
  return () => {
    a = a + 0x6D2B79F5 | 0;
    let t = Math.imul(a ^ a >>> 15, 1 | a);
    t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
    return ((t ^ t >>> 14) >>> 0) / 4294967296;
  };
}

// ---- drawing helpers -----------------------------------------------------
function rr(x, y, w, h, r) { c.beginPath(); c.roundRect(x, y, w, h, r); }
function font(size, weight = 400, spacing = 0) {
  c.font = `${weight} ${size}px ${FONT}`;
  c.letterSpacing = `${spacing}px`;
}
function text(s, x, y, color, align = 'left') {
  c.fillStyle = color; c.textAlign = align; c.textBaseline = 'alphabetic';
  c.fillText(s, x, y);
}
// Words that slide up into place behind a mask, one after another, and leave
// the same way. `enter(k)` and `leave` run 0..1.
function slideWords(str, cx, baseline, size, color, enter, leave = 0) {
  const words = str.split(/(?<= )/), full = c.measureText(str).width, x0 = cx - full / 2;
  c.save(); c.beginPath(); c.rect(x0 - 40, baseline - size * 0.98, full + 80, size * 1.3); c.clip();
  c.textAlign = 'left'; c.textBaseline = 'alphabetic'; c.fillStyle = color;
  words.forEach((word, k) => {
    const dy = (1 - eoc(enter(k))) * size * 1.35 - eic(leave) * size * 1.35;
    c.fillText(word, x0 + c.measureText(words.slice(0, k).join('')).width, baseline + dy);
  });
  c.restore();
}
// One photo. `focus` 1 is sharp and in front; 0 is far behind, soft and dim.
// `tall` makes it a portrait photo w wide; `person` puts someone in it.
function photo(o) {
  const { x, y, w, rot = 0, scale = 1, focus = 1, dim = 0, pal = 0, seed = 1, soft = 0, sun = 0, rack = 0, alpha = 1, tall = false, person = 0 } = o;
  if (scale <= 0.004) return;
  const h = tall ? w / 0.75 : w * 0.75, P = PALS[pal], rnd = rng(seed), r = Math.min(w, h) * 0.11, far = 1 - focus * (1 - 0.72 * rack);
  c.save();
  c.translate(x, y); c.rotate(rot); c.scale(scale, scale); c.globalAlpha *= alpha * lerp(1, 0.5, far);
  if (far > 0.02) c.filter = `blur(${(26 * Math.pow(far, 1.3)).toFixed(2)}px)`;
  c.save();
  c.shadowColor = `rgba(0,0,0,${0.5 * (1 - far)})`; c.shadowBlur = h * 0.3 * scale; c.shadowOffsetY = h * 0.09 * scale;
  c.fillStyle = P.hills[1]; rr(-w / 2, -h / 2, w, h, r); c.fill();
  c.restore();
  rr(-w / 2, -h / 2, w, h, r); c.clip();
  if (soft > 0) c.filter = `blur(${(soft * w / 220 + 26 * Math.pow(far, 1.3)).toFixed(2)}px)`;
  const sky = c.createLinearGradient(0, -h / 2, 0, h / 2);
  sky.addColorStop(0, P.sky[0]); sky.addColorStop(1, P.sky[1]);
  c.fillStyle = sky; c.fillRect(-w, -h, 2 * w, 2 * h);
  const sx = -w / 2 + w * (0.26 + 0.48 * rnd() + sun), sy = -h / 2 + h * (0.26 + 0.1 * rnd());
  c.fillStyle = P.sun; c.beginPath(); c.arc(sx, sy, h * 0.115, 0, 7); c.fill();
  const hill = (base, amp, color) => {
    const p1 = rnd() * 7, p2 = rnd() * 7, f1 = 2 + rnd() * 2, f2 = 5 + rnd() * 3;
    c.fillStyle = color; c.beginPath(); c.moveTo(-w, h);
    for (let i = -4; i <= 28; i++) {
      const u = i / 24;
      c.lineTo(-w / 2 + u * w, -h / 2 + h * (base + amp * Math.sin(u * f1 + p1) + amp * 0.45 * Math.sin(u * f2 + p2)));
    }
    c.lineTo(w, h); c.fill();
  };
  hill(0.6, 0.09, P.hills[0]);
  hill(0.8, 0.055, P.hills[1]);
  if (person) {
    // Someone standing in the photo: a head and shoulders, `person` across it.
    const px = -w / 2 + w * person, s = Math.min(w, h) * 0.34;
    c.fillStyle = 'rgba(28,24,30,0.88)';
    c.beginPath(); c.arc(px, h / 2 - s * 1.05, s * 0.22, 0, 7); c.fill();
    c.beginPath(); c.moveTo(px - s * 0.42, h / 2 + 2); c.quadraticCurveTo(px - s * 0.4, h / 2 - s * 0.72, px, h / 2 - s * 0.76);
    c.quadraticCurveTo(px + s * 0.4, h / 2 - s * 0.72, px + s * 0.42, h / 2 + 2); c.closePath(); c.fill();
  }
  const shade = Math.max(dim, 0.4 * far, 0.55 * rack);
  if (shade > 0) { c.fillStyle = `rgba(22,22,22,${shade})`; c.fillRect(-w, -h, 2 * w, 2 * h); }
  c.restore();
}
function check(x, y, s, color, lw = 0.2) {
  c.save(); c.translate(x, y); c.scale(s, s);
  c.strokeStyle = color; c.lineWidth = lw; c.lineCap = 'round'; c.lineJoin = 'round';
  c.beginPath(); c.moveTo(-0.42, 0.02); c.lineTo(-0.13, 0.3); c.lineTo(0.44, -0.3); c.stroke();
  c.restore();
}
function cross(x, y, s, color, lw = 0.2) {
  c.save(); c.translate(x, y); c.scale(s, s);
  c.strokeStyle = color; c.lineWidth = lw; c.lineCap = 'round';
  c.beginPath(); c.moveTo(-0.32, -0.32); c.lineTo(0.32, 0.32); c.moveTo(0.32, -0.32); c.lineTo(-0.32, 0.32); c.stroke();
  c.restore();
}
function star(x, y, r, color) {
  c.fillStyle = color; c.beginPath();
  for (let i = 0; i < 10; i++) {
    const a = -Math.PI / 2 + i * Math.PI / 5, q = i % 2 ? r * 0.46 : r;
    c.lineTo(x + Math.cos(a) * q, y + Math.sin(a) * q);
  }
  c.closePath(); c.lineJoin = 'round'; c.fill();
}
// Icons on a 24-unit grid, centred on (x, y).
function glyph(kind, x, y, s, color) {
  c.save(); c.translate(x, y); c.scale(s, s);
  c.strokeStyle = color; c.lineWidth = 2; c.lineCap = 'round'; c.lineJoin = 'round';
  c.beginPath();
  if (kind === 'folder') {
    c.moveTo(-10, -7); c.lineTo(-10, 8); c.lineTo(10, 8); c.lineTo(10, -4.5); c.lineTo(0, -4.5); c.lineTo(-3, -8); c.lineTo(-10, -8); c.closePath();
  } else if (kind === 'trash') {
    c.moveTo(-8, -6); c.lineTo(8, -6); c.moveTo(-3, -6); c.lineTo(-3, -9); c.lineTo(3, -9); c.lineTo(3, -6);
    c.moveTo(-6, -6); c.lineTo(-5, 9); c.lineTo(5, 9); c.lineTo(6, -6);
    c.moveTo(-2, -1.5); c.lineTo(-2, 4.5); c.moveTo(2, -1.5); c.lineTo(2, 4.5);
  } else if (kind === 'left' || kind === 'right') {
    const d = kind === 'left' ? 1 : -1;
    c.moveTo(3 * d, -6); c.lineTo(-3 * d, 0); c.lineTo(3 * d, 6);
  } else if (kind === 'rotate') {
    // Three quarters of a circle, ending in an arrowhead that points anticlockwise.
    c.arc(0, 0, 7.5, -Math.PI * 0.35, Math.PI * 1.1, false); c.stroke();
    const a = -Math.PI * 0.35, px = 7.5 * Math.cos(a), py = 7.5 * Math.sin(a);
    c.beginPath(); c.moveTo(px + 5.4 * Math.sin(a), py - 5.4 * Math.cos(a));
    c.lineTo(px + 4.3 * Math.cos(a), py + 4.3 * Math.sin(a)); c.lineTo(px - 4.3 * Math.cos(a), py - 4.3 * Math.sin(a)); c.closePath();
    c.fillStyle = color; c.fill();
  }
  c.stroke(); c.restore();
}
function badge(x, y, r, color, kind, grow = 1) {
  if (grow <= 0.004) return;
  c.save(); c.translate(x, y); c.scale(grow, grow);
  c.shadowColor = 'rgba(0,0,0,0.35)'; c.shadowBlur = 14; c.shadowOffsetY = 4;
  c.fillStyle = color; c.beginPath(); c.arc(0, 0, r, 0, 7); c.fill(); c.shadowColor = 'transparent';
  if (kind === 'check') check(0, 0, r * 1.25, ON_MARK);
  else if (kind === 'cross') cross(0, 0, r * 1.25, ON_MARK);
  else star(0, 1, r * 0.58, ON_SUGGEST);
  c.restore();
}

// ---- where a photo is ---------------------------------------------------------
// Where a photo rests when nothing is using it: far behind, drifting round `home`.
function drift(home, k, t) {
  return { x: home.x + Math.sin(t * 0.31 + k) * 26, y: home.y + Math.cos(t * 0.27 + 2 * k) * 18, w: home.w, rot: home.rot + Math.sin(t * 0.2 + k) * 0.04, focus: 0, scale: 1, dim: 0, z: -1 };
}
// Below RESTING a photo is behind the window; by CROSSED it is fully in front.
const RESTING = 0.03, CROSSED = 0.7;
const front = (x, y, w, more = {}) => ({ x, y, w, rot: 0, focus: 1, scale: 1, dim: 0, z: 0, ...more });
function mix(a, b, p) {
  const out = {};
  for (const key of ['x', 'y', 'w', 'rot', 'focus', 'scale', 'dim']) out[key] = lerp(a[key], b[key], p);
  out.z = p < 0.5 ? a.z : b.z;
  return out;
}

// Runs `body` in a photo's own space: centred on it, turned and scaled with it.
function onPhoto(pose, body) {
  if (pose.scale <= 0.004) return;
  c.save(); c.translate(pose.x, pose.y); c.rotate(pose.rot); c.scale(pose.scale, pose.scale); body(pose.w, pose.w * 0.75); c.restore();
}

// ---- backdrop -----------------------------------------------------------------
let noise;
function makeNoise() {
  noise = document.createElement('canvas'); noise.width = W; noise.height = H;
  const n = noise.getContext('2d'), img = n.createImageData(W, H), rnd = rng(7);
  for (let i = 0; i < img.data.length; i += 4) {
    const v = rnd() * 255 | 0;
    img.data[i] = img.data[i + 1] = img.data[i + 2] = v; img.data[i + 3] = 7;
  }
  n.putImageData(img, 0, 0);
}
function backdrop(t) {
  c.fillStyle = BG; c.fillRect(0, 0, W, H);
  const gx = CX + Math.sin(t * 0.23) * 90, gy = CY + 40 + Math.cos(t * 0.19) * 50;
  const glow = c.createRadialGradient(gx, gy, 0, gx, gy, 1000);
  glow.addColorStop(0, 'rgba(46,147,245,0.15)'); glow.addColorStop(0.45, 'rgba(46,147,245,0.05)'); glow.addColorStop(1, 'rgba(46,147,245,0)');
  c.fillStyle = glow; c.fillRect(0, 0, W, H);
}
function vignette() {
  const edge = c.createRadialGradient(CX, 540, 520, CX, 540, 1250);
  edge.addColorStop(0, 'rgba(0,0,0,0)'); edge.addColorStop(1, 'rgba(0,0,0,0.5)');
  c.fillStyle = edge; c.fillRect(0, 0, W, H);
}

// ---- the window -------------------------------------------------------------
const wire = a => `rgba(234,234,234,${a})`;
// A rounded outline drawn on from its top-left corner: `p` 0 is none of it, 1 all.
function trace(x, y, w, h, r, p, color = wire(0.3), lw = 2) {
  if (p <= 0.004) return;
  const around = 2 * (w + h);
  c.strokeStyle = color; c.lineWidth = lw; c.lineCap = 'round';
  if (p < 1) c.setLineDash([around * p, around]);
  rr(x, y, w, h, r); c.stroke(); c.setLineDash([]);
}
// The window: its outline, traced on as `drawn` goes 0 to 1, and inside it, as
// `fit` does, the top bar's line and the step tabs. `pos` is the lit tab (null
// for none), filled blue, and `press` how far it is pressed; `rise(k)` is 0
// once tab k's name is in place.
function appFrame(drawn, fit, pos, press, rise) {
  if (drawn <= 0.004) return;
  if (fit > 0) {
    c.save(); rr(WX, WY, WW, WH, 22); c.clip();
    c.fillStyle = `rgba(22,22,22,${0.8 * fit})`; c.fillRect(WX, WY, WW, WH);
    // The title bar and the step tabs open out from the middle.
    c.fillStyle = wire(0.14); c.fillRect(CX - WW / 2 * fit, TOP, WW * fit, 2); c.fillRect(CX - WW / 2 * fit, FOOT, WW * fit, 2);
    const all = TAB_W.reduce((a, b) => a + b, 0), grow = eoc(fit);
    c.fillStyle = `rgba(0,0,0,${0.22 * grow})`; c.strokeStyle = wire(0.1 * grow); c.lineWidth = 1.5;
    rr(CX - (all / 2 + 5) * grow, FOOT + 9, (all + 10) * grow, 40, 12); c.fill(); c.stroke();
    if (pos !== null) {
      // The lit tab's fill slides from one tab to the next.
      const a = Math.floor(pos), b = Math.min(5, a + 1), f = pos - a, x = lerp(TAB(a).x, TAB(b).x, f), w = lerp(TAB_W[a], TAB_W[b], f);
      c.fillStyle = ACCENT_FILL; c.globalAlpha *= 1 - 0.25 * press; rr(x - w / 2 + 3, FOOT + 13, w - 6, 32, 9); c.fill(); c.globalAlpha /= 1 - 0.25 * press;
    }
    TABS.forEach((name, k) => {
      font(17, pos !== null && Math.abs(pos - k) < 0.5 ? 600 : 500, -0.1);
      text(name, TAB(k).x, FOOT + 35 + 60 * rise(k), pos !== null && Math.abs(pos - k) < 0.5 ? ON_ACCENT : wire(0.62), 'center');
    });
    c.restore();
  }
  // The outline runs both ways round from the top-left corner and closes at the far one.
  const around = 2 * (WW + WH), half = around * drawn / 2;
  c.strokeStyle = wire(0.45); c.lineWidth = 2.5; c.lineCap = 'round';
  rr(WX, WY, WW, WH, 22);
  if (drawn < 1) {
    c.setLineDash([half, around - half]); c.stroke();
    c.lineDashOffset = half - around; c.stroke();
    // A bright tip leads each end while it is still drawing.
    const tip = Math.min(70, half), glow = Math.sin(Math.PI * drawn);
    c.strokeStyle = `rgba(46,147,245,${glow})`; c.lineWidth = 4;
    c.setLineDash([tip, around - tip]); c.lineDashOffset = tip - half; c.stroke();
    c.lineDashOffset = half - around; c.stroke();
    c.setLineDash([]); c.lineDashOffset = 0;
  } else c.stroke();
}
// The icon and name: large in the middle (`fly` 0) or in the window's title bar (1).
function wordmark(fly, grow, enter, y = 312) {
  const big = 120;
  font(big, 600, -4);
  const width = c.measureText('PhotoSort').width, size = lerp(170, 26, fly) * grow;
  if (size > 1) c.drawImage(icon, lerp(CX, WX + 30, fly) - size / 2, lerp(y, WY + 23, fly) - size / 2, size, size);
  c.save();
  c.translate(lerp(CX - 2, WX + 52 + width * 19 / big / 2, fly), lerp(y + 196, WY + 30, fly)); c.scale(lerp(1, 19 / big, fly), lerp(1, 19 / big, fly));
  font(big, 600, -4 * (1 - fly));
  slideWords('PhotoSort', 0, 0, big, INK, () => enter);
  c.restore();
}
function chip(label, x, y, color, grow, outline = false) {
  if (grow <= 0.004) return;
  font(20, 600, 0);
  const w = c.measureText(label).width + 32;
  c.save(); c.translate(x - w / 2, y); c.scale(grow, grow);
  rr(-w / 2, -19, w, 38, 19);
  if (outline) { c.fillStyle = '#1A1A1A'; c.fill(); c.strokeStyle = color; c.lineWidth = 2; c.stroke(); } else { c.fillStyle = color; c.fill(); }
  text(label, 0, 7, outline ? color : ON_MARK, 'center');
  c.restore();
}
const pressAt = (s, at) => Math.sin(Math.PI * seg(s, at, at + 0.4));

// ---- the pointer ---------------------------------------------------------------
// `stops` say where it goes and what it presses; it sets off before each stop to
// arrive on time (`travel` seconds before, 0.6 unless the stop says). A stop may
// `click`, and may `hold` the button down until the next one.
function drawPointer(stops, t, show) {
  const next = stops.findIndex(stop => stop.t > t), to = stops[next] || stops[stops.length - 1], from = stops[Math.max(0, (next < 0 ? stops.length : next) - 1)];
  const p = eio(seg(t, Math.max(from.t + 0.12, to.t - (to.travel || 0.6)), to.t - 0.03));
  const x = lerp(from.x, to.x, p), y = lerp(from.y, to.y, p);
  if (show <= 0.004) return;
  stops.forEach(stop => {
    const ring = seg(t, stop.t, stop.t + 0.5);
    if (!stop.click || ring <= 0 || ring >= 1) return;
    c.strokeStyle = `rgba(46,147,245,${1 - ring})`; c.lineWidth = 4 * (1 - ring) + 1; c.beginPath(); c.arc(stop.x, stop.y - 4, 12 + 44 * eoc(ring), 0, 7); c.stroke();
  });
  const press = Math.max(from.hold && t >= from.t ? 0.8 : 0, ...stops.map(stop => (stop.click ? Math.sin(Math.PI * seg(t, stop.t - 0.08, stop.t + 0.22)) : 0)));
  c.save(); c.translate(x, y); c.scale(show * (1.25 - 0.2 * press), show * (1.25 - 0.2 * press));
  c.shadowColor = 'rgba(0,0,0,0.5)'; c.shadowBlur = 12; c.shadowOffsetY = 4;
  c.beginPath(); c.moveTo(0, 0); c.lineTo(0, 26); c.lineTo(7, 20); c.lineTo(12, 31); c.lineTo(16.5, 29); c.lineTo(11.5, 18.5); c.lineTo(20, 18.5); c.closePath();
  c.fillStyle = '#F4F4F4'; c.fill(); c.shadowColor = 'transparent';
  c.strokeStyle = '#141414'; c.lineWidth = 2.2; c.lineJoin = 'round'; c.stroke();
  c.restore();
}

// ---- the camera ----------------------------------------------------------------
// The view at `t`. The window fills the frame; a slow push and drift keeps every
// frame moving, what is far moves more, and the view leans in on `lean` (a point
// in the window and an `amount`). `window()` sets the view for what is drawn on
// the window; `photo(p)` draws one photo, whose distance follows its focus so
// that it glides between the far layer and the window.
function viewAt(t, lean) {
  const zoom = 1.13 * (1 + 0.012 * Math.sin(t * 0.33 - 1.2)), dx = 12 * Math.sin(t * 0.29), dy = 7 * Math.cos(t * 0.24);
  const camera = (depth, scale, midY) => {
    const tx = CX + (lean.x - CX) * 1.13, ty = 540 + (lean.y - CY) * 1.13, push = 1 + 0.17 * lean.amount / depth;
    c.translate(tx, ty); c.scale(push, push); c.translate(-tx, -ty);
    c.translate(CX + dx * depth, 540 + dy * depth); c.scale(scale, scale); c.translate(-CX, -midY);
  };
  return {
    window: () => camera(1, zoom, CY),
    photo: (p, more, paint = photo) => { c.save(); camera(lerp(2.4, 1, p.focus), lerp(zoom / 1.1, zoom, p.focus), lerp(540, CY, p.focus)); paint({ ...p, ...more }); c.restore(); },
  };
}

// ---- what the films of the steps share ----------------------------------------------
// Where the `n`th of a step film's photos drifts when it is far behind the window.
function farHome(n) {
  const rnd = rng(300 + n), b = lerp(-3.55, 0.4, (n * 8 % 21) / 20), reach = n % 2 ? 1.12 : 0.94;
  return { x: CX + Math.cos(b) * 860 * reach, y: 520 + Math.sin(b) * 470 * reach, w: 280 + rnd() * 120, rot: (rnd() - 0.5) * 0.5 };
}
// Words that slide up into place like slideWords, from a left edge.
function slideLeft(str, x, baseline, size, color, enter, leave = 0) {
  c.save(); c.translate(x + c.measureText(str).width / 2, 0); slideWords(str, 0, baseline, size, color, () => enter, leave); c.restore();
}
// The same, up to a right edge.
function slideRight(str, x, baseline, size, color, enter, leave = 0) {
  slideLeft(str, x - c.measureText(str).width, baseline, size, color, enter, leave);
}
// More icons on the kit's 24-unit grid.
function symbol(kind, x, y, s, color) {
  c.save(); c.translate(x, y); c.scale(s, s);
  c.strokeStyle = color; c.fillStyle = color; c.lineWidth = 2; c.lineCap = 'round'; c.lineJoin = 'round';
  c.beginPath();
  if (kind === 'drive') {
    c.roundRect(-9, -7, 18, 6, 2); c.roundRect(-9, 1, 18, 6, 2); c.stroke();
    c.beginPath(); c.arc(-5, -4, 1.2, 0, 7); c.arc(-5, 4, 1.2, 0, 7); c.fill();
  } else if (kind === 'caret') {
    c.moveTo(-5, -2.5); c.lineTo(0, 2.5); c.lineTo(5, -2.5); c.stroke();
  } else if (kind === 'search') {
    c.arc(-1.5, -1.5, 6, 0, 7); c.moveTo(3, 3); c.lineTo(8, 8); c.stroke();
  } else if (kind === 'plus') {
    c.moveTo(-5, 0); c.lineTo(5, 0); c.moveTo(0, -5); c.lineTo(0, 5); c.stroke();
  } else if (kind === 'check') {
    c.moveTo(-5, 0); c.lineTo(-1.5, 3.5); c.lineTo(5, -4); c.stroke();
  } else if (kind === 'undo') {
    // Up, round to the left, and back: the arrow of Undo.
    c.moveTo(6, 7); c.lineTo(6, 1); c.arc(1, 1, 5, 0, -Math.PI / 2, true); c.lineTo(-6, -4); c.stroke();
    c.beginPath(); c.moveTo(-3, -7.5); c.lineTo(-6.5, -4); c.lineTo(-3, -0.5); c.stroke();
  } else if (kind === 'star') {
    // An outlined star, as PhotoSort marks the photo it would keep.
    for (let i = 0; i < 10; i++) {
      const a = -Math.PI / 2 + i * Math.PI / 5, q = i % 2 ? 3.2 : 7;
      c.lineTo(Math.cos(a) * q, Math.sin(a) * q + 0.5);
    }
    c.closePath(); c.lineWidth = 1.6; c.stroke();
  } else if (kind === 'image') {
    c.roundRect(-8, -6, 16, 12, 2); c.moveTo(-8, 4); c.lineTo(-3, -1); c.lineTo(2, 4); c.moveTo(0, 2); c.lineTo(3, -1); c.lineTo(8, 4); c.stroke();
  }
  c.restore();
}
// A row of segments on a dark track, the `selected` one raised, centred
// vertically on `y` from `x`; returns each segment's centre and width. `hover`
// lightens one segment.
function segmented(x, y, labels, selected, size = 15, hover = -1) {
  font(size, 500, 0);
  const widths = labels.map(label => c.measureText(label).width + 22), h = size * 1.85;
  const all = widths.reduce((a, b) => a + b, 0) + 6;
  c.fillStyle = 'rgba(0,0,0,0.3)'; rr(x, y - h / 2 - 3, all, h + 6, 10); c.fill();
  let at = x + 3;
  const out = labels.map((label, i) => {
    const w = widths[i], mid = at + w / 2;
    if (i === selected) { c.fillStyle = wire(0.17); rr(at, y - h / 2, w, h, 8); c.fill(); }
    else if (i === hover) { c.fillStyle = wire(0.07); rr(at, y - h / 2, w, h, 8); c.fill(); }
    text(label, mid, y + size * 0.36, i === selected ? INK : wire(0.66), 'center');
    at += w;
    return { x: mid, w };
  });
  out.right = x + all;
  return out;
}
// The photo size slider: a small picture, the track and a large picture.
function sizeSlider(x, y, at = 0.12) {
  symbol('image', x + 8, y, 0.62, wire(0.6));
  c.fillStyle = wire(0.16); rr(x + 22, y - 2, 96, 4, 2); c.fill();
  c.strokeStyle = wire(0.75); c.lineWidth = 2; c.fillStyle = '#1E1E1E'; c.beginPath(); c.arc(x + 26 + 88 * at, y, 7, 0, 7); c.fill(); c.stroke();
  symbol('image', x + 134, y, 0.9, wire(0.6));
  return x + 146;
}
// Accept all suggestions, centred on (x, y): grey and waiting, filled blue as
// it is pressed (`press`), then "Undo Accept all" once it has done its work (`done`).
function acceptAll(x, y, press, done, size = 15) {
  font(size, 500, 0);
  const undo = done > 0.5, label = undo ? 'Undo Accept all' : 'Accept all suggestions', w = c.measureText(label).width + (undo ? 46 : 28), h = size * 2.05;
  c.save(); c.translate(x - w / 2, y); c.scale(1 - 0.06 * press, 1 - 0.06 * press);
  c.fillStyle = press > 0.05 ? `rgba(15,111,209,${press})` : wire(0.09); rr(-w / 2, -h / 2, w, h, 9); c.fill();
  const ink = press > 0.4 ? ON_ACCENT : wire(0.85);
  if (undo) { symbol('undo', -w / 2 + 19, 0, 0.82, ink); text(label, -w / 2 + 34, size * 0.36, ink); } else text(label, 0, size * 0.36, ink, 'center');
  c.restore();
  return w;
}
// A card's "Accept suggestion", filled orange, with its right edge at x.
function acceptSuggestion(right, y, alpha = 1, size = 14) {
  if (alpha <= 0.01) return;
  font(size, 600, 0);
  const w = c.measureText('Accept suggestion').width + 38;
  c.save(); c.globalAlpha *= alpha;
  c.fillStyle = SUGGEST; rr(right - w, y - 12.5, w, 25, 8); c.fill();
  symbol('check', right - w + 15, y, 0.62, ON_SUGGEST); text('Accept suggestion', right - w + 26, y + 5, ON_SUGGEST);
  c.restore();
}
// "Undo" (or `label`) with its arrow, in blue, with its right edge at x, sliding in.
function undoLink(right, y, enter, size = 14, label = 'Undo') {
  if (enter <= 0.01) return;
  font(size, 500, 0);
  const w = c.measureText(label).width;
  c.save(); c.globalAlpha *= eoc(enter);
  symbol('undo', right - w - 13, y - 1, 0.72, ACCENT); text(label, right - w, y + 5, ACCENT);
  c.restore();
}
// The Trash mark at a photo's top-right corner (right edge x, top y), growing in.
function trashPill(right, y, grow, size = 14) {
  if (grow <= 0.01) return;
  font(size, 600, 0);
  const w = c.measureText('Trash').width + 36;
  c.save(); c.translate(right - w / 2, y + 13); c.scale(grow, grow);
  c.fillStyle = RED; rr(-w / 2, -13, w, 26, 8); c.fill();
  glyph('trash', -w / 2 + 14, 0, 0.58, ON_MARK); text('Trash', -w / 2 + 25, 5, ON_MARK);
  c.restore();
  return w;
}
// The outlined star PhotoSort puts on the photo it would keep, in a dark box
// with its right edge at x and top at y.
function keeperStar(right, y, grow) {
  if (grow <= 0.01) return;
  c.save(); c.translate(right - 13, y + 13); c.scale(grow, grow);
  c.fillStyle = 'rgba(18,18,18,0.8)'; rr(-13, -13, 26, 26, 7); c.fill();
  symbol('star', 0, 0, 1, SUGGEST);
  c.restore();
}
// The panel beside a card grid, `box` {x, y, w, h}, sliding in from the right
// as `open` goes 0 to 1: the opened card's `shots` large and numbered in one
// row (each a photo with how far it is `going` to the Trash and whether it is
// the `best`), and under them the arrows, a numbered Keep / Trash switch for
// each photo (marked once `decided`), Focus and the view. `press` is how far
// switch `pressed` is pushed in, `closing` how far the close button is.
// The bar's pieces from its left edge, for `n` photos: where each switch is,
// and how wide the whole bar is.
function panelBar(n) {
  const switches = Array.from({ length: n }, (_, i) => 84 + 26 + 58 * i);
  const after = 84 + 58 * n + 12;
  return { switches, focus: after + 14, fit: after + 92, width: after + 280 };
}
const panelSwitch = (box, i, n = 2) => { const bar = panelBar(n); return { x: box.x + box.w / 2 - bar.width / 2 + bar.switches[i], y: box.y + box.h - 44 }; };
function comparePanel(box, open, shots, { decided = 0, pressed = -1, press = 0, closing = 0, facts = null } = {}) {
  if (open <= 0.004) return;
  const n = shots.length, big = (box.w - 16 * (n + 1)) / n, bigY = box.y + 64 + big * 0.375, bigX = i => box.x + 16 + big / 2 + i * (big + 16);
  c.save(); c.translate(lerp(WX + WW + 20, box.x, open) - box.x, 0);
  c.save(); c.shadowColor = 'rgba(0,0,0,0.5)'; c.shadowBlur = 40; c.fillStyle = '#1C1C1C'; rr(box.x, box.y, box.w, box.h, 14); c.fill(); c.restore();
  c.strokeStyle = wire(0.08); c.lineWidth = 1.5; rr(box.x, box.y, box.w, box.h, 14); c.stroke();
  cross(box.x + box.w - 26, box.y + 26, 18, wire(0.7 + 0.3 * closing), 0.1);
  shots.forEach((shot, i) => {
    const top = bigY - big * 0.375;
    font(15, 500, 0); text(String(i + 1), bigX(i) - big / 2 + 2, top - 12, MUTED);
    photo({ ...shot, x: bigX(i), y: bigY, w: big, dim: 0.35 * shot.going });
    if (shot.going > 0.01) { c.strokeStyle = RED; c.lineWidth = 4 * shot.going; rr(bigX(i) - big / 2, top, big, big * 0.75, big * 0.08); c.stroke(); }
    const pill = trashPill(bigX(i) + big / 2 - 10, top + 10, shot.going) || 0;
    if (shot.best) keeperStar(bigX(i) + big / 2 - 10 - (pill + 6) * shot.going, top + 10, 1);
    // What tells them apart, under each one.
    if (facts && facts[i]) {
      font(15, 400, 0);
      const parts = facts[i].map(([fact], m) => (m ? ' · ' : '') + fact), all = c.measureText(parts.join('')).width;
      let x = bigX(i) - all / 2;
      parts.forEach((part, m) => { text(part, x, top + big * 0.75 + 26, facts[i][m][1] ? GREEN : MUTED); x += c.measureText(part).width; });
    }
  });
  // The bar: arrows, a switch per photo, Focus, then the view.
  const bar = panelBar(n), y = box.y + box.h - 44, left = box.x + box.w / 2 - bar.width / 2;
  c.fillStyle = '#282828'; rr(left, y - 24, bar.width, 48, 24); c.fill();
  glyph('left', left + 30, y, 0.85, wire(0.75)); glyph('right', left + 60, y, 0.85, wire(0.75));
  c.fillStyle = wire(0.1); [left + 84, left + bar.focus - 14, left + bar.fit - 18].forEach(x => c.fillRect(x, y - 14, 1.5, 28));
  shots.forEach((shot, i) => {
    const sx = left + bar.switches[i], push = i === pressed ? press : 0;
    c.save(); c.translate(sx, y); c.scale(1 - 0.1 * push, 1 - 0.1 * push);
    c.fillStyle = wire(0.08 + 0.15 * push); rr(-26, -15, 52, 30, 8); c.fill();
    font(15, 600, 0); text(String(i + 1), -12, 5, decided > 0.5 ? (shot.going > 0.5 ? RED : GREEN) : INK);
    if (decided > 0.5) { if (shot.going > 0.5) glyph('trash', 10, 0, 0.58, RED); else symbol('check', 10, 0, 0.7, GREEN); }
    c.restore();
  });
  font(15, 500, 0); text('Focus', left + bar.focus, y + 5, wire(0.8));
  text('Fit', left + bar.fit, y + 5, wire(0.7)); text('1:1', left + bar.fit + 30, y + 5, wire(0.7));
  c.fillStyle = wire(0.16); rr(left + bar.fit + 62, y - 2, 46, 4, 2); c.fill();
  c.strokeStyle = wire(0.75); c.lineWidth = 2; c.fillStyle = '#282828'; c.beginPath(); c.arc(left + bar.fit + 66, y, 6, 0, 7); c.fill(); c.stroke();
  font(13, 500, 0); text('100%', left + bar.fit + 116, y + 5, wire(0.7));
  c.restore();
}
// A note under a bar on what the choice just made is for: its name, large,
// and one short line. It rises in at `at`, stays `length` seconds, points up
// at `x0` and keeps clear of the window's edges.
function barNote(t, at, length, title, line, x0, y) {
  const g = eoc(seg(t, at + 0.35, at + 0.7)) * (1 - eic(seg(t, at + length - 0.3, at + length)));
  if (g <= 0.01) return;
  font(26, 600, -0.4);
  const tw = c.measureText(title).width;
  font(19, 400, 0);
  const lw = c.measureText(line).width, w = Math.max(tw, lw) + 44, h = 92;
  const x = clamp(x0 - 50, WX + 20, WX + WW - 20 - w);
  c.save(); c.globalAlpha *= g; c.translate(0, 10 * (1 - g));
  c.save(); c.shadowColor = 'rgba(0,0,0,0.55)'; c.shadowBlur = 30; c.shadowOffsetY = 8;
  c.fillStyle = '#282828'; rr(x, y, w, h, 14); c.fill(); c.restore();
  c.strokeStyle = 'rgba(46,147,245,0.85)'; c.lineWidth = 2; rr(x, y, w, h, 14); c.stroke();
  // A small point up at the control it is about.
  const px = clamp(x0, x + 24, x + w - 24);
  c.fillStyle = '#282828'; c.beginPath(); c.moveTo(px - 10, y + 1); c.lineTo(px, y - 10); c.lineTo(px + 10, y + 1); c.fill();
  c.strokeStyle = 'rgba(46,147,245,0.85)'; c.beginPath(); c.moveTo(px - 10, y); c.lineTo(px, y - 10); c.lineTo(px + 10, y); c.stroke();
  font(26, 600, -0.4); text(title, x + 22, y + 38, INK);
  font(19, 400, 0); text(line, x + 22, y + 70, wire(0.8));
  c.restore();
}
// A card of keyboard shortcuts, top-left at (x, y): each row its keys and what
// they do. It rises in at `at` and stays `length` seconds. `presses` lists
// [key, time] or [key, time, row]: that key (in that row only, when given)
// lights up and sinks as it is pressed.
function keyCap(label, x, y, lit) {
  font(16, 600, 0);
  const w = Math.max(34, c.measureText(label).width + 20);
  c.fillStyle = 'rgba(0,0,0,0.45)'; rr(x, y + 3, w, 34, 8); c.fill();
  c.fillStyle = lit > 0.05 ? `rgba(15,111,209,${0.35 + 0.65 * lit})` : '#383838'; rr(x, y + 2 * lit, w, 34, 8); c.fill();
  text(label, x + w / 2, y + 23 + 2 * lit, lit > 0.5 ? ON_ACCENT : INK, 'center');
  return w;
}
function keysCard(t, at, length, rows, x, y, presses = []) {
  const g = eoc(seg(t, at, at + 0.35)) * (1 - eic(seg(t, at + length - 0.3, at + length)));
  if (g <= 0.01) return;
  const lit = (key, row) => Math.max(0, ...presses.filter(([k, , r]) => k === key && (r === undefined || r === row)).map(([, when]) => Math.sin(Math.PI * seg(t, when - 0.05, when + 0.35))));
  // Measure first, for the card's width.
  font(16, 600, 0);
  const capsW = rows.map(([keys]) => keys.reduce((w, key) => w + Math.max(34, c.measureText(key).width + 20) + 6, 0));
  const keysW = Math.max(...capsW);
  font(18, 400, 0);
  const w = keysW + 14 + Math.max(...rows.map(([, label]) => c.measureText(label).width)) + 40, h = 46 + 46 * rows.length;
  c.save(); c.globalAlpha *= g; c.translate(0, 10 * (1 - g));
  c.save(); c.shadowColor = 'rgba(0,0,0,0.55)'; c.shadowBlur = 30; c.shadowOffsetY = 8;
  c.fillStyle = '#282828'; rr(x, y, w, h, 14); c.fill(); c.restore();
  c.strokeStyle = wire(0.14); c.lineWidth = 1.5; rr(x, y, w, h, 14); c.stroke();
  font(13, 600, 1.4); text('KEYBOARD', x + 20, y + 28, wire(0.5));
  rows.forEach(([keys, label], i) => {
    let kx = x + 20;
    const ry = y + 42 + 46 * i;
    keys.forEach(key => { kx += keyCap(key, kx, ry, lit(key, i)) + 6; });
    font(18, 400, 0); text(label, x + 20 + keysW + 14, ry + 23, wire(0.85));
  });
  c.restore();
}
// What is said, over the middle of the window, before each thing is shown.
// `cards` lists when, for how long, and the two lines; the first is the step's name.
function stepCards(cards, t) {
  cards.forEach(([at, length, big, small], n) => {
    const s = t - at, leave = seg(s, length - 0.5, length - 0.15), size = n ? 64 : 88;
    if (s < 0 || s > length) return;
    font(size, 600, n ? -2 : -3);
    slideWords(big, CX, CY + 4, size, INK, k => seg(s, 0.3 + 0.1 * k, 0.75 + 0.1 * k), leave);
    font(31, 400, -0.1);
    slideWords(small, CX, CY + 62, 31, MUTED, k => seg(s, 0.5 + 0.05 * k, 0.95 + 0.05 * k), leave);
  });
}
// How far the window's contents have slipped out of focus behind a card.
const rackOf = (cards, t) => Math.max(...cards.map(([at, length]) => eoc(seg(t - at, 0, 0.4)) * (1 - eio(seg(t - at, length - 0.5, length)))));
// The push in on what is being pressed. `leans` say from when (`t`) to when
// (`until`), where, and how far (`amount`).
function leanOf(leans, t) {
  let best = { amount: 0, x: CX, y: CY };
  leans.forEach(lean => {
    const amount = lean.amount * eio(seg(t, lean.t - 0.45, lean.t)) * (1 - eio(seg(t, (lean.until || lean.t) + 0.3, (lean.until || lean.t) + 0.85)));
    if (amount > best.amount) best = { ...lean, amount };
  });
  return best;
}
// The window of a step's film: drawn on in its first second with tab `step`
// lit, Review's tab pressed at `tabAt`, and drawn away from `end`. Its top bar
// holds the app's icon and, at the left, the folder's name (`folder`) with the
// folder and menu buttons, over a sidebar of `sidebar` points when there is
// one; at the right, Analyze again, Details and "Review N changes", counting
// `changes(t)` (no button when `changes` is left out or says null). `step` may
// be fractional, the lit tab sliding between two. The step's own controls
// go between them. `status(t)` is said at the footer's left.
function stepFrame(t, step, tabAt, end, opts = {}) {
  const { folder = 'Photos', sidebar = 0, changes = null, status = () => '', compact = false } = opts;
  const e = t - end;
  appFrame(eio(seg(t, 0.1, 1.0)) * (1 - eio(seg(e, 0.3, 1.1))), eoc(seg(t, 0.6, 1.2)) * (1 - eic(seg(e, 0.1, 0.6))),
    lerp(step, 5, eio(seg(t, tabAt, tabAt + 0.4))), Math.sin(Math.PI * seg(t, tabAt, tabAt + 0.5)),
    k => 1 - eoc(seg(t, 0.75 + 0.07 * k, 1.2 + 0.07 * k)) + eic(seg(e, 0.04 * k, 0.4 + 0.04 * k)));
  const g = eoc(seg(t, 0.95, 1.3)) * (1 - eic(seg(e, 0, 0.3)));
  if (g <= 0.04) return;
  const y = WY + 23, enter = seg(t, 0.95, 1.4), leave = seg(e, 0, 0.3);
  c.save(); c.globalAlpha *= g;
  c.drawImage(icon, WX + 18, y - 12, 24, 24);
  // The folder and menu buttons: after the folder's name, or at the sidebar's edge.
  let x = WX + 50;
  if (sidebar) x = WX + sidebar - 76;
  else if (!compact) { font(17, 600, 0); slideLeft(folder, x, y + 6, 17, INK, enter, leave); x += c.measureText(folder).width + 14; }
  // Short of room, the bar keeps only the menu button.
  (compact ? [['menu', x]] : [['folder', x], ['menu', x + 36]]).forEach(([kind, bx]) => {
    c.fillStyle = wire(0.08); rr(bx, y - 14, 30, 28, 8); c.fill();
    if (kind === 'folder') glyph('folder', bx + 15, y, 0.62, wire(0.8));
    else { c.fillStyle = wire(0.8); [-5, 0, 5].forEach(d => c.fillRect(bx + 9, y + d - 1, 12, 2)); }
  });
  if (!sidebar) { c.fillStyle = wire(0.12); c.fillRect(compact ? x + 42 : x + 78, y - 12, 1.5, 24); }
  // `changes` may say null: the Review step itself, whose top bar has none of these.
  if (changes && changes(t) !== null) {
    // At the right: Analyze again, Details and Review, blue once anything waits for it.
    const n = changes(t), label = compact ? (n ? `Review ${n}` : 'Review') : n ? `Review ${n} ${n === 1 ? 'change' : 'changes'}` : 'Review changes';
    font(15, 600, 0);
    const w = c.measureText(label).width + 26, rx = WX + WW - 16 - w;
    c.fillStyle = n ? ACCENT_FILL : wire(0.08); rr(rx, y - 15, w, 30, 9); c.fill();
    text(label, rx + w / 2, y + 5.5, n ? ON_ACCENT : wire(0.5), 'center');
    font(15, 500, 0);
    // Details: its icon and name, or the icon alone when short of room.
    const dw = compact ? 30 : c.measureText('Details').width + 42, dx = rx - 12 - dw;
    c.fillStyle = wire(0.08); rr(dx, y - 15, dw, 30, 9); c.fill();
    c.strokeStyle = wire(0.8); c.lineWidth = 1.6; c.beginPath(); c.arc(dx + 15 + (compact ? 0 : 2), y, 6.5, 0, 7); c.stroke(); c.fillStyle = wire(0.8); c.fillRect(dx + 14.2 + (compact ? 0 : 2), y - 1, 1.6, 5); c.fillRect(dx + 14.2 + (compact ? 0 : 2), y - 4, 1.6, 1.6);
    if (!compact) text('Details', dx + 30, y + 5.5, wire(0.85));
    c.save(); c.translate(dx - 26, y); c.scale(-1, 1); glyph('rotate', 0, 0, 0.62, wire(0.7)); c.restore();
    c.fillStyle = wire(0.12); c.fillRect(dx - 52, y - 12, 1.5, 24);
  }
  // The footer's left: what the step has to say, or the Shortcuts button.
  const said = status(t);
  font(14, 400, 0);
  if (said) text(said, WX + 20, FOOT + 34, wire(0.72));
  else {
    const w = c.measureText('Shortcuts').width + 40;
    c.fillStyle = wire(0.07); rr(WX + 16, FOOT + 15, w, 28, 8); c.fill();
    c.strokeStyle = wire(0.6); c.lineWidth = 1.3; rr(WX + 26, FOOT + 24, 13, 9, 2); c.stroke();
    text('Shortcuts', WX + 46, FOOT + 34, wire(0.8));
  }
  c.restore();
}
// The middle of the top bar, and where a step's controls start in it: after
// the folder's name and buttons, or after the menu button alone when compact.
const BAR_Y = WY + 23, BAR_X = WX + 222, BAR_X_COMPACT = WX + 104;
// "Undo" with its arrow on a dark backing, over a photo's bottom-right corner
// (right edge x, bottom y), as a card without a header shows it.
function undoOnPhoto(right, bottom, enter, size = 14) {
  if (enter <= 0.01) return;
  font(size, 500, 0);
  const w = c.measureText('Undo').width + 34;
  c.save(); c.globalAlpha *= eoc(enter);
  c.fillStyle = 'rgba(18,18,18,0.82)'; rr(right - w, bottom - 28, w, 26, 8); c.fill();
  symbol('undo', right - w + 13, bottom - 16, 0.72, ACCENT); text('Undo', right - w + 25, bottom - 10, ACCENT);
  c.restore();
}
// Review, from `tabAt` until `end`: one kind of change (its icon, what it is
// called and how many), what it is made of (`lines` of name, count, colour and,
// when it is not the kind's, the line's own icon),
// and Apply, waiting to be pressed.
const APPLY_Y = TOP + 130 + 96 + 150 + 60;
function reviewList(t, tabAt, end, kind, label, total, lines) {
  const s = t - tabAt, out = eic(seg(t, end, end + 0.4)), into = eoc(seg(s, 0.7, 1.2));
  if (into <= 0.004 || out >= 1) return;
  const x = CX - 360, w = 720, y = TOP + 130;
  // The row rises into its own slot and later sinks out of it.
  c.save(); c.beginPath(); c.rect(x - 30, y - 56, w + 60, 112); c.clip(); c.translate(0, 118 * (1 - into) + 118 * out);
  c.fillStyle = PANEL; c.strokeStyle = LINE; c.lineWidth = 2; rr(x, y - 44, w, 88, 22); c.fill(); c.stroke();
  c.fillStyle = CARD; c.beginPath(); c.arc(x + 54, y, 27, 0, 7); c.fill();
  glyph(kind, x + 54, y, 1.3, INK);
  font(30, 500, -0.3); text(label, x + 102, y + 10, INK);
  font(30, 600, 0); text(String(Math.round(total * eoc(seg(s, 0.9, 1.5)))), x + w - 40, y + 10, INK, 'right');
  c.restore();
  lines.forEach(([name, count, color, own], i) => {
    const yy = y + 96 + 50 * i, enter = seg(s, 1.15 + 0.12 * i, 1.55 + 0.12 * i), g = eoc(enter) * (1 - out);
    if (g > 0.01 && own === 'star') star(x + 54, yy, 11 * g, color);
    else if (g > 0.01) glyph(own || kind, x + 54, yy, g, color);
    font(26, 500, -0.2); slideLeft(name, x + 102, yy + 9, 26, INK, enter, out);
    slideRight(String(count), x + w - 40, yy + 9, 26, MUTED, enter, out);
  });
  const g = eoc(seg(s, 1.7, 2.1)) * (1 - out);
  if (g <= 0.004) return;
  c.save(); c.translate(CX, APPLY_Y); c.scale(g, g);
  c.shadowColor = `rgba(46,147,245,${0.3 + 0.2 * Math.sin(t * 3)})`; c.shadowBlur = 40;
  c.fillStyle = ACCENT_FILL; rr(-120, -38, 240, 76, 38); c.fill(); c.shadowColor = 'transparent';
  font(30, 600, -0.2); text('Apply', 0, 10.5, ON_ACCENT, 'center');
  c.restore();
}
// Paints a step film's frame at `t`: the backdrop, the photos that are far, the
// window with what is `under` the photos, the photos in focus (inside `clip`, a
// rectangle of the window, when there is one), what is `over` them, and on `top`
// what never steps back: the cards and the pointer. `rack` is how far the
// window's contents have stepped back behind a card.
function compose(t, { poses, lean, rack, frame, under, over, top, clip }) {
  c.setTransform(1, 0, 0, 1, 0, 0); c.globalAlpha = 1; c.filter = 'none';
  backdrop(t);
  const view = viewAt(t, lean);
  poses.sort((a, b) => a.focus - b.focus || a.z - b.z);
  // A photo stepping back is in front of the window and, less and less, behind
  // it too, so it never pops across the window's edge.
  poses.filter(p => p.focus < CROSSED).forEach(p => view.photo(p));
  vignette();
  c.save(); view.window();
  frame(t);
  c.globalAlpha = 1 - 0.8 * rack;
  under(t);
  c.globalAlpha = 1;
  c.restore();
  c.save();
  if (clip) { c.save(); view.window(); c.beginPath(); c.rect(...clip); c.restore(); c.clip(); }
  poses.filter(p => p.focus > RESTING).forEach(p => view.photo(p, { rack, alpha: eio(seg(p.focus, RESTING, CROSSED)) }, p.paint));
  c.restore();
  c.save(); view.window();
  c.globalAlpha = 1 - 0.8 * rack;
  over(t);
  c.globalAlpha = 1;
  top(t);
  c.restore();
  c.drawImage(noise, 0, 0);
}

// Loads the icon and the fonts; a film waits for this before its first frame.
async function loadKit() {
  icon.src = '../../resources/icons/app_icon.png';
  const faces = [[400, 'Regular'], [500, 'Medium'], [600, 'SemiBold']].map(([weight, name]) =>
    new FontFace('Inter', `url(../../resources/fonts/Inter-${name}.ttf)`, { weight: String(weight) }).load());
  (await Promise.all(faces)).forEach(face => document.fonts.add(face));
  await icon.decode();
  makeNoise();
}
