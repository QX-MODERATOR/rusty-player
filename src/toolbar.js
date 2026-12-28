const labels = {
  openTop: "Add files",
  folder: "Select folder",
  color: "Accent color",
  theme: "Theme",
  motion: "Motion",
  queue: "Queue",
  help: "Shortcuts",
};
const defaults = () => ({
  order: Object.keys(labels),
  hidden: ["openTop", "help"],
  size: "Regular",
  now: true,
});
let settings = defaults();
try {
  const saved = JSON.parse(prefs.toolbar);
  if (
    saved.order.length === settings.order.length &&
    settings.order.every((id) => saved.order.includes(id))
  )
    settings = saved;
} catch {}
const tools = document.querySelector(".tools");
$("edit").innerHTML = icon("edit");
$("openTop").innerHTML = icon("openTop");
$("folder").innerHTML = icon("folder");
$("openTop").onclick = $("add").onclick;
$("openFolder").onclick = $("folder").onclick = $("browse").onclick = () => send("folder");
function scanStart() {
  $("openFolder").disabled = $("folder").disabled = $("browse").disabled = true;
  $("browse").textContent = "Scanning";
}
function scanDone(n) {
  $("openFolder").disabled = $("folder").disabled = $("browse").disabled = false;
  $("browse").textContent = "Folder";
  notice(n ? "Found " + n + " media file" + (n === 1 ? "" : "s") : "No supported files found");
}
function animateIn(node, from, delay = 0) {
  if (!calm && seen && node)
    node.animate([from, { opacity: 1, translate: "0 0", scale: 1 }], {
      duration: 320,
      delay,
      fill: "backwards",
      easing: ease,
    });
}
document.addEventListener(
  "click",
  (event) => {
    const target = event.target.closest("button");
    if (!target || calm) return;
    target.animate([{ scale: 0.93 }, { scale: 1.035, offset: 0.58 }, { scale: 1 }], {
      duration: 280,
      easing: "ease-out",
    });
    const rect = target.getBoundingClientRect();
    const wave = document.createElement("span");
    wave.className = "ripple";
    wave.style.left = (event.detail ? event.clientX - rect.left : rect.width / 2) + "px";
    wave.style.top = (event.detail ? event.clientY - rect.top : rect.height / 2) + "px";
    target.append(wave);
    const effect = wave.animate(
      [
        { scale: 0, opacity: 0.22 },
        { scale: Math.max(rect.width, rect.height) / 8, opacity: 0 },
      ],
      { duration: 420, easing: ease },
    );
    effect.onfinish = effect.oncancel = () => wave.remove();
  },
  true,
);
function toolbar(save = true) {
  const old = new Map([...tools.children].map((b) => [b, b.getBoundingClientRect()]));
  body.dataset.size = settings.size;
  $("size").value = settings.size;
  $("showNow").checked = settings.now;
  $("now").hidden = !settings.now || !current;
  settings.order.forEach((id, index) => {
    const button = $(id);
    button.hidden = settings.hidden.includes(id);
    button.style.order = index;
  });
  if (save) {
    prefs.toolbar = JSON.stringify(settings);
    for (const [button, rect] of old) {
      if (button.hidden) continue;
      const dx = rect.left - button.getBoundingClientRect().left;
      if (dx || !rect.width)
        animateIn(button, rect.width ? { translate: dx + "px 0" } : { opacity: 0, scale: 0.97 });
    }
  }
}
function choices() {
  $("choices").replaceChildren();
  settings.order.forEach((id, index) => {
    const line = document.createElement("div");
    line.className = "cell";
    line.innerHTML = '<input type="checkbox" role="switch"><span></span><button>↑</button><button>↓</button>';
    line.children[1].textContent = labels[id];
    const box = line.firstChild;
    box.checked = !settings.hidden.includes(id);
    box.setAttribute("aria-label", "Show " + labels[id]);
    box.onchange = () => {
      settings.hidden = settings.hidden.filter((k) => k !== id);
      if (!box.checked) settings.hidden.push(id);
      toolbar();
    };
    for (const dir of [-1, 1]) {
      const button = line.children[dir === 1 ? 3 : 2];
      const dest = index + dir;
      button.innerHTML = icon(dir === 1 ? "down" : "up");
      button.title = "Move " + labels[id] + (dir === 1 ? " down" : " up");
      button.disabled = !settings.order[dest];
      button.onclick = () => {
        settings.order.splice(index, 1);
        settings.order.splice(dest, 0, id);
        toolbar();
        choices();
        const moved = $("choices").children[dest];
        animateIn(moved, { translate: "0 " + -dir * 32 + "px" });
        moved.children[dir === 1 ? 3 : 2].focus();
      };
    }
    $("choices").append(line);
  });
}
$("size").onchange = () => {
  settings.size = $("size").value;
  toolbar();
};
$("showNow").onchange = () => {
  settings.now = $("showNow").checked;
  toolbar();
};
$("online").checked = prefs.online !== "false";
$("online").onchange = () => {
  prefs.online = $("online").checked;
  findCovers();
};
$("reset").onclick = () => {
  settings = defaults();
  prefs.glass = "frost";
  appearance();
  toolbar();
  choices();
};
$("shortcuts").onclick = () => $("keys").showPopover();
// The settings look like those of a phone: tiles, switches, and pages that slide in.
const tiles = {
  blend: "M15 12a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0M20 12a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0",
  loud: "M5 10v4M9 6v12M13 9v6M17 4v16M21 10v4",
  moon: "M20 14.5A8.5 8.5 0 1 1 9.5 4a7 7 0 0 0 10.5 10.5Z",
  sun: "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.400 1.400m11.200 11.200L19 19M5 19l1.400-1.400M17.600 6.400 19 5",
  brush: "M20 4 10 14m-1 0a4 4 0 0 1 2 2c0 3-3 4-7 4 2-1 1-6 5-6Z",
  drop: "M12 3q7 8 7 12a7 7 0 0 1-14 0q0-4 7-12Z",
  motion: icons.motion,
  picture: icons.image,
  scribe: "M12 3l1.800 5.200L19 10l-5.200 1.800L12 17l-1.800-5.200L5 10l5.200-1.800ZM18 16v4M16 18h4",
  words: "M4 5h16v11h-8l-4 4v-4H4ZM8 9h8M8 12h5",
  star: "M12 3l2.500 6.500L21 12l-6.500 2.500L12 21l-2.500-6.500L3 12l6.500-2.500Z",
  search: icons.searchIcon,
  globe: icons.web,
  screen: "M3 5h18v11H3ZM9 20h6M12 16v4",
  layers: "M12 3l9 5-9 5-9-5ZM3 13l9 5 9-5",
  hand: "M5 3l14 7-6 2-2 6Z",
  pin: "M9 3h6l-1 6 3 4H7l3-4ZM12 13v8",
  stays: "M4 5h16v11H4ZM9 20h6M10.500 8v5l4-2.500Z",
  bell: "M6 16v-5a6 6 0 0 1 12 0v5l2 2H4ZM10 21h4",
  update: "M12 4v11M7 11l5 5 5-5M5 20h14",
  record: "M12 3.5a8.5 8.5 0 1 0 0 17a8.5 8.5 0 0 0 0-17ZM12 9.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 0 0 0-5Z",
  lock: "M6 11h12v9H6ZM8.500 11V8a3.500 3.500 0 0 1 7 0v3",
  link: icons.path,
  letters: "M3 19 8 6l5 13M5 15h6M15 19l3-8 3 8M16 17h4",
  note: icons.music,
  grid: "M4 4h6v6H4ZM14 4h6v6h-6ZM4 14h6v6H4ZM14 14h6v6h-6Z",
  keys: "M3 6h18v12H3ZM7 10h.01M11 10h.01M15 10h.01M8 14h8",
};
for (const t of document.querySelectorAll("[data-tile]"))
  t.innerHTML = '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + tiles[t.dataset.tile] + '"/></svg>';
