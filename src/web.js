// Songs at YouTube play in the player it offers for other pages. It is there for the sound and is not seen;
// the cover stands in its place. A song at Spotify plays from there too, whole,
// where Spotify itself would give half a minute. To everything else here it looks like the media element:
// its time, its state and its events are those of the video.
let web = null;
const home = "https://www.youtube-nocookie.com";
const tellWeb = (m) => web.frame?.contentWindow?.postMessage(JSON.stringify({ ...m, id: "rusty", channel: "widget" }), home);
const tube = (func, ...args) => tellWeb({ event: "command", func, args });
const webDo = {
  play() {
    // Going to a place would start a video that has not begun, so it waits until now.
    if (web.from) tube("seekTo", web.from, true);
    tube("playVideo");
  },
  pause: () => tube("pauseVideo"),
  volume() {
    tube("setVolume", Math.round(media.volume * faded() * 100));
    tube(media.muted ? "mute" : "unMute");
  },
  rate: () => tube("setPlaybackRate", media.playbackRate),
};
function hearTube(m) {
  if (m.event === "onError" && !web.other && tracks.find((t) => t.id === web.song)?.ext === "youtube") return otherVideo();
  if (m.event === "onError") return webFailed([101, 150, 153].includes(m.info) ? "YouTube does not allow this one in other apps" : "This video is not available");
  const i = m.info;
  if (!i || typeof i !== "object") return;
  if (i.duration > 0) webLength(i.duration);
  if (Number.isFinite(i.currentTime) && !web.from) webTime(i.currentTime);
  if (i.playerState !== undefined) webState({ 0: "ended", 1: "playing", 2: "paused" }[i.playerState]);
}
const fire = (...names) => names.forEach((n) => media.dispatchEvent(new Event(n)));

const webIs = {
  currentTime: {
    get: () => Math.min(web.duration || Infinity, web.time + (web.paused ? 0 : ((performance.now() - web.at) / 1000) * media.playbackRate)),
    set(t) {
      webTime(Math.max(0, t));
      if (web.begun) tube("seekTo", web.time, true);
      else web.from = web.time;
      fire("seeked", "timeupdate");
    },
  },
  duration: { get: () => web.duration || NaN },
  paused: { get: () => web.paused },
  ended: { get: () => web.ended },
  error: { get: () => null },
};
for (const name of ["currentTime", "duration", "paused", "ended", "error"]) {
  const own = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, name);
  Object.defineProperty(media, name, {
    get: () => (web ? webIs[name].get() : own.get.call(media)),
    set: (v) => (web ? webIs[name].set?.(v) : own.set?.call(media, v)),
  });
}
for (const name of ["play", "pause"]) {
  const own = HTMLMediaElement.prototype[name];
  media[name] = () => {
    if (!web) return own.call(media);
    web.wanted = name === "play";
    if (web.ready) webDo[name]();
    return Promise.resolve();
  };
}
media.addEventListener("volumechange", () => web?.ready && webDo.volume());
media.addEventListener("ratechange", () => web?.ready && webDo.rate());

function webReady() {
  if (web.ready) return;
  web.ready = true;
  webDo.volume();
  webDo.rate();
  if (web.wanted) webDo.play();
}
function webLength(d) {
  if (Math.abs(d - web.duration) < 0.5) return;
  const first = !web.duration;
  web.duration = d;
  fire("durationchange");
  if (first) fire("loadedmetadata");
}
function webTime(t) {
  web.time = t;
  web.at = performance.now();
}
function webState(state) {
  if (!state || state === web.state) return;
  webTime(webIs.currentTime.get());
  web.state = state;
  web.paused = state !== "playing";
  web.ended = state === "ended";
  if (state === "playing") {
    web.begun = true;
    web.from = 0;
    webFailures = 0;
    fire("play", "playing");
  } else {
    fire("pause");
    if (web.ended) {
      web.begun = false;
      fire("ended");
    }
  }
}
// The next one, but not for ever.
let webFailures = 0;
function webFailed(why) {
  const wanted = web.wanted;
  web.wanted = false;
  notice(why + " · Right-click to open it in the browser");
  if (wanted && ++webFailures < 4 && tracks.length > 1) setTimeout((w) => web === w && step(1), 2200, web);
}
window.addEventListener("message", (e) => {
  if (!web || !web.frame || e.source !== web.frame.contentWindow || e.origin !== home) return;
  let m = e.data;
  try {
    if (typeof m === "string") m = JSON.parse(m);
  } catch {
    return;
  }
  if (!m || typeof m !== "object") return;
  webReady();
  hearTube(m);
});
// A file, or the player of a site, for the song that is selected.
function load(item, on) {
  closeWeb();
  fadeSong();
  if (!item.web) {
    media.src = "/track/" + item.id;
    return;
  }
  media.removeAttribute("src");
  media.load();
  web = { song: item.id, frame: null, time: 0, at: 0, duration: 0, paused: true, ended: false, ready: false, wanted: on, from: 0 };
  $("stage").hidden = false;
  body.dataset.web = "";
  webArt(item);
  if (item.ext === "youtube") return showVideo(videos()[item.web] || item.web);
  const known = videos()[item.web];
  if (known) showVideo(known);
  else ask("whole", item);
}
function webArt(item) {
  $("stage").style.setProperty("--art", "url(" + coverOf(item) + ")");
  $("stageCover").src = coverOf(item);
}
// Which video has the song of a number at Spotify.
const videos = () => JSON.parse(prefs.videos || "{}");
function wholeSong(id, video) {
  const item = tracks.find((t) => t.id === id);
  if (video && video === item?.web) return web?.song === id && !web.frame && webFailed("YouTube does not allow this one in other apps");
  if (item && video) prefs.videos = JSON.stringify({ ...videos(), [item.web]: video });
  if (web?.song !== id || web.frame) return;
  if (video) showVideo(video);
  else webFailed("YouTube does not have this song");
}
function showVideo(id) {
  const frame = (web.frame = document.createElement("iframe"));
  frame.allow = "autoplay; encrypted-media";
  frame.referrerPolicy = "strict-origin-when-cross-origin";
  frame.title = "Sound";
  frame.tabIndex = -1;
  frame.inert = true;
  frame.src = home + "/embed/" + id + "?enablejsapi=1&playsinline=1&rel=0&controls=0&disablekb=1&fs=0&iv_load_policy=3&origin=" + encodeURIComponent(location.origin);
  $("stage").append(frame);
  // It answers when it is there.
  web.timer = setInterval(() => {
    if (!web.ready) tellWeb({ event: "listening" });
    else if (!web.paused) fire("timeupdate");
  }, 250);
}
// Some may only be watched at YouTube. Mostly there is another one with the same song.
function otherVideo() {
  clearInterval(web.timer);
  web.frame.remove();
  Object.assign(web, { frame: null, ready: false, begun: false, other: true });
  ask("whole", tracks.find((t) => t.id === web.song));
}
function closeWeb() {
  if (!web) return;
  clearInterval(web.timer);
  if (blending && web.frame) webTail(web);
  else web.frame?.remove();
  web = null;
  $("stage").hidden = true;
  delete body.dataset.web;
}
// A link that is pasted anywhere is played.
document.addEventListener("paste", (e) => {
  if (e.target.closest?.("input")) return;
  followLink(e.clipboardData.getData("text"));
});
function followLink(text) {
  const link = text.trim();
  if (!/^https:\/\/([a-z]+\.)?(youtube\.com|youtu\.be|spotify\.com)\/\S+$/.test(link)) return false;
  notice("Following the link…");
  send("link:" + link);
  return true;
}
