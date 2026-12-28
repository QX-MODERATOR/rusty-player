// The words of the song that is on, word by word, in the place of its waveform or its cover.
let sung = null,
  leafed = -Infinity;
// A line comes a moment early, as one reads before one sings.
const early = 0.3;
// Whether they say that all of them have to come sooner, and by how many seconds.
const sooner = (text) => [...text.matchAll(/^\s*\[offset:\s*([+-]?\d+)\s*\]/gm)].reduce((n, [, by]) => n + by / 1000, 0);
function readLines(text) {
  const lines = [];
  for (const row of text.split(/\r?\n/)) {
    const text = row.replace(/\[[^\]]*\]/g, ""),
      words = text.replace(/<[\d:.]+>/g, " ").replace(/\s+/g, " ").trim();
    for (const [, min, sec] of row.matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)) lines.push({ at: min * 60 + +sec, words, text });
  }
  const early = sooner(text);
  for (const l of lines) l.at = Math.max(0, l.at - early);
  lines.sort((a, b) => a.at - b.at);
  // Some songs are sung slowly, and their words must not run ahead.
  const next = (l, i) => lines[i + 1]?.at ?? l.at + 6,
    paces = lines.map((l, i) => l.words && ((next(l, i) - l.at) * 0.92) / sizeOf(l.words)).filter(Boolean).sort((a, b) => a - b),
    pace = Math.min(0.6, Math.max(0.13, 1.15 * (paces[paces.length >> 1] || 0)));
  // Something to wait with, when the singing begins late.
  if (lines[0]?.at > 4) lines.unshift({ at: 0, words: "", text: "" });
  lines.forEach((l, i) => (l.parts = timeWords(l, next(l, i), pace, early)));
  return lines;
}
// When each word begins and ends. Some lyrics say so; for the others the time of the line is shared out,
// more of it for long words.
const sizeOf = (words) => words.split(" ").reduce((n, w) => n + w.replace(/[^\p{L}\p{N}]/gu, "").length + 1.5, 0);
function timeWords(line, next, pace, early) {
  // Five bars dance through a pause and count it down.
  if (!line.words) return [0, 1, 2, 3, 4].map((i) => ({ word: "", from: line.at + ((next - line.at) * i) / 5, to: line.at + ((next - line.at) * (i + 1)) / 5 }));
  const told = [...line.text.matchAll(/<(\d+):(\d+(?:\.\d+)?)>([^<]*)/g)].map(([, m, s, w]) => ({ from: m * 60 + +s - early, word: w.trim() }));
  if (told.some((t) => t.word) && told.every((t) => t.from >= line.at - 0.5 && t.from <= next + 0.5))
    return told.map((t, i) => ({ ...t, to: told[i + 1]?.from ?? next })).filter((t) => t.word);
  const words = line.words.split(" ").filter(Boolean),
    all = sizeOf(line.words);
  // Nobody sings through the whole of a long pause.
  const time = Math.min((next - line.at) * 0.92, 0.5 + all * pace);
  let from = line.at;
  return words.map((word) => {
    const part = { word, from, to: from + (time * sizeOf(word)) / all };
    from = part.to;
    return part;
  });
}
// Words without times: nobody knows where the song is, so they are there to be read.
function plainLyrics(text) {
  swapped?.();
  sung = { lines: [], on: -1, plain: true };
  const note = document.createElement("small");
  note.textContent = "These lyrics have no times. Scroll to follow";
  $("sing").replaceChildren(
    note,
    ...text.split(/\r?\n/).map((l) => {
      const p = document.createElement("p");
      p.dir = "auto";
      p.textContent = l.trim();
      return p;
    }),
  );
  $("sing").scrollTop = 0;
  showSheet();
  deskLyrics();
}
// Whisper writes down what nobody has written before, if this edition has it. Only for files, and one at a time.
let writes = false,
  writing = false;