function settingsPage(inner) {
  $("mainPage").hidden = inner;
  $("choicesPage").hidden = $("panelBack").hidden = !inner;
  $("panelTitle").textContent = inner ? "Buttons" : "Settings";
}
let settingsAt = 0;
$("openChoices").onclick = () => {
  settingsAt = $("panel").scrollTop;
  settingsPage(true);
  $("panel").scrollTop = 0;
  animateIn($("choicesPage"), { opacity: 0, translate: "70px 0" });
};
$("panelBack").onclick = () => {
  settingsPage(false);
  $("panel").scrollTop = settingsAt;
  animateIn($("mainPage"), { opacity: 0, translate: "-50px 0" });
};
$("panel").addEventListener("beforetoggle", (e) => {
  if (e.newState !== "open") return;
  settingsPage(false);
  showLook();
});
// The list of a select, drawn here instead of by Windows. The select keeps the value.
const picker = document.createElement("div");
picker.id = "picker";
picker.popover = "auto";
picker.setAttribute("role", "listbox");
let picking = null,
  pickedAt = 0;
function openPicker(select) {
  // The press that closed it does not open it again.
  if (picking === select && performance.now() - pickedAt < 250) return;
  picking = select;
  picker.replaceChildren(
    ...[...select.options].map((o) => {
      const b = document.createElement("button");
      b.type = "button";
      b.setAttribute("role", "option");
      b.setAttribute("aria-selected", String(o.selected));
      b.innerHTML = '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg><span dir="auto"></span>';
      b.lastChild.textContent = o.textContent;
      b.onclick = () => {
        picker.hidePopover();
        if (select.value === o.value) return;
        select.value = o.value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
      };
      return b;
    }),
  );
  picker.setAttribute("aria-label", select.getAttribute("aria-label") || "");
  // Inside the sheet it belongs to, or that would close.
  (select.closest("[popover]") || body).append(picker);
  picker.showPopover();
  const at = select.getBoundingClientRect(),
    high = picker.offsetHeight,
    below = at.bottom + 4 + high <= innerHeight - 12;
  picker.style.left = Math.max(12, Math.min(innerWidth - 12, at.right + 6) - picker.offsetWidth) + "px";
  picker.style.top = (below ? at.bottom + 4 : Math.max(12, at.top - 4 - high)) + "px";
  picker.style.transformOrigin = below ? "calc(100% - 24px) 0" : "calc(100% - 24px) 100%";
  (picker.querySelector('[aria-selected="true"]') || picker.firstChild)?.focus({ focusVisible: false });
}
picker.addEventListener("beforetoggle", (e) => {
  if (e.newState === "open") return;
  pickedAt = performance.now();
  // One sheet over another does not give the keys back by itself.
  if (picker.contains(document.activeElement)) picking.focus();
});
picker.onkeydown = (e) => {
  const all = [...picker.children],
    i = all.indexOf(document.activeElement);
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
  if (e.key === "Tab") picker.hidePopover();
  if (to === undefined) return;
  e.preventDefault();
  all[Math.max(0, Math.min(all.length - 1, to))].focus({ focusVisible: true });
};
for (const select of document.querySelectorAll("select")) {
  select.addEventListener("mousedown", (e) => {
    e.preventDefault();
    select.focus({ focusVisible: false });
  });
  // On its words too, where Windows would open its own.
  (select.closest("label") || select).addEventListener("click", (e) => {
    if (picker.contains(e.target)) return;
    e.preventDefault();
    select.focus({ focusVisible: false });
    openPicker(select);
  });
  select.addEventListener("keydown", (e) => {
    if (![" ", "Enter", "ArrowDown", "ArrowUp", "F4"].includes(e.key)) return;
    e.preventDefault();
    openPicker(select);
  });
}
for (let i = 0; i < 3; i++) {
  const dot = document.createElement("button");
  dot.dataset.hue = i;
  dot.title = "Accent color " + (i + 1);
  dot.style.setProperty("--dot", "var(--hue" + i + ")");
  dot.onclick = () => {
    prefs.hue = hue = i;
    changeSurface();
  };
  $("hues").append(dot);
}
for (const b of $("themes").children)
  b.onclick = () => {
    prefs.mode = mode = b.dataset.mode;
    changeSurface();
  };
