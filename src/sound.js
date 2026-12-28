// How loud it is besides the volume: songs melt into each other, fall asleep and are equally loud.
let loudNode, fadeNode;
const fades = { song: 1, sleep: 1 },
  fading = {};
// Two songs that cross like this are together as loud as one.
const faded = () => Math.sin((fades.song * Math.PI) / 2) * Math.sin((fades.sleep * Math.PI) / 2);
function applyFades() {
  fadeNode?.gain.setTargetAtTime(faded(), context.currentTime, 0.015);
  if (web?.ready) webDo.volume();
  tail?.apply();
}
function fadeTo(name, to, seconds, then) {
  clearInterval(fading[name]);
  const from = fades[name],
    start = performance.now();
  const go = () => {
    const part = seconds ? Math.min(1, (performance.now() - start) / 1000 / seconds) : 1;
    fades[name] = from + (to - from) * part;
    applyFades();
    if (part < 1) return;
    clearInterval(fading[name]);
    then?.();
  };
  if (seconds) fading[name] = setInterval(go, 50);
  go();
}

// Equally loud. How much a file has to be turned up or down is known once it was decoded. YouTube turns
// its loud songs down by itself, to about the same.
const LOUD = 0.02;
const louds = new Map(Object.entries(JSON.parse(prefs.loud || "{}")));
const mayLevel = () => prefs.level !== "false" && !smoke;
const loudOf = (item) => (item && !item.web && mayLevel() && louds.get(item.name)) || 1;
function applyLoud(seconds) {
  loudNode?.gain.setTargetAtTime(loudOf(current), context.currentTime, seconds / 3);
}
// Parts of a song that are nearly silent do not make it a quiet song.
function levelFor(powers, peak) {
  const mean = (all) => all.reduce((a, b) => a + b, 0) / all.length;
  let heard = powers.filter((p) => p > 1e-5);
  if (!heard.length) return 1;
  const most = mean(heard);
  heard = heard.filter((p) => p > most / 10);
  const by = Math.sqrt(LOUD / mean(heard));
  // Louder only as far as nothing is cut off.
  return Math.max(0.25, by > 1 ? Math.min(by, 4, Math.max(1, 0.85 / peak)) : by);
}
function learnLoud(item, powers, peak) {
  louds.delete(item.name);
  louds.set(item.name, +levelFor(powers, peak).toFixed(3));
  if (louds.size > 3000) louds.delete(louds.keys().next().value);
  prefs.loud = JSON.stringify(Object.fromEntries(louds));
  if (item.id === current?.id) applyLoud(1.5);
}

// The end of a song goes on under the beginning of the next. For a file a second element plays the end; it
// starts silently a little earlier, to be at the same place. A song from the web keeps its own player.
const BLEND = 5;
let tail = null,
  blending = false,
  rising = false,
  unblended = -1,
  ghost = null;
// Recitations and prayers are not mixed with anything, nor are recordings of whole evenings.
const alone = (item) => /qur.?an|koran|sura[ht]?\b|recitation|قرآن|القران|سورة|تلاوة|أذان|اذان|دعاء|رقية/i.test(item.name);
const mayBlend = () =>
  prefs.blend !== "false" && !smoke && !sleepAtEnd && current && !current.video && !alone(current) &&
  current.id !== unblended && repeat !== 2 && tracks.length > 1 && media.duration >= 30 && media.duration <= 900;
