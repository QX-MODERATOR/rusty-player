"use strict";
// The record on the desktop. The player says what is on; this says what somebody did with it.
const $ = (id) => document.getElementById(id);
const line = new BroadcastChannel("desk");
const tell = (what, value) => line.postMessage({ to: "player", what, value });
const RADIUS = 56,
  RING = 63,
  LABEL = RADIUS * 0.62,
  // On the left side of the screen, everything beside the record is on its other side.
  LEFT = document.documentElement.classList.contains("left"),
  MID = { x: LEFT ? 86 : 374, y: 86 },
  KEYS = LEFT ? 181 : 171,
  TURNS = 14,
  OUTER = RADIUS - 2.6,
  PITCH = (OUTER - LABEL - 2.4) / TURNS,
  // The picture of the record reaches a little beyond its edge.
  REACH = 1.06,
  TAU = Math.PI * 2;
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)),
  smooth = (d, a, b) => ((d = clamp((d - a) / (b - a))), d * d * (3 - 2 * d)),
  clock = (s) => Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0");

let song = null,
  state = { playing: false, at: 0, position: 0, duration: 0, rate: 1 },
  grooves = null,
  lyrics = null,
  next = [],
  still = false,
  seen = true;
const place = () => Math.max(0, Math.min(state.duration || Infinity, state.position + (state.playing ? ((Date.now() - state.at) / 1000) * state.rate : 0)));

// —— The needle. Angles are in degrees: 0 is to the right, 90 is down.
const PIVOT = { x: 62, y: -62 },
  LENGTH = 78,
  REST = 84;
const rad = (a) => (a * Math.PI) / 180;
const needleAt = (angle) => ({ x: PIVOT.x + LENGTH * Math.cos(rad(angle)), y: PIVOT.y + LENGTH * Math.sin(rad(angle)) });
function angleAt(part) {
  const q = OUTER - PITCH * TURNS * clamp(part),
    far = Math.hypot(PIVOT.x, PIVOT.y);
  return 135 - (Math.acos(clamp((far * far + LENGTH * LENGTH - q * q) / (2 * far * LENGTH), -1, 1)) * 180) / Math.PI;
}
// The part of the song under the needle; null beside the record.
function partAt(angle) {
  const n = needleAt(angle),
    q = Math.hypot(n.x, n.y);
  return q <= RADIUS + 1 ? clamp((OUTER - q) / (PITCH * TURNS)) : null;
}
const lead = (x, y) => clamp((Math.atan2(y - PIVOT.y, x - PIVOT.x) * 180) / Math.PI, REST, angleAt(1));
function holds(angle, x, y) {
  const n = needleAt(angle),
    c = Math.cos(rad(angle)),
    s = Math.sin(rad(angle)),
    along = (n.x - x) * c + (n.y - y) * s,
    beside = (n.x - x) * s - (n.y - y) * c;
  return along >= -7 && along < 26 && Math.abs(beside) <= 8;
}
const armAngle = () => (state.playing && !past ? angleAt(state.duration > 1 ? place() / state.duration : 0.3) : REST);
const steer = (angle) => ($("swing").style.transform = "rotate(" + (angle - 90).toFixed(2) + "deg)");

