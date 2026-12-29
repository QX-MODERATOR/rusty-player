//! How long each song was heard on each day. It stays on this PC, for a look back at the year.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    /// The names of the songs, which may be gone by then.
    names: BTreeMap<String, String>,
    days: BTreeMap<String, BTreeMap<String, u32>>,
}
/// By the clock of this PC.
pub fn today() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
impl Diary {
    pub fn load(file: &Path) -> Diary {
        fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn heard(&mut self, day: &str, id: &str, name: &str, seconds: u32) {
        if seconds > 0 {
            *self.days.entry(day.into()).or_default().entry(id.into()).or_default() += seconds;
            self.names.insert(id.into(), name.into());
        }
    }
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let part = file.with_extension("part");
        fs::write(&part, serde_json::to_vec(self)?)?;
        fs::rename(part, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_day_adds_up() {
        let file = std::env::temp_dir().join(format!("rusty-diary-{}.json", std::process::id()));
        let mut d = Diary::load(&file);
        d.heard("2027-01-01", "a", "A - B", 40);
        d.heard("2027-01-01", "a", "A - C", 20);
        d.heard("2027-01-02", "b", "D", 0);
        d.save(&file).unwrap();
        let d = Diary::load(&file);
        assert_eq!((d.days["2027-01-01"]["a"], d.days.len(), &d.names["a"][..]), (60, 1, "A - C"));
        fs::remove_file(file).unwrap();
        assert!(today().len() == 10 && today().starts_with("20"));
    }
}
