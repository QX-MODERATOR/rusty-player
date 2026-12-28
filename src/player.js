"use strict";
const $ = (id) => document.getElementById(id),
  body = document.body,
  media = $("media");
const send = (s) => window.ipc.postMessage(s),
  smoke = Boolean(window.rustySmoke);
const icons = {
  searchIcon: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6",
  remove: "M6 6l12 12M18 6 6 18",
  tick: "m5 12.500 4.500 4.500L19 7.500",
  ear: "M4 10v4M8 7v10M12 4v16M16 8v8M20 10v4",
  playNext: "M4 5l9 6-9 6ZM17 4v10m-4-1 4 4 4-4M4 21h16",
  toTop: "M5 4h14M12 20V9m-5 5 5-5 5 5",
  toEnd: "M5 20h14M12 4v11m-5-5 5 5 5-5",
  openWith: "M14 4h6v6m0-6-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4",
  copy: "M9 9h9a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2ZM5 15a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2h7a2 2 0 0 1 2 1",
  path: "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1m2 4a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1",
  person: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 20q1-6 8-6t8 6",
  web: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M3 12h18M12 3q-8 9 0 18 8-9 0-18",
  image: "M4 5h16v14H4ZM4 16l5-5 4 4 3-3 4 4M15 9h.01",
  info: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5m0-8h.01",
  rename: "M4 20l1-4L16 5l3 3L8 19ZM13 8l3 3",
  trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5m4-5v5",
  help: "M9 8a3 3 0 1 1 5 2c-1 1-2 1-2 4M12 18h.01M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0",
  up: "m6 15 6-6 6 6",
  down: "m6 9 6 6 6-6",
  folder: "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM3 10h18",
  openTop: "M12 4v16M4 12h16",
  edit: "M3 7h5m4 0h9M3 17h10m4 0h4M8 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0m5 10a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
  theme: "M12 2a10 10 0 1 0 10 10A10 10 0 0 1 12 2Z",
  motion: "M3 12h4l3-9 4 18 3-9h4",
  queue: "M3 5h18M3 12h10M3 19h10M17 10l5 4-5 4Z",
  play: "M7 4l13 8-13 8Z",
  pause: "M6 5h4v14H6zM14 5h4v14h-4z",
  next: "M4 5l11 7-11 7ZM19 5v14",
  prev: "M20 5L9 12l11 7ZM5 5v14",
  shuffle: "M3 6h3c5 0 7 12 12 12h3m-3-3 3 3-3 3M3 18h3q2 0 4-3m4-6q2-3 4-3h3m-3-3 3 3-3 3",
  repeat: "M3 11V9q0-4 4-4h13l-3-3m3 3-3 3m4 5v2q0 4-4 4H4l3-3m-3 3 3 3",
  mute: "M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14",
  silent: "M3 9h4l5-4v14l-5-4H3zM16 9l6 6m0-6-6 6",
  full: "M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5",
  music: "M9 17V5l12-3v14M9 17a3 3 0 1 1-3-3h3M21 16a3 3 0 1 1-3-3h3",
};
const icon = (k) => '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + icons[k] + '"/></svg>';
for (const k in icons) if ($(k)) $(k).innerHTML = icon(k);
let timer;
function notice(message, time = 2600) {
  const out = document.querySelector("output");
  out.hidden = false;
  animateIn(out, { opacity: 0, translate: "0 -10px" });
  out.textContent = message;
  clearTimeout(timer);
  timer = setTimeout(() => (out.hidden = true), time);
}
const prefs = localStorage;
const system = matchMedia("(prefers-color-scheme: light)");
let hue = Number(prefs.hue || 0),
  mode = prefs.mode || "dark";
let calm =
  prefs.calm === undefined
    ? matchMedia("(prefers-reduced-motion: reduce)").matches
    : prefs.calm === "true";
