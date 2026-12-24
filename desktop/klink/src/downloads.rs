//! Where received files go (ADR-069): the folder the user chose, or Downloads while there is none
//! or it cannot be written to, such as on a drive that is not plugged in.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::more::json;

/// Many files at once tell of the missing folder once.
const TELL_AGAIN: Duration = Duration::from_secs(60);

pub struct Downloads {
    usual: PathBuf,
    /// Holds the chosen folder's path.
    file: PathBuf,
    chosen: Option<PathBuf>,
    told: Option<Instant>,
}

impl Downloads {
    pub fn new(usual: PathBuf, config: &Path) -> Self {
        let file = config.join("downloads");
        let chosen = std::fs::read_to_string(&file).ok().map(|s| PathBuf::from(s.trim_end())).filter(|p| p.is_absolute());
        Downloads { usual, file, chosen, told: None }
    }

    /// `default`, or a folder's full path.
    pub fn choose(&mut self, what: &str) -> io::Result<()> {
        if what == "default" {
            self.chosen = None;
            return match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let folder = Path::new(what);
        if !folder.is_absolute() {
            return Err(io::Error::other("give the folder's full path"));
        }
        writable(folder)?;
        std::fs::write(&self.file, what)?;
        self.chosen = Some(folder.into());
        self.told = None;
        Ok(())
    }

    /// The folder for a file that arrives now, and the chosen one if it cannot be used and nobody was told yet.
    pub fn folder(&mut self) -> (PathBuf, Option<PathBuf>) {
        match &self.chosen {
            Some(c) if writable(c).is_ok() => (c.clone(), None),
            Some(c) => {
                let quiet = self.told.is_some_and(|t| t.elapsed() < TELL_AGAIN);
                self.told = Some(Instant::now());
                (self.usual.clone(), (!quiet).then(|| c.clone()))
            }
            None => (self.usual.clone(), None),
        }
    }

    /// `downloads "<folder>" default|chosen|missing`
    pub fn line(&self) -> String {
        let (folder, how) = match &self.chosen {
            None => (&self.usual, "default"),
            Some(c) => (c, if writable(c).is_ok() { "chosen" } else { "missing" }),
        };
        format!("downloads {} {how}", json(&folder.to_string_lossy()))
    }
}

/// Tried with a file, as permissions, read-only drives and Windows' protected folders all count.
/// A folder that is gone is not made again: its drive may only be unplugged.
fn writable(folder: &Path) -> io::Result<()> {
    let probe = folder.join(format!(".knit-{}", std::process::id()));
    std::fs::File::create(&probe)?;
    std::fs::remove_file(probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_gone_falls_back_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("klink-downloads-{}", std::process::id()));
        let (usual, usb) = (dir.join("Downloads"), dir.join("usb"));
        std::fs::create_dir_all(&usual).unwrap();
        std::fs::create_dir_all(&usb).unwrap();
        let mut d = Downloads::new(usual.clone(), &dir);
        assert_eq!(d.folder(), (usual.clone(), None));
        assert!(d.choose("somewhere").is_err() && d.choose(&dir.join("none").to_string_lossy()).is_err());

        d.choose(&usb.to_string_lossy()).unwrap();
        let mut d = Downloads::new(usual.clone(), &dir);
        assert_eq!(d.folder(), (usb.clone(), None), "kept over a restart");
        std::fs::remove_dir(&usb).unwrap();
        assert_eq!(d.folder(), (usual.clone(), Some(usb.clone())));
        assert_eq!(d.folder(), (usual.clone(), None), "told once");
        assert!(d.line().ends_with(" missing") && !usb.exists());
        std::fs::create_dir(&usb).unwrap();
        assert_eq!(d.folder(), (usb, None));

        d.choose("default").unwrap();
        assert_eq!(Downloads::new(usual.clone(), &dir).folder(), (usual, None));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