// —— The pictures.
function canvas(size) {
  const c = document.createElement("canvas");
  c.width = c.height = size;
  return c;
}
const sharp = () => Math.ceil(RADIUS * REACH * 2 * (devicePixelRatio || 1));
// Light and shade, asked for at every point of a record with a radius of 1.
function plot(at) {
  const n = sharp(),
    c = canvas(n),
    g = c.getContext("2d"),
    px = g.createImageData(n, n);
  for (let y = 0, i = 0; y < n; y++)
    for (let x = 0; x < n; x++, i += 4) {
      const [white, black] = at((((x + 0.5) * 2) / n - 1) * REACH, (((y + 0.5) * 2) / n - 1) * REACH),
        a = white + black * (1 - white);
      if (a <= 0) continue;
      px.data.fill((white / a) * 255, i, i + 3);
      px.data[i + 3] = a * 255;
    }
  g.putImageData(px, 0, 0);
  return c;
}
// Light on the grooves, and the edge of something pressed into the wallpaper, lit from above.
function sheen(dx, dy) {
  const d = Math.max(1e-4, Math.hypot(dx, dy)),
    inner = LABEL / RADIUS,
    band = smooth(d, inner, inner + 0.03) * (1 - smooth(d, 0.96, 0.99)),
    angle = Math.atan2(dy, dx);
  const ray = (at, wide) => {
    const off = ((((angle - at + Math.PI / 2) % Math.PI) + Math.PI) % Math.PI) - Math.PI / 2;
    return Math.exp(-((off / wide) ** 2));
  };
  const light = band * (0.24 * ray(-0.9, 0.24) + 0.1 * ray(-0.42, 0.1) + 0.07 * ray(0.75, 0.3)),
    up = 0.5 - ((dx * 0.5 + dy * 0.866) / d) * 0.5,
    deep = Math.exp((-(1 - d) * RADIUS) / 4.5) * (1 - smooth(d, 0.985, 1)),
    lip = smooth(d, 0.985, 1) * (1 - smooth(d, 1.012, 1.035));
  return [light * 0.62 + lip * 0.34 * (1 - up) ** 2, deep * (0.1 + 0.42 * up)];
}
// Noise without steps, always the same at the same place.
function drift(x) {
  const at = (k) => {
    const v = Math.sin(k * 12.9898) * 43758.547;
    return v - Math.floor(v);
  };
  const k = Math.floor(x);
  return at(k) + (at(k + 1) - at(k)) * smooth(x - k, 0, 1);
}
// How loud the song is, for the eye: its quiet parts are 0 and its loud ones 1.
function shapeOf(levels) {
  const sorted = [...levels].sort((a, b) => a - b),
    [lo, hi] = [0.05, 0.96].map((p) => sorted[Math.floor(sorted.length * p)]),
    room = Math.max(0.16, hi - lo);
  return levels.map((v) => clamp((v - (hi - room)) / room));
}
// The song itself as one spiral: smooth where it is quiet, rough and bright where it is loud.
function cut(shape) {
  return plot((dx, dy) => {
    dx *= RADIUS;
    dy *= RADIUS;
    const round = (((-Math.atan2(dx, -dy) / TAU) % 1) + 1) % 1,
      s = (OUTER - Math.hypot(dx, dy)) / PITCH - round,
      turn = Math.round(s),
      at = (turn + round) / TURNS,
      off = Math.abs(s - turn);
    if (at < 0 || at >= 1) return [0, 0];
    const n = shape?.length || 1008,
      i = at * n - 0.5,
      k = Math.max(0, Math.floor(i)),
      a = shape?.[k],
      v = shape ? a + ((shape[k + 1] ?? a) - a) * smooth(i - Math.floor(i), 0, 1) : 0.3,
      grain = 0.6 * drift(i * 1.7) + 0.4 * drift(i * 5.3 + 400),
      wide = 0.15 + 0.22 * v * (0.4 + 0.6 * grain),
      bright = 0.05 + 0.23 * v * (0.35 + 0.65 * grain);
    return [(1 - smooth(off, wide - 0.14, wide + 0.16)) * bright, smooth(off, 0.28, 0.5) * 0.15];
  });
}
function spotAt(at) {
  const s = clamp(at) * TURNS,
    q = OUTER - s * PITCH,
    a = (s % 1) * TAU;
  return [-Math.sin(a) * q, -Math.cos(a) * q];
}
function paintDisc(cover, shape, spots) {
  const c = canvas(sharp()),
    g = c.getContext("2d"),
    k = c.width / (RADIUS * REACH * 2);
  g.setTransform(k, 0, 0, k, c.width / 2, c.width / 2);
  const ring = (q, w, color) => {
    g.beginPath();
    g.arc(0, 0, q, 0, TAU);
    g.lineWidth = w;
    g.strokeStyle = color;
    g.stroke();
  };
  ring((RADIUS + LABEL) / 2, RADIUS - LABEL, "rgb(0 0 0/.27)");
  g.drawImage(cut(shape), -RADIUS * REACH, -RADIUS * REACH, RADIUS * REACH * 2, RADIUS * REACH * 2);
  for (const at of spots) {
    const [x, y] = spotAt(at);
    for (const [q, a] of [[3.4, 0.1], [2.4, 0.18], [1.5, 0.5], [0.8, 1]]) {
      g.beginPath();
      g.arc(x, y, q, 0, TAU);
      g.fillStyle = "rgb(255 204 107/" + a + ")";
      g.fill();
    }
  }
  g.save();
  g.beginPath();
  g.arc(0, 0, LABEL, 0, TAU);
  g.clip();
  g.globalAlpha = 0.8;
  g.imageSmoothingQuality = "high";
  if (cover) {
    const side = Math.min(cover.naturalWidth, cover.naturalHeight);
    g.drawImage(cover, (cover.naturalWidth - side) / 2, (cover.naturalHeight - side) / 2, side, side, -LABEL, -LABEL, LABEL * 2, LABEL * 2);
  } else {
    g.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--accent");
    g.fillRect(-LABEL, -LABEL, LABEL * 2, LABEL * 2);
  }
  g.restore();
  ring(LABEL, 1.2, "rgb(0 0 0/.3)");
  g.beginPath();
  g.arc(0, 0, 2.8, 0, TAU);
  g.fillStyle = "rgb(0 0 0/.5)";
  g.fill();
  return c;
}
function paintStill() {
  const b = $("base"),
    k = devicePixelRatio || 1,
    g = ((b.width = b.height = 156 * k), b.getContext("2d"));
  g.scale(k, k);
  for (const [y, a, c] of [[78.8, 0.1, 255], [78, 0.24, 0], [78, 0.07, 255]]) {
    g.beginPath();
    g.arc(78, y, RING, 0, TAU);
    g.lineWidth = 2.5;
    g.strokeStyle = `rgb(${c} ${c} ${c}/${a})`;
    g.stroke();
  }
  const s = plot(sheen);
  $("sheen").width = $("sheen").height = s.width;
  $("sheen").getContext("2d").drawImage(s, 0, 0);
}