$("still").onchange = () => $("motion").click();
// What can also be changed in the toolbar.
function showLook() {
  for (const b of $("themes").children) b.setAttribute("aria-pressed", String(b.dataset.mode === mode));
  for (const b of $("hues").children) b.setAttribute("aria-pressed", String(+b.dataset.hue === hue));
  $("still").checked = calm;
}
showLook();
for (const [action, key] of Object.entries({
  "Play or pause": "Space / K",
  "Previous / next": "P / N",
  "Seek 5 seconds": "← / →",
  Volume: "↓ / ↑",
  Mute: "M",
  Lyrics: "L",
  "Shuffle / repeat": "S / R",
  "Queue / search": "Q / Ctrl+F",
  "Add files": "Ctrl+O",
  "Select folder": "Ctrl+Shift+O",
  Settings: "Ctrl+,",
  "Full screen video": "F",
  "Song menu": "Right click / Shift+F10",
  Shortcuts: "?",
})) {
  const row = document.createElement("div");
  row.className = "line";
  row.innerHTML = action + "<kbd>" + key + "</kbd>";
  $("keys").append(row);
}
toolbar(false);
choices();

function transport(cmd) {
  if (!current) return;
  if (cmd.startsWith("seek:")) media.currentTime = Number(cmd.slice(5));
  else if (cmd === "play") start();
  else if (cmd === "pause") media.pause();
  else if (cmd === "stop") {
    media.pause();
    media.currentTime = 0;
  } else if (cmd === "next" || cmd === "prev") $(cmd).click();
}
$("now").onclick = () => $("play").click();
let lastSession = 0,
  sessionActive = false;
