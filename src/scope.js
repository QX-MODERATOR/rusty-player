"use strict";
const ease = "cubic-bezier(.22,1,.36,1)";
let context, channels, frame, marker;
const historySize = 240;
const envelope = new Float32Array(historySize);
const samples = new Float32Array(1024);
let lastTick = -1,
  overview,
  previewRequest,
  previewVersion = 0,
  frequencyTap,
  // How loud each part of the song is, for the record on the desktop.
  grooves = null;
const spectrumBins = new Uint8Array(512);
const levels = new Float32Array(64);
function clearOverview() {
  previewVersion++;
  previewRequest?.abort();
  overview = studied = grooves = null;
  deskGrooves();
  levels.fill(0);
}
// The song is decoded once, for the overview while paused and to know how loud it is.
// Before it is played, only a short one is worth that.
let studying = -1,
  studied = null;
async function study() {
  const item = current,
    version = previewVersion;
  const room = () => (media.paused ? { time: 480, size: 16 } : { time: 1800, size: 32 });
  if (smoke || !item || item.video || item.web || !(media.duration <= room().time)) return;
  if (studying === version || studied === item.id) return;
  studying = version;
  const controller = (previewRequest = new AbortController());
  try {
    // Songs that are only skipped past are not worth it.
    await new Promise((done) => setTimeout(done, 700));
    if (version !== previewVersion) return;
    const url = "/track/" + item.id;
    const head = await fetch(url, { method: "HEAD", signal: controller.signal });
    const size = Number(head.headers.get("Content-Length"));
    if (!head.ok || !size || size > room().size * 1024 * 1024) return;
    const response = await fetch(url, { signal: controller.signal });
    if (!response.ok) return;
    const bytes = await response.arrayBuffer();
    if (version !== previewVersion) return;
    // A low rate is enough for loudness and keeps the decoded song small.
    const sound = await new OfflineAudioContext(1, 1, 8000).decodeAudioData(bytes);
    if (version !== previewVersion) return;
    const channels = Array.from({ length: sound.numberOfChannels }, (_, i) => sound.getChannelData(i)),
      count = 1008,
      peaks = new Float32Array(historySize),
      powers = [];
    for (let i = 0; i < count; i++) {
      const from = Math.floor((i * sound.length) / count),
        to = Math.max(from + 1, Math.floor(((i + 1) * sound.length) / count));
      const bin = Math.floor((i * historySize) / count);
      let sum = 0,
        peak = peaks[bin];
      for (const data of channels)
        for (let k = from; k < to; k++) {
          const v = data[k] || 0;
          sum += v * v;
          if (v > peak) peak = v;
          else if (-v > peak) peak = -v;
        }
      peaks[bin] = peak;
      powers.push(sum / ((to - from) * channels.length));
    }
    learnLoud(item, powers, Math.max(...peaks));
    overview = peaks;
    grooves = powers.map((p) => p ** 0.25);
    deskGrooves();
    studied = item.id;
    if (media.paused || calm) paintScope();
  } catch {
    /* An unsupported codec must never interrupt the media element. */
  } finally {
    if (studying === version) studying = -1;
  }
}
function setDisplay(name) {
  body.dataset.display = name;
  pressed("live", name === "live");
  pressed("spectrum", name === "spectrum");
  $("wave").setAttribute("aria-label", name === "live" ? "Audio waveform" : "Audio frequency spectrum");
  paintScope();
}
function initDisplay() {
  media.addEventListener("loadedmetadata", study);
  media.addEventListener("playing", study);
  for (const name of ["live", "spectrum"])
    $(name).onclick = () => {
      prefs.display = name;
      setDisplay(name);
      animateIn($("wave"), { opacity: 0.25, scale: 0.97 });
    };
  setDisplay(prefs.display === "spectrum" ? "spectrum" : "live");
}

function enableAudio() {
  if (!context) {
    context = new AudioContext();
    const source = context.createMediaElementSource(media);
    // Meter a parallel stereo tap. The original channel mix goes to output.
    loudNode = context.createGain();
    fadeNode = context.createGain();
    loudNode.gain.value = loudOf(current);
    fadeNode.gain.value = faded();
    source.connect(loudNode).connect(fadeNode).connect(context.destination);
    frequencyTap = context.createAnalyser();
    frequencyTap.fftSize = 1024;
    frequencyTap.smoothingTimeConstant = 0.72;
    source.connect(frequencyTap);
    const stereo = context.createGain();
    stereo.channelCountMode = "explicit";
    stereo.channelCount = 2;
    const split = context.createChannelSplitter(2);
    source.connect(stereo).connect(split);
    channels = ["left", "right"].map((id, i) => {
      const node = context.createAnalyser();
      node.fftSize = samples.length;
      split.connect(node, i);
      return { node, meter: $(id), peak: 0 };
    });
  }
  context.resume();
}
function resetScope() {
  envelope.fill(0);
  lastTick = -1;
  for (const ch of channels || []) {
    ch.peak = 0;
    ch.meter.style.transform = "scaleX(0)";
  }
  if (!frame) visualize();
}
function measure() {
  let sum = 0,
    peak = 0;
  for (const ch of channels) {
    ch.node.getFloatTimeDomainData(samples);
    let high = 0;
    for (const v of samples) {
      sum += v * v;
      high = Math.max(high, Math.abs(v));
    }
    peak = Math.max(peak, high);
    ch.peak = Math.max(high, ch.peak * 0.88);
    const db = 20 * Math.log10(Math.max(ch.peak, 0.00001));
    ch.meter.style.transform = "scaleX(" + Math.min(1, Math.max(0, 1 + db / 48)) + ")";
  }
  // Mix energy and transients to keep dynamics visible on compressed recordings.
  const level = Math.min(1, 0.4 * peak + 1.6 * Math.sqrt(sum / (2 * samples.length)));
  const tick = Math.floor(media.currentTime * 48);
  const n = lastTick < 0 ? 1 : Math.min(historySize, Math.max(0, tick - lastTick));
  if (n) {
    envelope.copyWithin(0, n);
    envelope.fill(level, historySize - n);
  } else envelope[historySize - 1] = Math.max(level, envelope[historySize - 1]);
  lastTick = tick;
}
// Colours and the lines behind the waveform change only with the window and the theme.
let paints = null,
  grid = null;