// —— The light behind it: a ring of lamps under the edge of the record that shine on the wall, each in the colour
// the cover has in its direction. How bright the wall is follows from how far away they are, as for real lamps, and
// where it is very bright the colour turns white, as it does for the eye and for a camera.
const SIZE = 100,
  LAMPS = 48,
  HALF = 150;
let beams = [];
function lightOf(c, accent) {
  const top = Math.max(...c),
    grey = (c[0] + c[1] + c[2]) / 3,
    up = Math.max(0.85, top) / Math.max(0.05, top),
    own = smooth(top, 0.02, 0.16);
  return c.map((v, i) => accent[i] + (clamp((grey + (v - grey) * 1.6) * up) - accent[i]) * own);
}
// How much of a lamp belongs to a part of the spectrum: the deep notes are below, the high ones above, and those
// that are felt more than heard are everywhere.
function share(band, a) {
  if (!band) return 1;
  const angle = (Math.atan2(Math.abs(Math.cos(a)), Math.sin(a)) * 180) / Math.PI,
    near = (at) => Math.exp(-(((angle - at) / 23) ** 2) / 2),
    middle = (band - 0.5) * 45;
  return Math.min(1, near(middle) + near(-middle) + near(360 - middle));
}
// How far the lamps are from the wall, and how strong they are: always, for the beat, and for the other parts.
const LIT = [[24, 0.3], [40, 0.5], [13, 0.75]];
function wall(band, lamps) {
  const [high, strong] = LIT[band === null ? 0 : band === 0 ? 1 : 2],
    h2 = high * high,
    on = lamps.map((c, i) => [i * (TAU / LAMPS), c]).map(([a, c]) => ({ x: Math.cos(a) * RADIUS * 0.93, y: Math.sin(a) * RADIUS * 0.93, c: c.map((v) => v * v * share(band, a)) })),
    // As bright as all of them make the wall right beside the record.
    full = on.reduce((n, l) => n + 1 / ((RADIUS * 1.12 - l.x) ** 2 + l.y ** 2 + h2) ** 2, 0),
    c = canvas(SIZE),
    g = c.getContext("2d"),
    px = g.createImageData(SIZE, SIZE);
  for (let i = 0; i < SIZE * SIZE; i++) {
    const x = (((i % SIZE) + 0.5) / SIZE) * 2 * HALF - HALF,
      y = ((Math.floor(i / SIZE) + 0.5) / SIZE) * 2 * HALF - HALF,
      d = Math.hypot(x, y);
    let r = 0,
      gr = 0,
      b = 0;
    for (const l of on) {
      const near = 1 / ((x - l.x) ** 2 + (y - l.y) ** 2 + h2) ** 2;
      r += l.c[0] * near;
      gr += l.c[1] * near;
      b += l.c[2] * near;
    }
    // Little comes through the record, and nothing reaches the edge of the window.
    const k = (strong / full) * (0.42 + 0.58 * smooth(d, RADIUS * 0.93, RADIUS * 1.01)) * (1 - smooth(d, HALF * 0.42, HALF * 0.98)),
      white = (r + gr + b) * 0.07,
      seen = [r, gr, b].map((v) => (1 - Math.exp(-(v + white) * k * 1.8)) ** 0.72),
      a = Math.max(...seen);
    if (a <= 0) continue;
    for (let n = 0; n < 3; n++) px.data[i * 4 + n] = (seen[n] / a) * 255;
    // A little noise, or there would be steps in what is nearly dark.
    px.data[i * 4 + 3] = a * a * 0.35 * 255 + a * 0.65 * 255 + (drift(i * 7.3) - 0.5) * 0.6;
  }
  g.putImageData(px, 0, 0);
  return c;
}
function shine(cover) {
  const small = canvas(5),
    s = small.getContext("2d", { willReadFrequently: true });
  // In steps, or most of the picture would be passed over.
  let from = cover;
  for (const side of [80, 20]) {
    if (!from) break;
    const c = canvas(side);
    c.getContext("2d").drawImage(from, 0, 0, side, side);
    from = c;
  }
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").match(/[\da-f]{2}/gi)?.slice(0, 3).map((h) => parseInt(h, 16) / 255) || [1, 0.67, 0.41];
  if (from) s.drawImage(from, 0, 0, 5, 5);
  const cells = from ? s.getImageData(0, 0, 5, 5).data : null;
  const lamps = Array.from({ length: LAMPS }, (_, n) => {
    if (!cells) return accent;
    const x = Math.cos((n * TAU) / LAMPS) * 0.7,
      y = Math.sin((n * TAU) / LAMPS) * 0.7,
      sum = [0, 0, 0];
    let all = 1e-6;
    for (let i = 0; i < 25; i++) {
      const w = Math.exp(-((((i % 5) + 0.5) / 2.5 - 1 - x) ** 2 + ((Math.floor(i / 5) + 0.5) / 2.5 - 1 - y) ** 2) / 0.2);
      for (let k = 0; k < 3; k++) sum[k] += (cells[i * 4 + k] / 255) * w;
      all += w;
    }
    return lightOf(sum.map((v) => v / all), accent);
  });
  const box = document.createElement("div");
  box.append(wall(null, lamps));
  beams = [0, 1, 2, 3, 4].map((i) => {
    const b = wall(i, lamps);
    b.className = "beam";
    box.append(b);
    return b;
  });
  const old = [...$("glow").children];
  $("glow").append(box);
  if (still || !seen) return old.forEach((o) => o.remove());
  box.animate({ opacity: [0, 1] }, 1400);
  for (const o of old) o.animate({ opacity: 0 }, { duration: 1400, fill: "forwards" }).onfinish = () => o.remove();
}
// How loud each part of the spectrum is: beats stand out, also when the song is quiet. A lamp is bright at once and
// takes a moment to go dark.
let top_ = 0.35,
  calmAt = 0,
  dancedAt = 0;