// Windows can select the embedded browser session as well as the native
// session. Set both titles before assigning media.src, even for paused tracks.
const browserSession = navigator.mediaSession;
function setTrackMetadata(item) {
  const [title, byline] = item ? parts(item) : ["", ""];
  const artist = item?.artist ? byline : "";
  document.title = item ? title : "Rusty Music";
  send("caption:" + title + (artist ? " \u2014 " + artist : ""));
  if (!browserSession || typeof MediaMetadata === "undefined") return;
  browserSession.metadata = item ? new MediaMetadata({
    title, artist,
    artwork: [{src: "/toolbar.png", sizes: "96x96", type: "image/png"}]
  }) : null;
  if (!item) browserSession.playbackState = "none";
}
if (browserSession) {
  for (const [action,command] of Object.entries({play:"play",pause:"pause",stop:"stop",nexttrack:"next",previoustrack:"prev",seekto:"seek"})) {
    try {
      browserSession.setActionHandler(action, details=>transport(command==="seek"?"seek:"+details.seekTime:command));
    } catch (e) {
      if (e.name!=="NotSupportedError") throw e;
    }
  }
}
function publish() {
  deskState();
  const playing = !media.paused && !media.ended && !media.error;
  if(browserSession) browserSession.playbackState = !current||media.error ? "none" : playing ? "playing" : "paused";
  $("now").hidden = !current || !settings.now;
  if (!current || media.error) {
    if (sessionActive) send("session:null");
    sessionActive = false;
    return;
  }
  const [title, artist] = parts(current);
  const caption = title;
  if ($("caption").textContent !== caption) {
    $("caption").textContent = caption;
    animateIn($("caption"), { translate: "0 6px", opacity: 0 });
  }
  const action = playing ? "pause" : "play";
  $("now").title = (playing ? "Pause · " : "Play · ") + current.name;
  if ($("mini").dataset.action !== action) {
    $("mini").dataset.action = action;
    $("mini").innerHTML = icon(action);
    animateIn($("mini"), { scale: 0.96, opacity: 0 });
  }
  lastSession = performance.now();
  if (playing) sessionActive = true;
  if (!sessionActive || !Number.isFinite(media.duration)) return;
  send(
    "session:" +
      JSON.stringify({
        id: current.id,
        title,
        artist: current.artist,
        playing,
        video: current.video,
        duration: media.duration,
        position: media.currentTime,
        speed: media.playbackRate,
      }),
  );
}
for (const event of ["loadedmetadata", "playing", "pause", "seeked", "ratechange", "ended", "error"])
  media.addEventListener(event, publish);