window.mayWrite = (value) => {
  writes = value;
  $("scribeCell").hidden = !value;
};
function askWhisper() {
  if (!writes || writing || prefs.scribe === "false" || !current || current.web || current.video || sung) return;
  writing = true;
  send("scribe:" + current.id);
}
function stopWhisper() {
  if (writing) send("scribe:stop");
  writing = false;
}
$("scribe").checked = prefs.scribe !== "false";
$("scribe").onchange = () => {
  prefs.scribe = $("scribe").checked;
  if (!$("scribe").checked) {
    stopWhisper();
    if (sung?.ai) clearLyrics();
  } else if (counting) counting.sung = false;
};
function clearLyrics() {
  stopWhisper();
  sung = null;
  showSheet();
  deskLyrics();
}
function lyricsCame(id, text, ai = false) {
  if (id !== current?.id || (ai ? !writing || prefs.scribe === "false" : prefs.lyrics === "false")) return;
  if (!text) return askWhisper();
  // More lines of the same: whoever reads ahead stays where they are.
  const reads = ai && sung?.ai ? { leafed, top: $("sing").scrollTop } : null;
  const lines = readLines(text);
  if (!lines.length && text.trim()) return plainLyrics(text);
  if (!lines.some((l) => l.words)) return;
  swapped?.();
  sung = { lines, on: -1, ai, late: -sooner(text) };
  $("sing").replaceChildren(
    ...lines.map((l) => {
      const b = document.createElement("button");
      b.dir = "auto";
      if (!l.words) {
        b.className = "rest";
        b.setAttribute("aria-label", "Music");
      }
      l.parts.forEach((p, i) => {
        p.box = document.createElement("span");
        p.box.textContent = p.word;
        b.append(i && l.words ? " " : "", p.box);
      });
      b.onclick = () => {
        leafed = -Infinity;
        media.currentTime = l.at;
        keepSinging();
      };
      return b;
    }),
  );
  showSheet();
  deskLyrics();
  if (reads && performance.now() - reads.leafed < 4000) {
    leafed = reads.leafed;
    $("sing").scrollTop = reads.top;
  }
}
function showSheet() {
  // Open whenever there are lyrics, until somebody closes it.
  const open = !!sung && prefs.singing !== "false",
    opens = open && $("sing").hidden;
  if (sung && $("singOpen").hidden) {
    $("singOpen").hidden = false;
    animateIn($("singOpen"), { opacity: 0, scale: 0.6 });
  } else $("singOpen").hidden = !sung;
  pressed("singOpen", open);
  // Whisper heard them in this very file.
  $("late").hidden = !open || sung.plain || sung.ai;
  $("late").children[1].textContent = (sung?.late > 0 ? "+" : "") + (sung?.late || 0).toFixed(1) + " s";
  $("singOpen").textContent = sung?.ai ? "AI lyrics" : "Lyrics";
  $("singOpen").title = sung?.ai ? "Written by AI on this PC. There may be mistakes (L)" : "Show the lyrics (L)";
  $("sing").classList.toggle("plain", !!sung?.plain);
  swap(open);
  if (!open || sung.plain) return;
  leafed = -Infinity;
  sung.on = -1;
  singAlong(true);
  keepSinging();
  if (opens && !calm) glide($("sing"), sung.on, 70);
}
// The lyrics and the waveform melt into each other: the one that leaves stays above until it is gone.
let swapped = null;
function swap(open) {
  swapped?.();
  const sing = $("sing"),
    [out, into] = open ? [$("scope"), sing] : [sing, $("scope")];
  const empty = () => sung || sing.replaceChildren();
  if (open !== sing.hidden) return empty();
  const place = { left: out.offsetLeft, top: out.offsetTop, width: out.offsetWidth, height: out.offsetHeight };
  sing.hidden = !open;
  body.toggleAttribute("data-sing", open);
  if (calm || !seen || document.hidden || !place.height) return empty();
  out.classList.add("leaving");
  for (const k in place) out.style[k] = place[k] + "px";
  const easing = "cubic-bezier(.22,1,.36,1)",
    away = out.animate({ opacity: [1, 0], scale: [1, 0.96], filter: ["blur(0)", "blur(10px)"] }, { duration: 420, easing, fill: "forwards" });
  into.animate({ opacity: [0, 1], scale: [1.04, 1], filter: ["blur(10px)", "blur(0)"] }, { duration: 620, easing });
  swapped = () => {
    swapped = null;
    away.cancel();
    out.classList.remove("leaving");
    for (const k in place) out.style[k] = "";
    empty();
  };
  away.onfinish = () => swapped?.();
}
// How much of every word of the line was sung.
function singWords() {
  const now = media.currentTime;
  for (const p of sung?.lines[sung.on]?.parts || []) {
    const part = Math.max(0, Math.min(1, (now - p.from) / Math.max(0.05, p.to - p.from))),
      fill = calm ? (part > 0 ? 100 : 0) : Math.round(part * 100);
    if (p.fill === fill) continue;
    p.fill = fill;
    p.box.style.setProperty("--sung", fill + "%");
    p.box.classList.toggle("now", fill > 0 && fill < 100);
  }
}
let singer = 0;
function keepSinging() {
  clearTimeout(singer);
  singer = 0;
  if (!sung || sung.plain || $("sing").hidden) return;
  singAlong();
  singWords();
  const on = !media.paused && seen && !document.hidden;
  const line = sung.lines[sung.on];
  if (line && !line.words)
    // The newest sound is in the middle.
    line.parts.forEach((p, i) => (p.box.style.scale = on && !calm ? "1 " + Math.min(1, 0.16 + 1.1 * Math.sqrt(envelope[239 - Math.abs(i - 2) * 3])).toFixed(2) : ""));
  // The button glows with the sound.
  $("singOpen").style.setProperty("--beat", on && !calm ? Math.min(1, 1.2 * Math.sqrt(envelope[239])).toFixed(2) : 0.25);
  if (on) singer = setTimeout(keepSinging, pause);
}
function singAlong(atOnce = false) {
  if (!sung || sung.plain || $("sing").hidden) return;
  const on = sung.lines.findLastIndex((l) => l.at <= media.currentTime + early);
  if (on === sung.on) return;
  const box = $("sing");
  box.children[sung.on]?.removeAttribute("aria-current");
  for (const p of sung.lines[sung.on]?.parts || []) {
    p.box.classList.remove("now");
    p.box.style.scale = "";
  }
  sung.on = on;
  const line = box.children[on];
  line?.setAttribute("aria-current", "true");
  // Not while somebody reads ahead.
  if (performance.now() - leafed < 4000) return;
  const top = line ? line.offsetTop - (box.clientHeight - line.offsetHeight) / 2 : 0;
  const before = box.scrollTop;
  box.scrollTo({ top, behavior: "instant" });
  if (!atOnce && !calm) glide(box, on, box.scrollTop - before);
}
// The lines move up one after another, as if each pulled the next.
function glide(box, on, way) {
  if (Math.abs(way) < 1) return;
  // After a leap to another part of the song they only come a short way.
  way = Math.max(-90, Math.min(90, way));
  for (let i = Math.max(0, on - 5); i < Math.min(box.children.length, on + 8); i++)
    box.children[i].animate({ translate: ["0 " + way + "px", "0 0"] }, { duration: 620, delay: Math.max(0, i - on + 1) * 45, easing: "cubic-bezier(.22,1,.36,1)", fill: "backwards" });
}
$("singOpen").onclick = () => {
  prefs.singing = $("sing").hidden;
  showSheet();
};
// They were timed for another recording: half a second sooner or later, and it stays so for this song.
function moveLyrics(by) {
  if (!current || $("late").hidden || !media.duration) return;
  send("late:" + by + ":" + current.id + ":" + media.duration);
}
$("late").firstChild.onclick = () => moveLyrics(-500);
$("late").lastChild.onclick = () => moveLyrics(500);
for (const event of ["wheel", "pointerdown"]) $("sing").addEventListener(event, () => (leafed = performance.now()), { passive: true });
for (const event of ["timeupdate", "seeked", "playing", "pause"]) media.addEventListener(event, () => singer || keepSinging());