const heat = [0, 0, 0, 0, 0];
function dance(levels) {
  if (still || !seen) return;
  $("glow").classList.remove("calm");
  clearTimeout(calmAt);
  // Nobody says it any more: the light breathes by itself.
  calmAt = setTimeout(() => {
    $("glow").classList.add("calm");
    beams.forEach((b) => (b.style.opacity = b.style.scale = ""));
  }, 700);
  const now = performance.now(),
    time = Math.min(100, now - dancedAt);
  dancedAt = now;
  top_ = Math.max(...levels, top_ * 0.997, 0.35);
  beams.forEach((b, i) => {
    const v = clamp(levels[i] / top_) ** 2.2;
    heat[i] += (v - heat[i]) * (1 - Math.exp(-time / (v > heat[i] ? 22 : i ? 190 : 260)));
    b.style.opacity = heat[i].toFixed(3);
    if (!i) b.style.scale = (0.9 + 0.1 * heat[i]).toFixed(3);
  });
}

// —— Turning. A record gathers speed and runs down.
const ROUND = (360 / 110) * 1000;
let turning = null,
  speed = 0,
  ramp = 0;
function spin(on) {
  const to = on && !still ? 1 : 0;
  cancelAnimationFrame(ramp);
  if (!turning) return;
  const from = speed,
    began = performance.now(),
    time = to ? 1300 : 1700;
  if (!seen) {
    speed = to;
    return turning.pause();
  }
  if (to) turning.play();
  const step = () => {
    const p = clamp((performance.now() - began) / time);
    speed = from + (to - from) * p;
    turning.playbackRate = Math.max(speed, 0.001);
    if (p < 1) ramp = requestAnimationFrame(step);
    else if (!to) turning.pause();
  };
  step();
}
const angle = () => (((turning?.currentTime || 0) / ROUND) * 360) % 360;
function hold(at) {
  if (!turning) return;
  cancelAnimationFrame(ramp);
  speed = 0;
  turning.pause();
  turning.currentTime = ((((at % 360) + 360) % 360) / 360) * ROUND;
}

// —— What is shown.
let shown = "",
  coverPicture = null,
  spots = [];
const loved = JSON.parse(localStorage.loved || "{}");
function putDisc(disc, how) {
  const old = $("plate").lastElementChild,
    keep = turning?.currentTime || 0;
  const tray = document.createElement("div");
  tray.append(disc);
  $("plate").append(tray);
  turning = disc.animate({ rotate: ["0deg", "360deg"] }, { duration: ROUND, iterations: Infinity });
  turning.pause();
  // What is only painted again goes on where it was; another record begins upright.
  turning.currentTime = how === "same" ? keep : 0;
  if (still || !seen || !old || how === "same") return [...$("plate").children].forEach((c) => c !== tray && c.remove());
  const easing = "cubic-bezier(.4,0,.2,1)";
  if (how === "change") {
    old.animate({ translate: ["0", (LEFT ? "-152px" : "152px") + " 0"], opacity: [1, 0] }, { duration: 400, delay: 140, easing, fill: "both" }).onfinish = () => old.remove();
    tray.animate({ translate: ["0 -26px", "0"], scale: [1.12, 1], opacity: [0, 1] }, { duration: 460, delay: 420, easing: "cubic-bezier(.22,1,.36,1)", fill: "backwards" });
  } else {
    // From the crate: up or down.
    old.animate({ opacity: 0 }, { duration: 170, fill: "forwards" }).onfinish = () => old.remove();
    tray.animate({ translate: ["0 " + how + "px", "0"], opacity: [0, 1] }, { duration: 260, easing: "cubic-bezier(.22,1,.36,1)" });
  }
}
const picture = (url) =>
  new Promise((done) => {
    if (!url) return done(null);
    const i = new Image();
    i.onload = () => done(i);
    i.onerror = () => done(null);
    i.src = url;
  });
const keyOf = (s) => s.artist + "\n" + s.title;
let asked = 0;
async function showSong(how = "change") {
  const mine = ++asked,
    s = past ? past.all[past.at] : song;
  if (!s) return;
  const cover = await picture(s.cover);
  if (mine !== asked) return;
  spots = past ? [] : loved[keyOf(s)] || [];
  coverPicture = cover;
  putDisc(paintDisc(cover, !past && grooves ? shapeOf(grooves) : null, state.duration > 1 ? spots.map((t) => t / state.duration) : []), how);
  if (!past && shown !== s.cover) {
    shown = s.cover;
    shine(cover);
  }
  paintSpots();
  if (!past && !hand) spin(state.playing);
}
function paintSpots(lit = -1) {
  $("spots").innerHTML = past || !(state.duration > 1) ? "" : spots.map((t, i) => {
    const a = (t / state.duration) * TAU;
    return `<circle cx="${78 + Math.sin(a) * RING}" cy="${78 - Math.cos(a) * RING}" r="${i === lit ? 4.6 : 3.2}"/>`;
  }).join("");
}
let words = null,
  saying = null,
  saidUntil = 0;
