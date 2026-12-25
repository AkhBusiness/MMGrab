//! Keeps the queue on disk, so that it is still there the next time the app opens.
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

pub struct Store {
    file: PathBuf,
    /// Held open while the app runs. None when another MMGrab window already has the queue; this
    /// one then leaves the file alone.
    lock: Option<fs::File>,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        let _ = fs::create_dir_all(dir);
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        Self { file: dir.join("queue.json"), lock: options.open(dir.join("queue.lock")).ok() }
    }

    pub fn load(&self) -> Value {
        if self.lock.is_none() {
            return Value::Null;
        }
        fs::read(&self.file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Writes next to the old file first, so that a crash halfway cannot lose the queue.
    pub fn save(&self, all: &Value) -> std::io::Result<()> {
        if self.lock.is_none() {
            return Ok(());
        }
        let new = self.file.with_extension("new");
        fs::write(&new, all.to_string())?;
        fs::rename(new, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_queue() {
        let dir = std::env::temp_dir().join(format!("mmgrab-store-{}", std::process::id()));
        let first = Store::new(&dir);
        assert_eq!(first.load(), Value::Null);
        first.save(&json!({ "items": [1] })).unwrap();
        // A second window neither sees nor changes it.
        let second = Store::new(&dir);
        assert_eq!(second.load(), Value::Null);
        second.save(&json!({})).unwrap();
        drop((first, second));
        let again = Store::new(&dir);
        assert_eq!(again.load(), json!({ "items": [1] }));
        fs::write(dir.join("queue.json"), "{broken").unwrap();
        assert_eq!(again.load(), Value::Null);
        drop(again);
        fs::remove_dir_all(dir).unwrap();
    }
}