// What could come next. A song counts after half a minute, or half of it.
const mayCount = () => prefs.suggest !== "false" && !smoke;
let counting = null;
function suggest() {
  if (current && mayCount()) send("suggest:" + current.id);
}
media.addEventListener("playing", () => {
  if (counting?.id === current?.id && !(media.currentTime < 1)) return;
  counting = { id: current?.id, at: media.currentTime, time: 0, done: false };
  suggest();
});
media.addEventListener("timeupdate", () => {
  if (!counting || (counting.done && counting.sung) || media.paused || counting.id !== current?.id) return;
  const step = media.currentTime - counting.at;
  counting.at = media.currentTime;
  // Jumps are not listening.
  if (step > 0 && step < 2) counting.time += step;
  if (!counting.kept && counting.time > 8) {
    counting.kept = true;
    keepRecord();
  }
  // Its words, but not for songs that are only skipped.
  if (!counting.sung && counting.time > 1.2 && media.duration > 30) {
    counting.sung = true;
    if (!smoke && media.duration < 900 && !current.video && !alone(current)) {
      if (prefs.lyrics !== "false") send("lyrics:" + current.id + ":" + media.duration.toFixed(1));
      else askWhisper();
    }
  }
  if (counting.done || counting.time < Math.min(30, media.duration / 2)) return;
  counting.done = true;
  if (mayCount()) send("heard:" + current.id);
});
$("suggest").checked = prefs.suggest !== "false";
$("suggest").onchange = () => {
  prefs.suggest = $("suggest").checked;
  if (mayCount()) suggest();
  else {
    suggested(null, []);
    send("suggest:off");
  }
};
$("lyrics").checked = prefs.lyrics !== "false";
$("lyrics").onchange = () => {
  prefs.lyrics = $("lyrics").checked;
  if (counting) counting.sung = false;
  if (!$("lyrics").checked) clearLyrics();
};
// Where the song is, for the next time the player is opened.
let placedAt = 0;
function keepPlace() {
  if (!current || current.id === lastPlace?.id) return;
  placedAt = performance.now();
  send("place:" + current.id + ":" + media.currentTime.toFixed(1));
}
for (const event of ["playing", "pause", "seeked"]) media.addEventListener(event, keepPlace);
media.addEventListener("timeupdate", () => {
  if (!media.paused && performance.now() - placedAt > 5000) keepPlace();
});
media.addEventListener("timeupdate", () => {
  if (!media.paused && performance.now() - lastSession > 4000) publish();
});