function write(title, artist) {
  if (words?.dataset.is === title + "\n" + artist) return;
  const w = document.createElement("div");
  w.className = "words";
  w.dataset.is = title + "\n" + artist;
  w.innerHTML = '<b dir="auto"></b><span dir="auto"></span>';
  for (const [k, part] of title.split(/\s+/).entries()) {
    const one = document.createElement("i");
    one.textContent = part;
    w.firstChild.append(k ? " " : "", one);
  }
  w.lastChild.textContent = artist;
  w.lastChild.hidden = !artist;
  w.style.top = (artist ? 43 : 52) + "px";
  const old = words;
  words = w;
  document.body.append(w);
  toneWords(true);
  const time = saying ? 120 : 300;
  if (still || !seen) return old?.remove();
  w.animate({ opacity: [0, 1] }, time);
  if (old) old.animate({ opacity: 0 }, { duration: time, fill: "forwards" }).onfinish = () => old.remove();
}
function writeWords() {
  const over = typeof hover === "string" && hover.startsWith("next") ? next[+hover.slice(4)] : null,
    s = over || (past ? past.all[past.at] : song);
  if (saying) write(saying, "");
  else if (over) write(over.title, over.why);
  else if (s) write(s.title, s.artist);
  if (song && !saying && !over) $("keys").classList.toggle("low", !(past ? past.all[past.at] : song).artist);
}
function say(text, time) {
  saying = text;
  writeWords();
  clearTimeout(saidUntil);
  if (time) saidUntil = setTimeout(unsay, time);
}
function unsay() {
  clearTimeout(saidUntil);
  saying = null;
  writeWords();
}
const PLAY = "M12.500 9.300v17.400c0 1 1.100 1.600 1.900 1.100l13.700-8.700c.8-.5.8-1.700 0-2.200L14.400 8.200c-.8-.5-1.900.1-1.900 1.100Z",
  PAUSE = "M13 9.500h1.500c.8 0 1.500.7 1.500 1.500v14c0 .8-.7 1.500-1.500 1.500H13c-.8 0-1.500-.7-1.500-1.500V11c0-.8.7-1.500 1.500-1.500ZM21.500 9.500H23c.8 0 1.500.7 1.500 1.500v14c0 .8-.7 1.500-1.500 1.500h-1.500c-.8 0-1.500-.7-1.500-1.500V11c0-.8.7-1.500 1.500-1.500Z";

// The ring and the needle go along with the song; ten times a second is as smooth as they can be seen.
let ticking = 0;
function tick() {
  clearTimeout(ticking);
  if (!hand && !past) {
    ring(state.duration > 1 ? place() / state.duration : 0);
    steer(armAngle());
  }
  sing();
  if (state.playing && seen && song) ticking = setTimeout(tick, 100);
}
function ring(part) {
  const v = document.querySelector("#ring .value");
  v.style.opacity = past || !part ? 0 : "";
  v.setAttribute("stroke-dasharray", clamp(part).toFixed(5) + " 2");
}

// —— The line that is sung.
let verse = null;
function hush() {
  const old = verse?.box;
  verse = null;
  if (!old) return;
  if (still || !seen) return old.remove();
  old.animate({ opacity: 0, translate: "0 -14px" }, { duration: 280, fill: "forwards" }).onfinish = () => old.remove();
}
function sing() {
  if (!lyrics || past || !song) return hush();
  const now = place() + 0.25,
    i = lyrics.findLastIndex((l) => l.at <= now),
    l = lyrics[i];
  if (!l?.words) return hush();
  if (verse?.line !== l) {
    hush();
    const box = document.createElement("div");
    box.className = "verse";
    box.dir = "auto";
    l.parts.forEach((p, k) => {
      const w = document.createElement("i");
      w.textContent = p.word;
      box.append(k ? " " : "", w);
    });
    const after = document.createElement("small");
    after.dir = "auto";
    for (const [k, part] of (lyrics[i + 1]?.words || "").split(/\s+/).entries()) {
      const w = document.createElement("i");
      w.textContent = part;
      after.append(k ? " " : "", w);
    }
    box.append(after);
    document.body.append(box);
    verse = { line: l, box, parts: box.querySelectorAll(":scope > i") };
    toneVerse(true);
    if (!still && seen) box.animate({ opacity: [0, 1], translate: ["0 14px", "0"] }, { duration: 340, easing: "cubic-bezier(.22,1,.36,1)" });
  }
  l.parts.forEach((p, k) => verse.parts[k].classList.toggle("sung", p.from <= now));
}

