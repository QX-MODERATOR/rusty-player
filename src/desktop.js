// The record on the desktop is a page of its own. It is told what is on, and says what somebody did with it.
const deskLine = new BroadcastChannel("desk");
// Songs change before this is reached for the first time.
var deskOpen, deskIdeas;
let deskSeen = true,
  deskFrame = 0,
  deskLooks = "";
const mayDesk = () => prefs.desk !== "false" && !smoke;
const forDesk = (item) => ({ id: item.id, title: parts(item)[0], artist: item.artist, cover: coverOf(item) });
function tellDesk(what, value) {
  if (deskOpen) deskLine.postMessage({ to: "desk", what, value });
}
function deskState() {
  if (!deskOpen) return;
  tellDesk("song", current ? forDesk(current) : null);
  tellDesk("state", {
    playing: !!current && !media.paused && !media.ended,
    position: media.currentTime,
    duration: Number.isFinite(media.duration) ? media.duration : 0,
    rate: media.playbackRate,
    at: Date.now(),
  });
  if (!deskFrame) deskLevels();
}
function deskLyrics() {
   tellDesk("lyrics", sung ? sung.lines.map((l) => ({ at: l.at, words: l.words, parts: l.parts.map(({ word, from }) => ({ word, from })) })) : null);
}
function deskGrooves() {
  tellDesk("grooves", grooves);
}
function deskNext(songs) {
  deskIdeas = songs;
  if (deskOpen) tellDesk("next", songs.map(([item, why]) => ({ ...forDesk(item), why })));
}
function deskLook() {
  const look = { accent: getComputedStyle(body).getPropertyValue("--accent").trim(), calm };
  if (JSON.stringify(look) !== deskLooks) tellDesk("look", look);
  deskLooks = JSON.stringify(look);
}
// What was played, newest first; only songs that are still in the queue can be played again.
const deskCrate = () =>
  tellDesk(
    "crate",
    JSON.parse(prefs.crate || "[]")
      .map((name) => tracks.find((t) => t.name === name))
      .filter(Boolean)
      .map(forDesk),
  );
function keepRecord() {
  const all = JSON.parse(prefs.crate || "[]").filter((name) => name !== current.name);
  prefs.crate = JSON.stringify([current.name, ...all].slice(0, 40));
  deskCrate();
}
// Five parts of the spectrum, from the deep notes to the high ones: a sound of the web cannot be measured.
const deskBands = [1, 4, 12, 43, 129, 340];
function deskLevels() {
  deskFrame = 0;
  if (!deskOpen || !deskSeen || media.paused || calm || web || !frequencyTap) return;
  frequencyTap.getByteFrequencyData(spectrumBins);
  tellDesk(
    "levels",
    deskBands.slice(1).map((to, i) => {
      let sum = 0;
      for (let k = deskBands[i]; k < to; k++) sum += spectrumBins[k];
      return sum / (to - deskBands[i]) / 255;
    }),
  );
  deskFrame = setTimeout(deskLevels, pause);
}
const deskDoes = {
  // The page is there, perhaps for a second time: it knows nothing yet.
  hello() {
    deskOpen = true;
    deskSeen = true;
    deskLooks = "";
    deskLook();
    deskState();
    deskGrooves();
    deskLyrics();
    deskNext(deskIdeas || []);
    deskCrate();
  },
  seen(value) {
    deskSeen = value;
    if (!deskFrame) deskLevels();
  },
  play: start,
  pause: () => media.pause(),
  seek: (to) => (media.currentTime = to),
  prev: () => $("prev").click(),
  next: () => $("next").click(),
  song: playTrack,
};
deskLine.onmessage = ({ data }) => data.to === "player" && (current || data.what === "hello") && deskDoes[data.what]?.(data.value);
media.addEventListener("durationchange", deskState);
new MutationObserver(() => setTimeout(deskLook)).observe(body, { attributeFilter: ["data-hue", "data-mode", "class"] });
for (const [id, of] of [["desk", () => prefs.desk !== "false"], ["deskOver", () => prefs.deskOver === "true"], ["deskHands", () => prefs.deskHands !== "false"]]) {
  $(id).checked = of();
  $(id).onchange = () => {
    prefs[id] = $(id).checked;
    askDesk();
  };
}
function askDesk() {
  const over = $("deskOver").checked;
  // What only matters for what is switched on.
  $("deskOver").closest("label").hidden = !$("desk").checked;
  $("deskHands").closest("label").hidden = !$("desk").checked || !over;
  // Another page comes, and says so.
  deskOpen = false;
  if (!smoke) send("desk:" + (!mayDesk() ? "off" : !over ? "on" : $("deskHands").checked ? "on:over:hands" : "on:over"));
}
// The program says when somebody else has a record there.
window.deskTaken = (taken) => {
  $("deskNote").textContent = taken ? "Another program shows its record there, so this one waits." : deskNote;
  if (taken) deskOpen = false;
};
const deskNote = $("deskNote").textContent;
askDesk();