function pressed(id, value) {
  $(id).setAttribute("aria-pressed", String(value));
}
function appearance() {
  body.dataset.hue = hue;
  body.dataset.mode = mode;
  body.dataset.glass = prefs.glass || "frost";
  body.classList.toggle("light", mode === "light" || (mode === "auto" && system.matches));
  body.classList.toggle("acrylic", !!window.nativeGlass);
  $("glass").value = body.dataset.glass;
  body.classList.toggle("calm", calm);
  $("theme").title = "Theme · " + mode;
  $("motion").title = calm ? "Enable motion" : "Reduce motion";
  pressed("motion", !calm);
  if (document.readyState !== "loading") showLook();
  forgetPaints();
  if (!frame) visualize();
}
function changeSurface() {
  if (calm || !document.startViewTransition) {
    appearance();
    return;
  }
  document.startViewTransition(appearance);
}
$("glass").onchange = () => {
  prefs.glass = $("glass").value;
  appearance();
};
$("theme").onclick = () => {
  mode = prefs.mode = { dark: "light", light: "auto", auto: "dark" }[mode];
  changeSurface();
  notice("Theme · " + mode);
};
$("color").onclick = () => {
  hue = (hue + 1) % 3;
  prefs.hue = hue;
  changeSurface();
};
$("motion").onclick = () => {
  calm = !calm;
  prefs.calm = calm;
  if (calm) document.getAnimations().forEach((a) => a.cancel());
  appearance();
};
function queue(open) {
  const panel = document.querySelector("aside"),
    deck = document.querySelector("section");
  const before = deck.getBoundingClientRect();
  const changed = body.classList.contains("closed") === open;
  body.classList.toggle("closed", !open);
  panel.inert = !open;
  pressed("queue", open);
  if (!calm && changed) {
    const dx = (before.width - deck.getBoundingClientRect().width) / 2;
    animateIn(deck, { translate: dx + "px 0", opacity: 0.75 });
    if (open) animateIn(panel, { opacity: 0, translate: "24px 0" });
  }
}
$("queue").onclick = () => queue(body.classList.contains("closed"));
system.onchange = appearance;
let resize;
window.onresize = () => {
  clearTimeout(resize);
  resize = setTimeout(appearance, 90);
};
let tracks = [],
  current = null,
  shuffled = false,
  repeat = 0,
  historyIds = [],
  bag = [];
new ResizeObserver(paintScope).observe($("wave"));
document.addEventListener("visibilitychange", () => {
  if (!frame) visualize();
});
media.addEventListener("seeked", resetScope);
function syncRow() {
  marker = document.querySelector(".selected .signal");
  if (!frame) visualize();
}
const called = (item) => ({ youtube: "YouTube", spotify: "Spotify" })[item.ext] || item.ext.toUpperCase();
function parts(item) {
  return [item.title, item.artist || "Local file"];
}