function forgetPaints() {
  paints = grid = null;
}
function paintGrid(w, h, ratio) {
  const lines = document.createElement("canvas");
  lines.width = Math.round(w * ratio);
  lines.height = Math.round(h * ratio);
  const c = lines.getContext("2d");
  c.setTransform(ratio, 0, 0, ratio, 0, 0);
  c.fillStyle = paints.line;
  for (let i = 0; i <= 10; i++) c.fillRect(Math.floor((i * (w - 1)) / 10), 0, 1, h);
  for (let i = 0; i <= 4; i++) c.fillRect(0, Math.floor((i * (h - 1)) / 4), w, 1);
  c.fillStyle = paints.track;
  for (let x = 0; x < w; x += 8) c.fillRect(x, 0, 1, x % 40 ? 4 : 8);
  c.fillRect(0, Math.floor(h / 2), w, 1);
  return lines;
}
function paintScope() {
  const canvas = $("wave"),
    w = canvas.clientWidth,
    h = canvas.clientHeight;
  if (!w || !h) return;
  const ratio = devicePixelRatio || 1;
  const width = Math.round(w * ratio),
    height = Math.round(h * ratio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  if (!paints) {
    const style = getComputedStyle(body);
    paints = Object.fromEntries(["line", "track", "accent"].map((k) => [k, style.getPropertyValue("--" + k)]));
  }
  if (grid?.width !== width || grid?.height !== height) grid = paintGrid(w, h, ratio);
  const c = canvas.getContext("2d");
  c.setTransform(1, 0, 0, 1, 0, 0);
  c.clearRect(0, 0, width, height);
  c.drawImage(grid, 0, 0);
  c.setTransform(ratio, 0, 0, ratio, 0, 0);
  const accent = paints.accent;
  const preview = (media.paused || calm) && overview;
  const values = preview ? overview : envelope;
  if (body.dataset.display === "spectrum") {
    if (frequencyTap && !media.paused && !calm) {
      frequencyTap.getByteFrequencyData(spectrumBins);
      for (let i = 0; i < levels.length; i++) {
        const a = Math.floor(Math.pow(511, i / 64)),
          b = Math.ceil(Math.pow(511, (i + 1) / 64));
        let peak = 0;
        for (let j = a; j < b; j++) peak = Math.max(peak, spectrumBins[j]);
        levels[i] = peak / 255;
      }
    }
    const pitch = w / levels.length;
    c.fillStyle = accent;
    for (let i = 0; i < levels.length; i++) {
      const amplitude = Math.max(2, levels[i] * (h - 8));
      c.globalAlpha = 0.55 + 0.45 * levels[i];
      c.fillRect(i * pitch, h - amplitude, Math.max(1, pitch - 2), amplitude);
    }
    c.globalAlpha = 1;
    return;
  }
  c.fillStyle = accent;
  const bars = Math.min(historySize, Math.floor(w / 3)),
    pitch = w / bars;
  for (let i = 0; i < bars; i++) {
    let value = 0;
    for (let j = Math.floor((i * historySize) / bars); j < ((i + 1) * historySize) / bars; j++)
      value = Math.max(value, values[j]);
    if (value < 0.0001) continue;
    c.globalAlpha = preview
      ? i / bars < media.currentTime / media.duration
        ? 1
        : 0.52
      : 0.45 + 0.55 * (i / bars);
    const amp = Math.max(1, Math.round(value * h * 0.46));
    c.fillRect(
      Math.floor(i * pitch),
      h / 2 - amp,
      Math.max(1, Math.floor((i + 1) * pitch) - Math.floor(i * pitch) - 1),
      amp * 2,
    );
  }
}
// Whether any of the window can be seen; the program looks once a second.
let seen = true;
window.setSeen = (value) => {
  seen = value;
  if (!frame) visualize();
};
// The screen may show 165 pictures a second. This many look the same and cost a fifth.
const pause = 1000 / 30;
let angle = 0,
  turnedAt = 0;
function turnRecord(active) {
  const now = performance.now();
  if (active && turnedAt) {
    angle = (angle + (Math.min(200, now - turnedAt) / 9000) * 360) % 360;
    $("record").firstElementChild.style.transform = "rotate(" + angle.toFixed(2) + "deg)";
  }
  turnedAt = active ? now : 0;
}
function visualize() {
  frame = 0;
  const active = channels && !media.paused && !calm && !document.hidden && seen;
  turnRecord(active);
  if (active) measure();
  else for (const ch of channels || []) ch.meter.style.transform = "scaleX(0)";
  if (marker) {
    for (let i = 0; i < 3; i++)
      marker.children[i].style.transform =
        "scaleY(" + (active ? 0.16 + 0.84 * envelope[239 - i * 3] : [0.4, 0.8, 0.55][i]) + ")";
  }
  if (!current?.video) paintScope();
  if (active) frame = setTimeout(() => (frame = requestAnimationFrame(visualize)), pause - 5);
}
