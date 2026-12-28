//! New versions. GitHub is asked whether there is one; the page says when it is fetched, put in place and started.
//! What arrives has to be what was published, and has to start, before anything is replaced.
use crate::online;
use serde_json::Value;
use std::{
    error::Error,
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::CloseHandle,
    Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE},
    System::Threading::{OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE},
};

/// The player without a page does not become one with a page.
pub const OTHER: &str = "The new version is the player of before";
const REPO: &str = "QX-MODERATOR/rusty-player";
const FILE: &str = "rusty-music.exe";
/// Nothing this program has a reason to be bigger than.
const LARGEST: u64 = 64 << 20;

type Version = [u32; 3];
fn version(s: &str) -> Option<Version> {
    let parts: Vec<u32> = s.trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// What is new, a line for each thing.
    pub notes: Vec<String>,
    url: String,
    size: u64,
    /// SHA-256 in small hexadecimal letters.
    sum: String,
}
/// The newest release, if it is newer than this program and everything needed to check it is there.
fn read(json: &[u8], own: &str) -> Option<Release> {
    let v: Value = serde_json::from_slice(json).ok()?;
    if v["draft"] == true || v["prerelease"] == true {
        return None;
    }
    let tag = v["tag_name"].as_str()?;
    if version(tag)? <= version(own)? {
        return None;
    }
    let file = v["assets"].as_array()?.iter().find(|a| a["name"] == FILE)?;
    let r = Release {
        version: tag.trim_start_matches('v').into(),
        notes: notes(v["body"].as_str().unwrap_or("")),
        url: file["browser_download_url"].as_str()?.into(),
        size: file["size"].as_u64()?,
        sum: file["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase(),
    };
    let ours = r.url.starts_with(&format!("https://github.com/{REPO}/releases/download/"));
    (ours && r.sum.len() == 64 && (1..=LARGEST).contains(&r.size)).then_some(r)
}
/// The points between the title and the first heading below it, without the signs of Markdown.
fn notes(text: &str) -> Vec<String> {
    let new = text.lines().map(str::trim).skip_while(|l| l.starts_with("# ") || l.is_empty()).take_while(|l| !l.starts_with('#'));
    new.filter_map(|l| l.strip_prefix("- ")).map(|l| l.replace("**", "").replace(['*', '`'], "")).take(8).collect()
}
pub fn look() -> Result<Option<Release>, Box<dyn Error>> {
    let answer = online::fresh(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?;
    Ok(read(&answer, env!("CARGO_PKG_VERSION")))
}

pub fn sum(bytes: &[u8]) -> String {
    let mut hash = [0; 32];
    let ok = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) }.is_ok();
    hash.iter().filter(|_| ok).map(|b| format!("{b:02x}")).collect()
}
fn old(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}
/// Fetch it and put it in the place of this program, which only has to start it and end then.
/// `native`: it has to be a player without a page as well.
pub fn fetch(r: &Release, native: bool) -> Result<(), Box<dyn Error>> {
    let bytes = online::fresh(&r.url)?;
    replace(&std::env::current_exe()?, &bytes, r, native)
}
fn replace(exe: &Path, bytes: &[u8], r: &Release, native: bool) -> Result<(), Box<dyn Error>> {
    if bytes.len() as u64 != r.size || sum(bytes) != r.sum {
        return Err("What arrived is not what was published".into());
    }
    let new = exe.with_extension("new.exe");
    let swapped = (|| -> Result<(), Box<dyn Error>> {
        // Its folder may belong to administrators.
        fs::write(&new, bytes).map_err(|_| "Rusty Music may not change files in its folder")?;
        let answer = says(&new).unwrap_or_default();
        if answer.split(' ').next() != Some(&r.version) {
            return Err("The new version does not start on this PC".into());
        }
        if native && !answer.ends_with(" native") {
            return Err(OTHER.into());
        }
        let _ = fs::remove_file(old(exe));
        // Windows lets a program that is running be renamed, but not overwritten.
        fs::rename(exe, old(exe))?;
        fs::rename(&new, exe).inspect_err(|_| drop(fs::rename(old(exe), exe)))?;
        Ok(())
    })();
    if swapped.is_err() {
        let _ = fs::remove_file(&new);
    }
    swapped
}
/// What a program answers to `--version native`, if it does so soon. Those with a page say only the number.
fn says(exe: &Path) -> Option<String> {
    let mut p = Command::new(exe).args(["--version", "native"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    // Whoever looks for viruses wants to see a new program first.
    let until = Instant::now() + Duration::from_secs(20);
    while p.try_wait().ok()?.is_none() {
        if Instant::now() > until {
            let _ = p.kill();
            let _ = p.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(String::from_utf8_lossy(&p.wait_with_output().ok()?.stdout).trim().to_owned())
}
/// Start what is in the place of this program now. It waits until this one has ended.
/// `small`, `behind`, `away`: how the window of this one is, for the next.
pub fn restart(small: bool, behind: bool, away: bool) -> io::Result<()> {
    let mut next = Command::new(std::env::current_exe().map(|e| if e.exists() { e } else { back(&e) })?);
    // The same player again, however it was opened.
    next.args((std::env::args_os().nth(1).as_deref() == Some("--native".as_ref())).then_some("--native"));
    next.args(["--updated", &std::process::id().to_string()]);
    next.args(small.then_some("small")).args(behind.then_some("behind")).args(away.then_some("away")).spawn().map(drop)
}
/// `music.old.exe` is `music.exe` again: Windows may tell a renamed program its new name.
fn back(exe: &Path) -> PathBuf {
    exe.with_extension("").with_extension("exe")
}
/// If this one was started by the version before it, wait until that has ended. How its window was: small, behind
/// others, away.
pub fn follows(args: &mut Vec<PathBuf>) -> (bool, bool, bool) {
    if args.first().is_none_or(|a| a.as_os_str() != "--updated") {
        return (false, false, false);
    }
    let all = std::mem::take(args);
    if let Some(pid) = all.get(1).and_then(|p| p.to_str()?.parse().ok()) {
        follow(pid);
    }
    let was = |how: &str| all.iter().any(|a| a.as_os_str() == how);
    (was("small"), was("behind"), was("away"))
}
fn follow(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 15_000);
            let _ = CloseHandle(p);
        }
    }
}
/// Remove its file, once nobody needs it any more.
pub fn clean() {
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        for _ in 0..20 {
            if !old(&exe).exists() || fs::remove_file(old(&exe)).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn answer(tag: &str, url: &str) -> Vec<u8> {
        serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"body":"# Rusty Music\n\nNew: **this.**\n\n- One *thing*\n- Another\n\n### Highlights\n\n- Old",
            "assets":[{"name":FILE,"size":9,"digest":format!("sha256:{}", "a".repeat(64)),"browser_download_url":url}]})
        .to_string()
        .into_bytes()
    }
    const URL: &str = "https://github.com/QX-MODERATOR/rusty-player/releases/download/v0.10.0/rusty-music.exe";
    #[test]
    fn only_a_newer_one_from_the_right_place() {
        let r = read(&answer("v0.10.0", URL), "0.9.1").unwrap();
        assert_eq!((r.version.as_str(), r.notes), ("0.10.0", vec!["One thing".to_owned(), "Another".to_owned()]));
        assert_eq!(read(&answer("v0.10.0", URL), "0.10.0"), None);
        assert_eq!(read(&answer("v0.2.0", URL), "0.10.0"), None);
        assert_eq!(read(&answer("v0.10.0", "https://example.com/rusty-music.exe"), "0.9.1"), None);
        assert_eq!(read(b"{\"message\":\"Not Found\"}", "0.9.1"), None);
    }
    #[test]
    fn the_next_one_is_like_the_last() {
        let mut args: Vec<PathBuf> = ["--updated", "0", "behind", "away"].map(PathBuf::from).to_vec();
        assert_eq!(follows(&mut args), (false, true, true));
        assert!(args.is_empty());
        let mut args = vec![PathBuf::from("away.mp3")];
        assert_eq!(follows(&mut args), (false, false, false));
        assert_eq!(args.len(), 1);
    }
    #[test]
    fn a_wrong_file_changes_nothing() {
        assert_eq!(sum(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let dir = std::env::temp_dir().join(format!("rusty-update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Rusty Music 1.0.exe");
        fs::write(&exe, "the old one").unwrap();
        let mut r = read(&answer("v0.10.0", URL), "0.9.1").unwrap();
        assert!(replace(&exe, b"something", &r, true).is_err(), "not what was published");
        r.sum = sum(b"something");
        assert!(replace(&exe, b"something", &r, true).is_err(), "not a program");
        assert_eq!(fs::read_to_string(&exe).unwrap(), "the old one");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(back(&old(&exe)), exe);
        fs::remove_dir_all(dir).unwrap();
    }
}