function dropTail() {
  const old = tail;
  tail = null;
  if (!old) return;
  clearInterval(old.timer);
  old.end();
}
function fileTail() {
  if (!ghost) {
    const audio = new Audio(),
      gain = context.createGain();
    gain.gain.value = 0;
    context.createMediaElementSource(audio).connect(gain).connect(context.destination);
    ghost = { audio, gain };
  }
  const { audio, gain } = ghost,
    loud = loudOf(current);
  tail = {
    waiting: true,
    level: 0,
    lead: 0.08,
    tries: 0,
    apply() {
      audio.volume = media.volume;
      audio.muted = media.muted;
      gain.gain.setTargetAtTime(Math.sin((this.level * Math.PI) / 2) * loud * Math.sin((fades.sleep * Math.PI) / 2), context.currentTime, 0.01);
    },
    end() {
      gain.gain.cancelScheduledValues(0);
      gain.gain.value = 0;
      audio.pause();
      audio.removeAttribute("src");
      audio.load();
    },
  };
  tail.apply();
  audio.src = "/track/" + current.id;
  audio.defaultPlaybackRate = audio.playbackRate = media.playbackRate;
  audio.currentTime = media.currentTime + tail.lead;
  audio.play().catch(() => {});
}
// The player of the song before, for the time it is still heard.
function webTail(old) {
  let told = -1;
  tail = {
    level: 1,
    apply() {
      const v = media.muted ? 0 : Math.round(100 * media.volume * Math.sin((this.level * Math.PI) / 2) * Math.sin((fades.sleep * Math.PI) / 2));
      if (v === told) return;
      told = v;
      old.frame.contentWindow?.postMessage(JSON.stringify({ event: "command", func: "setVolume", args: [v], id: "rusty", channel: "widget" }), home);
    },
    end: () => old.frame.remove(),
  };
}
function cross() {
  const was = current;
  if (tail) {
    tail.waiting = false;
    tail.level = 1;
    tail.apply();
  }
  blending = true;
  step(1, true);
  blending = false;
  if (current === was) {
    // It was the last one.
    unblended = was.id;
    return dropTail();
  }
  const mine = tail;
  if (!mine) return;
  const start = performance.now(),
    time = alone(current) ? 0.6 : BLEND;
  mine.timer = setInterval(() => {
    mine.level = Math.max(0, 1 - (performance.now() - start) / 1000 / time);
    mine.apply();
    if (!mine.level) dropTail();
  }, 50);
}
media.addEventListener("timeupdate", () => {
  if (media.paused || !mayBlend()) return tail?.waiting && dropTail();
  const left = (media.duration - media.currentTime) / media.playbackRate;
  if (left > BLEND + 3) return tail?.waiting && dropTail();
  if (!current.web) {
    if (!tail) return left > 1 && context && fileTail();
    if (!tail.waiting) return;
    const { audio } = ghost,
      off = audio.currentTime - media.currentTime;
    if (!audio.seeking && !audio.paused && Math.abs(off) > 0.02 && tail.tries++ < 6) {
      tail.lead = Math.min(0.5, Math.max(0, tail.lead - off));
      audio.currentTime = media.currentTime + tail.lead;
      return;
    }
    // Without the end of the song there is nothing to blend.
    if (audio.seeking || audio.paused || audio.readyState < 3) return;
  }
  if (left <= BLEND) cross();
});
media.addEventListener("pause", () => blending || dropTail());
media.addEventListener("volumechange", () => tail?.apply());
// Another song is loaded.
function fadeSong() {
  unblended = -1;
  rising = blending;
  if (!blending) dropTail();
  fadeTo("song", blending ? 0 : 1, 0);
  applyLoud(0.03);
}
media.addEventListener("playing", () => {
  if (!rising) return;
  rising = false;
  fadeTo("song", 1, alone(current) ? 0.6 : BLEND / 2);
});

// Falling asleep: the last seconds get quieter, then it stops.
const DROWSY = 20;
let sleepAt = 0,
  sleepAtEnd = false,
  sleepTimer,
  drowsy = false;
function sleepNote() {
  const left = sleepAt - Date.now();
  $("sleepLeft").textContent = sleepAt ? " · " + (left > 60000 ? Math.ceil(left / 60000) + " min" : Math.max(0, Math.ceil(left / 1000)) + " s") + " left" : "";
}
function stayAwake() {
  clearInterval(sleepTimer);
  sleepAt = 0;
  sleepAtEnd = drowsy = false;
  $("sleep").value = "";
  sleepNote();
  fadeTo("sleep", 1, fades.sleep < 1 && !media.paused ? 0.8 : 0);
}
function sleepIn(ms) {
  stayAwake();
  sleepAt = Date.now() + ms;
  sleepTimer = setInterval(() => {
    sleepNote();
    const left = sleepAt - Date.now();
    if (media.paused) return left <= 0 && !drowsy && stayAwake();
    if (left > DROWSY * 1000 || drowsy) return;
    drowsy = true;
    fadeTo("sleep", 0, Math.max(1, left / 1000), () => {
      media.pause();
      // A player in a page needs a moment to stop.
      setTimeout(() => drowsy && stayAwake(), 1200);
    });
  }, 1000);
  sleepNote();
}
$("sleep").onchange = () => {
  const v = $("sleep").value;
  if (Number(v)) sleepIn(Number(v) * 60000);
  else stayAwake();
  sleepAtEnd = v === "end";
  $("sleep").value = v;
};
for (const [id, name] of [["blend", "blend"], ["level", "level"]]) {
  $(id).checked = prefs[name] !== "false";
  $(id).onchange = () => {
    prefs[name] = $(id).checked;
    applyLoud(0.5);
  };
}