function render() {
  const list = $("list"),
    query = $("search").value.trim().toLowerCase();
  list.replaceChildren();
  const stagger = !query && list.scrollTop === 0 && !calm;
  $("count").textContent = tracks.length;
  $("clear").hidden = !tracks.length;
  tracks.forEach((item, i) => {
    if (!(item.name + "\n" + item.artist + " - " + item.title).toLowerCase().includes(query)) return;
    const row = document.createElement("div");
    row.dataset.track = item.id;
    row.className = "row" + (item.id === current?.id ? " selected" : "");
    row.innerHTML =
      '<button class="song"><span class="number"></span><span class="signal" aria-hidden="true"><i></i><i></i><i></i></span><span class="thumb"></span><span class="title"><b dir="auto"></b><small dir="auto"></small></span></button><button class="remove" title="Remove from queue">' +
      icon("remove") +
      "</button>";
    const [title, artist] = parts(item);
    row.querySelector(".thumb").replaceWith(thumb(item));
    row.querySelector(".number").textContent = String(i + 1).padStart(2, "0");
    row.querySelector("b").textContent = title;
    row.querySelector("small").textContent = artist === "Local file" ? called(item) : artist;
    row.firstChild.title = item.name;
    row.lastChild.setAttribute("aria-label", "Remove " + title);
    row.firstChild.onclick = () => {
      select(item, true);
      if (innerWidth <= 800) queue(false);
    };
    row.lastChild.onclick = () => send("remove:" + i);
    list.append(row);
    if (stagger && i < 6) animateIn(row, { opacity: 0, translate: "12px 0" }, i * 32);
  });
  syncRow();
  if (!list.childElementCount)
    list.innerHTML =
      '<div class="empty">' +
      icon("music") +
      (tracks.length ? "No matching tracks" : "Your queue is empty<br>Choose a folder or add files") +
      "</div>";
}
// The song that was on when the player was closed, and where. It is only for the first song shown.
let lastPlace = null;
function goToPlace() {
  const place = lastPlace;
  lastPlace = null;
  // From the beginning if it was as good as over.
  if (place && place.id === current?.id && place.at < media.duration - 5) media.currentTime = place.at;
}
media.addEventListener("loadedmetadata", goToPlace);
function receive(items, id, error) {
  const old = tracks.findIndex((t) => t.id === current?.id);
  tracks = items;
  bag = [];
  upNext = upNext.filter((n) => items.some((t) => t.id === n));
  const same = items.find((t) => t.id === current?.id);
  if (same && same.name !== current.name) {
    // Its file has another name now; the sound goes on.
    current = same;
    [$("track").textContent, $("artist").textContent] = parts(same);
    $("track").title = same.name;
    setTrackMetadata(same);
    publish();
  }
  historyIds = historyIds.filter((n) => items.some((t) => t.id === n));
  for (const [n, t] of thumbs) {
    if (items.some((t) => t.id === n)) continue;
    nearby.unobserve(t);
    thumbs.delete(n);
  }
  if (error) notice(error);
  if (id !== null) $("search").value = "";
  if (!items.length) {
    $("search").value = "";
    setTrackMetadata(null);
    current = null;
    clearLyrics();
    body.classList.add("emptyPlayer");
    clearOverview();
    resetScope();
    $("format").textContent = "";
    $("clock").textContent = "0:00";
    publish();
    media.pause();
    closeWeb();
    media.removeAttribute("src");
    media.load();
    $("track").textContent = "Open your music";
    $("artist").textContent = "Drop audio or video here";
    $("status").textContent = "Local player";
    $("transport").hidden = true;
    $("library").hidden = false;
    body.classList.remove("video");
    media.hidden = $("full").hidden = true;
  } else if (!items.some((t) => t.id === current?.id)) {
    select(
      items.find((t) => t.id === (id ?? lastPlace?.id)) || items[Math.max(0, old) % items.length],
      id !== null || !media.paused,
    );
  }
  render();
  findCovers();
  if (renamed !== null && mayFind() && items.some((t) => t.id === renamed)) send("again:" + renamed);
  renamed = null;
  // The queue has others now.
  suggested(null, []);
  if (!media.paused) suggest();
}
function start() {
  enableAudio();
  media.play().catch((e) => {
    if (e.name !== "AbortError") notice("Playback unavailable · Check the file or codec");
  });
}
// A new number whenever a cover changes, or the old picture would stay.
const coverNumbers = new Map();
const coverOf = (item) => "/cover/" + item.id + "?" + (coverNumbers.get(item.id) || 0);
// As large as it is shown and not more, or a long queue would fill the memory with whole pictures.
async function smallPicture(url, side) {
  const whole = await createImageBitmap(await (await fetch(url)).blob()),
    pic = document.createElement("canvas"),
    cut = Math.min(whole.width, whole.height);
  pic.width = pic.height = side;
  const c = pic.getContext("2d", { willReadFrequently: true });
  c.imageSmoothingQuality = "high";
  c.drawImage(whole, (whole.width - cut) / 2, (whole.height - cut) / 2, cut, cut, 0, 0, side, side);
  whole.close();
  return pic;
}
// The new picture melts in over the old one, which stays until it is covered.
function setPicture(holder, url, big = false) {
  const turn = (holder.next = {});
  return smallPicture(url, big ? 256 : 72).then(
    (pic) => {
      if (holder.next !== turn) return;
      const old = [...holder.children];
      holder.append(pic);
      const clear = () => old.forEach((o) => o.remove());
      if (calm || !seen) return clear();
      const melt = pic.animate(
        old.length
          ? [
              { opacity: 0, scale: 1.35, filter: "blur(" + (big ? 9 : 5) + "px) brightness(1.5)" },
              { opacity: 1, scale: 1, filter: "blur(0) brightness(1)" },
            ]
          : [{ opacity: 0 }, { opacity: 1 }],
        { duration: old.length ? (big ? 1100 : 800) : 260, easing: ease },
      );
      melt.onfinish = melt.oncancel = clear;
    },
    () => {},
  );
}
// Pictures in the queue are made when they come near, and stay when the queue is drawn again.
const thumbs = new Map();
const nearby = new IntersectionObserver(
  (all) => {
    for (const { target, isIntersecting } of all) {
      const item = isIntersecting && tracks.find((t) => t.id === target.track);
      if (!item) continue;
      nearby.unobserve(target);
      setPicture(target, coverOf(item));
    }
  },
  { root: $("list"), rootMargin: "240px 0px" },
);
function thumb(item) {
  let t = thumbs.get(item.id);
  if (!t) {
    t = document.createElement("span");
    t.className = "thumb";
    t.track = item.id;
    thumbs.set(item.id, t);
  }
  if (!t.next) nearby.observe(t);
  return t;
}
function showCover(item) {
  setPicture($("label"), coverOf(item), true);
}
// The song that is on goes first, but not songs that are only skipped.
let coverTimer;
const mayFind = () => prefs.online !== "false" && !smoke;
function findCover() {
  clearTimeout(coverTimer);
  if (mayFind()) coverTimer = setTimeout(() => current && !current.found && send("find:" + current.id), 1200);
}
// Then the others, from here on.
function findCovers() {
  const at = Math.max(0, tracks.findIndex((t) => t.id === current?.id)),
    all = [...tracks.slice(at), ...tracks.slice(0, at)].filter((t) => !t.found);
  send("find:" + JSON.stringify(mayFind() ? all.map((t) => t.id) : []));
}
function newCover(id, found) {
  const item = tracks.find((t) => t.id === id);
  if (!item) return;
  item.found = found;
  coverNumbers.set(id, (coverNumbers.get(id) || 0) + 1);
  const t = thumbs.get(id);
  if (t?.next) setPicture(t, coverOf(item));
  if (current?.id !== id) return;
  current.found = found;
  showCover(current);
  deskState();
  if (web) webArt(current);
  if (!calm && seen) $("record").animate([{ scale: 1 }, { scale: 1.05, offset: 0.4 }, { scale: 1 }], { duration: 1100, easing: "ease-in-out" });
}
function select(item, autoplay) {
  body.classList.remove("emptyPlayer");
  current = item;
  clearOverview();
  clearLyrics();
  resetScope();
  $("format").textContent = called(item);
  animateIn($("record"), { opacity: 0.2, scale: 0.8, translate: "-12px 0" });
  animateIn($("track"), { opacity: 0, translate: "0 10px" });
  animateIn($("artist"), { opacity: 0, translate: "0 6px" }, 55);
  animateIn($("scope"), { opacity: 0.4, scale: 0.98 }, 45);
  [$("track").textContent, $("artist").textContent] = parts(item);
  $("track").title = item.name;
  setTrackMetadata(item);
  showCover(item);
  findCover();
  $("status").textContent = "Ready";
  $("transport").hidden = false;
  $("library").hidden = true;
  body.classList.toggle("video", item.video);
  media.hidden = $("full").hidden = !item.video;
  load(item, !!autoplay);
  publish();
  media.playbackRate = media.defaultPlaybackRate;
  progress();
  const previous = document.querySelector(".row.selected");
  previous?.classList.remove("selected");
  const active = document.querySelector('[data-track="' + item.id + '"]');
  active?.classList.add("selected");
  syncRow();
  active?.scrollIntoView({ block: "nearest" });
  if (active) animateIn(active, { opacity: 0.55, translate: "-5px 0" });
  if (autoplay) start();
}
// `--play` asked for a song.
function playTrack(id) {
  const item = tracks.find((t) => t.id === id);
  if (!item) notice("That song is no longer in the queue");
  else if (item.id === current?.id) start();
  else select(item, true);
}
// Songs that were asked to come next, whatever the order is.
let upNext = [];
function playNext(item) {
  upNext = upNext.filter((id) => id !== item.id);
  upNext.unshift(item.id);
  notice("Plays next · " + parts(item)[0]);
}
function step(direction, ended = false) {
  if (!current) return;
  if (ended && repeat === 2) {
    media.currentTime = 0;
    start();
    return;
  }
  const wanted = direction > 0 && tracks.find((t) => t.id === upNext[0]);
  if (wanted) {
    upNext.shift();
    if (shuffled) historyIds.push(current.id);
    select(wanted, true);
    return;
  }
  let i = tracks.findIndex((t) => t.id === current.id) + direction;
  if (shuffled && tracks.length > 1) {
    if (direction < 0) {
      const last = historyIds.pop();
      if (last === undefined) {
        media.currentTime = 0;
        return;
      }
      i = tracks.findIndex((t) => t.id === last);
    } else {
      if (!bag.length) {
        if (ended && !repeat && historyIds.length >= tracks.length - 1) return;
        bag = tracks.filter((t) => t.id !== current.id);
      }
      historyIds.push(current.id);
      i = tracks.indexOf(bag.splice(Math.floor(Math.random() * bag.length), 1)[0]);
    }
  } else if (ended && !repeat && i === tracks.length) return;
  select(tracks[(i + tracks.length) % tracks.length], true);
}
$("start").onclick = $("add").onclick = () => send("open");
// A question that has to be answered first, for what cannot be undone.
function sure(title, text, yes, then) {
  const box = $("alert");
  if (box.open) return;
  $("alertTitle").textContent = title;
  $("alertText").textContent = text;
  $("alertYes").textContent = yes;
  box.returnValue = "";
  box.onclose = () => box.returnValue === "yes" && then();
  box.showModal();
  // Enter alone must not remove anything.
  $("alertNo").focus({ focusVisible: false });
}
$("clear").onclick = () =>
  sure("Clear the queue?", tracks.length === 1 ? "The song leaves the queue. Its file stays on this PC." : "All " + tracks.length + " songs leave the queue. Your files stay on this PC.", "Clear", () => send("clear"));