window.onkeydown = (e) => {
  if ($("alert").open) return;
  if (e.altKey || e.metaKey || document.querySelector(":popover-open")) return;
  const key = e.key.toLowerCase();
  if (e.ctrlKey) {
    if (key === "o") $(e.shiftKey ? "folder" : "add").click();
    else if (key === ",") $("panel").showPopover();
    else if (key === "f") {
      queue(true);
      $("search").focus();
    } else return;
  } else if (e.target.type === "search") {
    if (e.key !== "Escape") return;
    $("search").blur();
  } else if (key === " " && e.target.matches("button:focus-visible")) return;
  else if (key === "?") $("keys").showPopover();
  else if (key === "f" && current?.video) {
    if (document.fullscreenElement) document.exitFullscreen();
    else $("full").click();
  } else if (key.startsWith("arrow") && e.target.type !== "range") {
    if (key === "arrowup" || key === "arrowdown") {
      $("vol").value = media.volume * 100 + (key === "arrowup" ? 5 : -5);
      $("vol").oninput();
      notice("Volume " + $("vol").value + "%");
    } else if (current) media.currentTime += key === "arrowright" ? 5 : -5;
  } else {
    const id = {
      " ": "play",
      k: "play",
      n: "next",
      p: "prev",
      m: "mute",
      l: "singOpen",
      q: "queue",
      s: "shuffle",
      r: "repeat",
    }[key];
    if (!id) return;
    if (!e.repeat) $(id).click();
  }
  e.preventDefault();
};
// Delegate window movement to Windows after distinguishing a drag from a double click.
window.setMaximized = (maximized) => {
  body.classList.toggle("maximized", maximized);
  const button = $("maximize");
  button.title = maximized ? "Restore down" : "Maximize";
  button.setAttribute("aria-label", button.title);
  button.innerHTML =
    '<svg viewBox="0 0 24 24">' +
    (maximized
      ? '<rect x="4" y="8" width="12" height="12" rx="2"/><path d="M8 8V6q0-2 2-2h8q2 0 2 2v8q0 2-2 2h-2"/>'
      : '<rect x="5" y="5" width="14" height="14" rx="2.5"/>') +
    "</svg>";
};
window.setMaximized(false);
$("minimize").onclick = () => send("window:minimize");
$("maximize").onclick = () => send("window:maximize");
$("closeWindow").onclick = () => {
  if (sessionActive) keepPlace();
  // The first time it says where it has gone.
  const tell = prefs.stays !== "false" && !prefs.told;
  if (tell) prefs.told = "yes";
  send(tell ? "window:close:tell" : "window:close");
};
window.quit = () => {
  if (sessionActive) keepPlace();
  send("window:quit");
};
$("stays").checked = prefs.stays !== "false";
$("stays").onchange = () => {
  prefs.stays = $("stays").checked;
  send($("stays").checked ? "window:stays" : "window:goes");
};
if (prefs.stays === "false") send("window:goes");
const header = document.querySelector("header");
const draggable = (e) =>
  !e.target.closest("button, input, select, [popover], .edge") &&
  (header.contains(e.target) || e.target === body || e.target.matches("section,main"));
let origin;
document.addEventListener("mousedown", (e) => {
  origin = null;
  if (e.button !== 0 || !draggable(e) || document.fullscreenElement) return;
  origin = [e.screenX, e.screenY];
});
document.addEventListener("mousemove", (e) => {
  if (!(e.buttons & 1)) origin = null;
  if (!origin || Math.hypot(e.screenX - origin[0], e.screenY - origin[1]) < 4) return;
  origin = null;
  send("window:drag");
});
document.addEventListener("mouseup", () => (origin = null));
document.addEventListener("dblclick", (e) => {
  if (draggable(e) && !document.fullscreenElement) send("window:maximize");
});
for (const dir of ["n", "ne", "e", "se", "s", "sw", "w", "nw"]) {
  const edge = document.createElement("div");
  edge.className = "edge " + dir;
  edge.style.cursor = dir + "-resize";
  edge.onmousedown = (e) => {
    if (e.button === 0) {
      e.preventDefault();
      send("resize:" + dir);
    }
  };
  body.append(edge);
}
// The player without a page starts with the same settings.
const tellPrefs = () => !smoke && send("prefs:" + JSON.stringify(prefs));
addEventListener("blur", tellPrefs);
tellPrefs();
send("ready");