// Three songs of the queue that could come next, and why.
const because = {
  after: () => "Often next",
  artist: () => "Same artist",
  forgotten: (weeks) => weeks + " weeks ago",
  new: () => "Never played",
  queue: () => "In your queue",
};
function suggested(id, songs) {
  if (id !== null && (id !== current?.id || !mayCount())) return;
  const all = songs.map(([n, why]) => [tracks.find((t) => t.id === n), why]).filter(([t]) => t);
  // Either a word or { forgotten: weeks }.
  const say = (why) => (typeof why === "string" ? [why] : Object.entries(why)[0]);
  deskNext(all.map(([item, why]) => [item, because[say(why)[0]](say(why)[1])]));
  $("ideas").hidden = !all.length;
  $("ideas").lastElementChild.replaceChildren(
    ...all.map(([item, why]) => {
      const b = document.createElement("button"),
        [kind, weeks] = say(why),
        [title, artist] = parts(item);
      b.innerHTML = '<span class="thumb"></span><b dir="auto"></b><small></small>';
      b.title = (artist === "Local file" ? "" : artist + " - ") + title;
      b.children[1].textContent = title;
      b.children[2].textContent = because[kind](weeks);
      b.onclick = () => select(item, true);
      setPicture(b.firstChild, coverOf(item));
      return b;
    }),
  );
  if (all.length) animateIn($("ideas"), { opacity: 0, translate: "0 8px" });
}