$("search").oninput = render;
$("play").onclick = () => (!current ? send("open") : media.paused ? start() : media.pause());
media.onclick = () => {
  if (!document.fullscreenElement) $("play").click();
};
document.addEventListener("fullscreenchange", () => {
  media.controls = !!document.fullscreenElement;
});

$("next").onclick = () => step(1);
$("prev").onclick = () => step(-1);
$("shuffle").onclick = () => {
  shuffled = !shuffled;
  historyIds = [];
  bag = [];
  pressed("shuffle", shuffled);
  notice(shuffled ? "Shuffle on" : "Shuffle off");
};
$("repeat").onclick = () => {
  repeat = (repeat + 1) % 3;
  pressed("repeat", !!repeat);
  $("repeat").innerHTML = icon("repeat") + (repeat === 2 ? "1" : "");
  notice(($("repeat").title = ["Repeat off", "Repeat queue", "Repeat track"][repeat]));
};
$("full").onclick = () => media.requestFullscreen();
$("rate").onclick = () => {
  const rates = [0.5, 0.75, 1, 1.25, 1.5, 2];
  media.defaultPlaybackRate = media.playbackRate =
    rates[(rates.indexOf(media.playbackRate) + 1) % rates.length];
  animateIn($("rate"), { scale: 0.85 });
  $("rate").textContent = media.playbackRate + "×";
};
function volume() {
  $("vol").value = media.muted ? 0 : media.volume * 100;
  $("vol").style.setProperty("--fill", $("vol").value + "%");
  $("mute").innerHTML = icon(+$("vol").value ? "mute" : "silent");
}
media.volume = Number(prefs.volume ?? 0.75);
media.muted = smoke || prefs.muted === "true";
$("vol").oninput = () => {
  media.muted = false;
  prefs.muted = false;
  prefs.volume = media.volume = $("vol").value / 100;
  volume();
};
$("mute").onclick = () => {
  prefs.muted = media.muted = !media.muted;
  volume();
};
const time = (t) => Math.floor(t / 60) + ":" + String(Math.floor(t % 60)).padStart(2, "0");
function progress() {
  const d = Number.isFinite(media.duration) ? media.duration : 0;
  $("clock").textContent = $("elapsed").textContent = time(media.currentTime);
  $("duration").textContent = time(d);
  $("seek").value = d ? (media.currentTime / d) * 1000 : 0;
  $("seek").style.setProperty("--fill", $("seek").value / 10 + "%");
}
$("seek").oninput = () => {
  if (Number.isFinite(media.duration)) media.currentTime = (media.duration * $("seek").value) / 1000;
  progress();
};
media.ontimeupdate = media.ondurationchange = progress;
media.onplay = () => {
  body.classList.add("playing");
  $("play").innerHTML = icon("pause");
  animateIn($("play").firstChild, { opacity: 0, scale: 0.62 });
  $("play").title = "Pause (Space)";
  $("status").textContent = "Now playing";
  if (!frame) visualize();
};
media.onpause = () => {
  body.classList.remove("playing");
  if (!frame) visualize();
  $("play").innerHTML = icon("play");
  animateIn($("play").firstChild, { opacity: 0, scale: 0.62 });
  $("play").title = "Play (Space)";
  $("status").textContent = current ? "Paused" : "Local player";
};
media.onended = () => (sleepAtEnd ? stayAwake() : step(1, true));
media.onerror = () => {
  if (current) notice("Unable to open this file · Check location or codec");
};
if (smoke) {
  function verifyMetadata(state) {
    const title=parts(current)[0];
    if(document.title!==title)throw Error("Stale document title");
    if(browserSession && (browserSession.metadata?.title!==title || browserSession.playbackState!==state))
       throw Error("Stale browser media session: "+state);
    return title;
  }
  window.onerror = (m) => send("test:error " + m);
  media.onerror = () => send("test:media error " + media.error.message);
  media.onplaying = () => {
    media.onplaying = null;
    media.onseeked = () => {
      media.onseeked = null;
      const result =
        "played and sought " + media.currentTime + " / " + media.duration + " state " + context.state;
      if (
        Math.abs(media.currentTime - media.duration / 2) > 0.3 ||
        context.state !== "running" ||
        (current.video && !media.videoWidth)
      )
        throw Error("Playback check failed");
      verifyMetadata("playing");
      if ($("tuneBox").hidden || !$("tune").offsetWidth) throw Error("Missing search bar");
      $("spectrum").click();
      if (body.dataset.display !== "spectrum") throw Error("Spectrum switch failed");
      $("live").click();
      $("edit").click();
      for (const choice of ["solid", "clear", "frost"]) {
        $("glass").value = choice;
        $("glass").onchange();
        if (body.dataset.glass !== choice || prefs.glass !== choice) throw Error("Glass setting failed");
      }
      if (!$("panel").matches(":popover-open")) throw Error("Toolbar editor failed");
      $("choices").querySelector("input").click();
      if ($("openTop").hidden || JSON.parse(prefs.toolbar).hidden.includes("openTop"))
        throw Error("Toolbar save failed");
      $("size").value = "Large";
      $("size").onchange();
      if (
        document.querySelector("header").scrollWidth >
        document.querySelector("header").clientWidth + 1
      )
        throw Error("Toolbar overflow");
      $("choices").children[0].lastChild.click();
      if (settings.order[1] !== "openTop") throw Error("Reorder failed");
      $("reset").click();
      $("panel").hidePopover();
      document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "s", bubbles: true }));
      if (!shuffled) throw Error("Key binding failed");
      $("shuffle").click();
      if (current.name.startsWith("RustyProbe - ")) {
        media.addEventListener("pause", () => send("test:Windows pause received"), { once: true });
        return;
      }
      media.pause();
      publish();
      verifyMetadata("paused");
      if (tracks.length < 2) {
        send("test:" + result);
        return;
      }
      const previous = current.id;
      $("search").value = "no-track-matches-xyz";
      render();
      if (document.querySelector(".song")) throw Error("Search failed");
      $("search").value = "";
      render();
      media.onplaying = () => {
        verifyMetadata("playing");
        media.pause();
        publish();
        const pausedTitle=verifyMetadata("paused");
        if (current.id === previous) throw Error("Next failed");
        send("test:" + result + "; search, next and paused metadata passed: "+pausedTitle);
      };
      $("next").click();
    };
    media.currentTime = media.duration / 2;
  };
  setTimeout(
    () => send("test:timeout " + media.readyState + " " + media.paused + " " + context?.state),
    7000,
  );
}
volume();
initDisplay();
appearance();
queue(innerWidth > 800);