// —— The songs that could come next, around the lower left of the record.
const PLACES = [78, 108, 138].map((a) => [Math.cos(rad(a)) * (LEFT ? -113 : 113), Math.sin(rad(a)) * 113]);
function fanOut() {
  $("fan").replaceChildren(
    ...next.map((s, i) => {
      const b = document.createElement("div");
      b.innerHTML = '<img alt="">';
      b.firstChild.src = s.cover;
      b.style.transitionDelay = i * 40 + "ms";
      return b;
    }),
  );
  setFan();
}
let near = false,
  nearUntil = 0;
function setFan() {
  const open = near && !past && !hand && next.length > 0;
  document.body.classList.toggle("fan", open);
  [...$("fan").children].forEach((b, i) => (b.style.translate = open ? PLACES[i].map((v) => v + "px").join(" ") : "0 0"));
  reach();
}
// The program takes clicks only here.
let reached = "";
function reach() {
  const boxes = [];
  if (song) {
    if (document.body.classList.contains("fan")) for (const [x, y] of PLACES.slice(0, next.length)) boxes.push([MID.x + x - 25.5, MID.y + y - 25.5, 51, 51, 25.5]);
    // The arm at rest, the ring, and the buttons.
    boxes.push([MID.x + 42, 8, 36, 102, 6], [MID.x - 70, MID.y - 70, 140, 140, 70], [KEYS, $("keys").offsetTop, 108, 36, 18]);
  }
  const text = JSON.stringify(boxes);
  if (text !== reached) window.ipc.postMessage("reach:" + (reached = text));
}

// —— The crate: what was played before.
let past = null,
  pastUntil = 0,
  crate = [];
function flick(by) {
  if (hand || !song) return;
  const all = crate.filter((s) => s.id !== song.id);
  if (past) {
    const to = past.at + by;
    if (to < 0) return putBack();
    if (to >= past.all.length) return;
    past.at = to;
  } else {
    if (by < 0) return;
    if (!all.length) return say("No other records yet", 1400);
    hold(angle());
    past = { all, at: 0 };
    ring(0);
    steer(REST);
  }
  saying = null;
  showSong(by > 0 ? 16 : -16);
  writeWords();
  paintKeys();
  sing();
  setFan();
  clearTimeout(pastUntil);
  pastUntil = setTimeout(putBack, 6000);
}
function putBack(how = -16) {
  clearTimeout(pastUntil);
  if (!past) return;
  past = null;
  showSong(typeof how === "number" ? how : -16);
  writeWords();
  paintKeys();
  setFan();
  tick();
}
function paintKeys() {
  $("keys").children[1].firstElementChild.setAttribute("d", state.playing && !past ? PAUSE : PLAY);
}

// —— The hand.
let hand = null,
  hover = null,
  click = null;
// What is under a point of the window.
function at(x, y) {
  const dx = x - MID.x,
    dy = y - MID.y;
  if (document.body.classList.contains("fan")) {
    const i = PLACES.slice(0, next.length).findIndex(([px, py]) => Math.hypot(dx - px, dy - py) <= 25.5);
    if (i >= 0) return "next" + i;
  }
  if (!past && state.duration > 1) {
    const i = spots.findIndex((t) => {
      const a = (t / state.duration) * TAU;
      return Math.hypot(dx - Math.sin(a) * RING, dy + Math.cos(a) * RING) <= 7;
    });
    if (i >= 0) return "spot" + i;
  }
  if (!past && holds(armAngle(), dx, dy)) return "needle";
  if (Math.hypot(dx, dy) <= RADIUS) return "record";
  const top = $("keys").offsetTop;
  if (y >= top && y < top + 36 && x >= KEYS && x < KEYS + 108) return "key" + Math.floor((x - KEYS) / 36);
  return null;
}
function point(over) {
  if (over === hover) return;
  const before = hover;
  hover = over;
  [...$("keys").children].forEach((k, i) => k.classList.toggle("over", over === "key" + i));
  [...$("fan").children].forEach((b, i) => b.classList.toggle("over", over === "next" + i));
  paintSpots(over?.startsWith("spot") ? +over.slice(4) : -1);
  if ([before, over].some((h) => h?.startsWith("next"))) writeWords();
  clearTimeout(nearUntil);
  if (over) {
    if (!near) {
      near = true;
      setFan();
    }
  } else
    nearUntil = setTimeout(() => {
      near = false;
      setFan();
    }, 700);
}
const angleOf = (x, y) => (Math.hypot(x - MID.x, y - MID.y) > 6 ? (Math.atan2(y - MID.y, x - MID.x) * 180) / Math.PI : null);
const goTo = (to) => {
  state.position = Math.max(0, Math.min(state.duration - 0.5, to));
  state.at = Date.now();
  tell("seek", state.position);
};
const play = (on) => {
  state.position = place();
  state.at = Date.now();
  state.playing = on;
  tell(on ? "play" : "pause");
  spin(on);
  paintKeys();
};
const toggle = () => play(!state.playing);

function down(x, y) {
  const what = at(x, y);
  hand = { what, x, y, moved: false };
  if (what === "record" && !past && click) {
    // The second click: the first one was not meant to pause.
    clearTimeout(click.timer);
    love(click.at);
    click = null;
    hand.what = null;
  } else if (what === "record" && !past && state.duration > 1) Object.assign(hand, { turns: true, from: place(), turned: 0, angle: angleOf(x, y), record: angle() });
  else if (what === "needle") Object.assign(hand, { leads: state.duration > 1, resting: !state.playing, angle: armAngle(), grip: armAngle() - lead(x - MID.x, y - MID.y) });
  if (hand.turns) hold(hand.record);
  if (hand.leads) $("swing").classList.add("led");
  if (what?.startsWith("key")) $("keys").children[+what[3]].classList.add("down");
}
function move(x, y) {
  if (!hand) return point(at(x, y));
  if (!hand.moved && Math.hypot(x - hand.x, y - hand.y) < 4) return;
  if (!hand.moved && (hand.turns || hand.leads)) {
    $("swing").classList.add("led");
    setFan();
  }
  hand.moved = true;
  if (hand.leads) {
    hand.angle = clamp(lead(x - MID.x, y - MID.y) + hand.grip, REST, angleAt(1));
    steer(hand.angle);
    const part = partAt(hand.angle);
    // It only starts the music and stops it. Turning the record is what leads to another place.
    const does = (part !== null) === !hand.resting ? "" : hand.resting ? "Play" : "Pause";
    if (does) say(does);
    else if (saying) unsay();
  } else if (hand.turns) {
    const a = angleOf(x, y);
    if (a !== null && hand.angle !== null) hand.turned += ((((a - hand.angle + 180) % 360) + 360) % 360) - 180;
    if (a !== null) hand.angle = a;
    const each = clamp(state.duration / 10, 8, 90);
    // A finger that has reached an end does not have to come all the way back.
    hand.turned = clamp(hand.turned, (-hand.from / each) * 360, ((state.duration - 0.5 - hand.from) / each) * 360);
    hand.to = hand.from + (hand.turned / 360) * each;
    hold(hand.record + hand.turned);
    steer(angleAt(hand.to / state.duration));
    ring(hand.to / state.duration);
    say(clock(hand.to) + " / " + clock(state.duration));
  }
}
function up(x, y, lost = false) {
  const h = hand;
  if (!h) return;
  hand = null;
  $("swing").classList.remove("led");
  for (const k of $("keys").children) k.classList.remove("down");
  if (h.moved && (h.turns || h.leads)) unsay();
  const same = !lost && h.what && at(x, y) === h.what;
  if (lost) {
    // Taken away in the middle: the song stays where it was.
  } else if (h.turns && h.moved) goTo(h.to);
  else if (h.leads && h.moved) {
    const part = partAt(h.angle);
    if (part === null) {
      if (state.playing) play(false);
    } else if (!state.playing) play(true);
  } else if (same && past) {
    if (h.what === "key0") flick(1);
    else if (h.what === "key2") flick(-1);
    else if (h.what === "record" || h.what === "key1") {
      tell("song", past.all[past.at].id);
      // It stays out until the song begins.
      clearTimeout(pastUntil);
      pastUntil = setTimeout(putBack, 6000);
    }
  } else if (same && h.what === "record") click = { at: place(), timer: setTimeout(() => ((click = null), toggle()), 280) };
  else if (same && (h.what === "needle" || h.what === "key1")) toggle();
  else if (same && h.what === "key0") tell("prev");
  else if (same && h.what === "key2") tell("next");
  else if (same && h.what.startsWith("spot")) {
    goTo(spots[+h.what.slice(4)]);
    if (!state.playing) play(true);
  } else if (same && h.what.startsWith("next")) tell("song", next[+h.what.slice(4)].id);
  // Another click may come, so it turns on.
  if (h.turns && !past) spin(state.playing);
  setFan();
  tick();
  if (!lost) point(at(x, y));
}
// Remember this moment.
function love(when) {
  const key = keyOf(song),
    all = loved[key] || [];
  if (all.length >= 24) all.shift();
  if (!all.some((t) => Math.abs(t - when) < 1)) all.push(when);
  loved[key] = all;
  keepLoved();
  say("♥ " + clock(when), 1400);
}
function forget(i) {
  const key = keyOf(song);
  loved[key].splice(i, 1);
  if (!loved[key].length) delete loved[key];
  keepLoved();
}
function keepLoved() {
  localStorage.loved = JSON.stringify(loved);
  showSong("same");
}
let turned = 0;
// From the program: what the pointer does, in units of the page.
window.touch = (what, x, y, by) => {
  if (what === "move") move(x, y);
  else if (what === "down") down(x, y);
  else if (what === "up") up(x, y);
  else if (what === "lost") up(0, 0, true);
  else if (what === "leave") hand || point(null);
  else if (what === "right") {
    const i = at(x, y);
    if (i?.startsWith("spot")) forget(+i.slice(4));
  } else if (what === "wheel") {
    // Fine wheels send many small steps. Towards the hand is further back.
    turned -= by;
    const steps = Math.trunc(turned / 120);
    turned -= steps * 120;
    if (steps) flick(Math.sign(steps));
  }
};
window.setSeen = (value) => {
  seen = value;
  document.body.classList.toggle("unseen", !seen);
  tell("seen", seen);
  if (hand) return;
  spin(state.playing && !past);
  tick();
};

// Whether it is away from the upper edge of the screen.
let awayAt;
window.setAway = (value) => {
  clearTimeout(awayAt);
  const light = $("glow").classList;
  if (value) light.add("edge");
  else awayAt = setTimeout(() => light.remove("edge"), 900);
  // So that the change can be seen.
  $("glow").offsetWidth;
  light.toggle("away", value);
};

// How bright it is behind the page: a digit for every five units. Whatever is written there takes the colour that
// can be read. It sees itself and its own shade as well, so it changes only if most of what is there says so.
const EACH = 5,
  ROW = 460 / EACH;
let shades = "";
function isLight(r, now, sure) {
  const all = [],
    of = (v, max) => Math.max(0, Math.min(max, Math.floor(v / EACH)));
  for (let y = of(r.top - 6, 53), b = of(r.bottom + 6, 53); y <= b; y++)
    for (let x = of(r.left - 8, ROW - 1), e = of(r.right + 8, ROW - 1); x <= e; x++) all.push(parseInt(shades[y * ROW + x], 16) / 15);
  all.sort((a, b) => a - b);
  const at = (part) => all[Math.floor((all.length - 1) * part)];
  if (sure) return now ? at(0.62) >= 0.45 : at(0.38) > 0.55;
  return now ? !(at(0.3) < 0.45 && at(0.5) < 0.6) : at(0.7) > 0.55 && at(0.5) > 0.4;
}
// What has turned back and forth has to be sure, if two things behind it are at odds.
const turnsOf = new WeakMap();
function tone(node, box, fresh) {
  if (!shades) return;
  const now = node.classList.contains("light"),
    t = turnsOf.get(node) || { n: 0, at: -1e9 };
  if (performance.now() - t.at > 20000) t.n = 0;
  const light = isLight(box, now, t.n > 2);
  if (light === now) return;
  turnsOf.set(node, { n: t.n + 1, at: performance.now() });
  node.classList.toggle("light", light);
}
// Letters fill only a part of their line.
function inkOf(node) {
  const r = document.createRange();
  r.selectNodeContents(node);
  return r.getBoundingClientRect();
}
function toneVerse(fresh) {
  if (!verse) return;
  for (const w of verse.parts) tone(w, w.getBoundingClientRect(), fresh);
  for (const w of verse.box.lastChild.children) if (w.textContent) tone(w, inkOf(w), fresh);
}
function toneWords(fresh) {
  if (!words) return;
  const room = words.getBoundingClientRect(),
    title = words.firstChild;
  // The points where the title is cut.
  if (title.scrollWidth > title.clientWidth) tone(title, { left: room.right - 26, right: room.right - 10, top: room.top, bottom: room.top + 25 }, fresh);
  for (const w of [...words.firstChild.children, words.lastChild]) {
    const b = inkOf(w);
    // What does not fit is not seen.
    if (w.textContent && b.left < room.right && b.right > room.left) tone(w, b, fresh);
  }
}
function toneAll() {
  toneWords();
  toneVerse();
  const top = $("keys").offsetTop;
  [...$("keys").children].forEach((k, i) => tone(k, { left: KEYS + i * 36 + 6, right: KEYS + i * 36 + 30, top: top + 6, bottom: top + 30 }));
  // Beside the record, where only the arm is.
  const box = { left: MID.x + 74, right: MID.x + 86, top: 4, bottom: 150 };
  tone($("arm"), box);
  tone(document.querySelector("#ring .value"), box);
}
window.setShades = (value) => {
  shades = value;
  toneAll();
};

// —— What the player says.
const hears = {
  song(s) {
    const other = s?.id !== song?.id,
      redraw = other || s?.cover !== song?.cover;
    song = s;
    document.body.classList.toggle("on", !!s);
    if (!s) return reach();
    if (other) {
      grooves = lyrics = null;
      clearTimeout(pastUntil);
      past = null;
      clearTimeout(click?.timer);
      click = null;
    }
    writeWords();
    if (redraw) showSong(other ? "change" : "same");
    setFan();
    tick();
  },
  state(s) {
    const played = state.playing,
      length = state.duration;
    state = s;
    if (hand?.turns || hand?.leads) return;
    if (played !== s.playing && !past) spin(s.playing);
    if (length !== s.duration && spots.length) showSong("same");
    $("glow").classList.toggle("playing", s.playing);
    paintKeys();
    tick();
  },
  levels: dance,
  grooves(g) {
    grooves = g;
    if (g && !past) showSong("same");
  },
  lyrics(l) {
    lyrics = l;
    sing();
  },
  next(n) {
    next = n;
    fanOut();
  },
  crate: (c) => (crate = c),
  look(l) {
    document.documentElement.style.setProperty("--accent", l.accent);
    still = l.calm;
    document.body.classList.toggle("still", still);
    if (song) spin(state.playing && !past);
  },
};
line.onmessage = ({ data }) => data.to === "desk" && hears[data.what]?.(data.value);
$("glow").classList.add("calm");
paintStill();
steer(REST);
paintKeys();
// Another screen, another sharpness.
let ratio = devicePixelRatio;
addEventListener("resize", () => {
  if (ratio === devicePixelRatio) return;
  ratio = devicePixelRatio;
  paintStill();
  showSong("same");
});
tell("hello");
