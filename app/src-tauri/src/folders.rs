//! Brings the notes and settings of versions up to 0.2 to where they belong now. Where that is
//! stands in `tauri.<system>.conf.json`: the usual folder of each system, with the name of the app.
//! On macOS nothing has changed.

use std::path::{Path, PathBuf};
use std::{fs, io};

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime};

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("folders")
        .setup(|app, _| {
            for (old, new) in moves(app).unwrap_or_default() {
                // Without the old settings the app still works, so this is no reason to stop.
                let _ = bring(&old, &new);
            }
            Ok(())
        })
        .build()
}

fn moves<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Vec<(PathBuf, PathBuf)>> {
    let (paths, old) = (app.path(), &app.config().identifier);
    let (data, settings) = (paths.app_data_dir()?, paths.app_local_data_dir()?);
    Ok(if cfg!(windows) {
        let old_settings = paths.local_data_dir()?.join(old);
        vec![
            (
                paths.data_dir()?.join(old).join("notes"),
                data.join("notes"),
            ),
            (old_settings.join("EBWebView"), settings.join("EBWebView")),
        ]
    } else if cfg!(target_os = "linux") {
        vec![(paths.data_dir()?.join(old), data)]
    } else {
        Vec::new()
    })
}

/// Moves a folder. If there is a new one already, both stay as they are.
fn bring(old: &Path, new: &Path) -> io::Result<()> {
    if new.exists() || !old.is_dir() {
        return Ok(());
    }
    if let Some(parent) = new.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(old, new).is_err() {
        // They can be on different disks. The old files stay, so nothing can get lost.
        copy_whole(old, new)?;
    }
    // Only goes if it is empty.
    if let Some(parent) = old.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

/// Copies a folder. The new one only appears when it is complete: after a problem, the next start
/// tries again.
fn copy_whole(old: &Path, new: &Path) -> io::Result<()> {
    let unfinished = new.with_extension("unfinished");
    if unfinished.exists() {
        fs::remove_dir_all(&unfinished)?;
    }
    let mut folders = vec![(old.to_path_buf(), unfinished.clone())];
    while let Some((from, to)) = folders.pop() {
        fs::create_dir_all(&to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let (kind, place) = (entry.file_type()?, to.join(entry.file_name()));
            if kind.is_dir() {
                folders.push((entry.path(), place));
            } else if kind.is_file() {
                fs::copy(entry.path(), place)?;
            }
        }
    }
    fs::rename(unfinished, new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_notes_move_once_and_replace_nothing() {
        let root = std::env::temp_dir().join(format!("odin-eye-folders-{}", std::process::id()));
        let (old, new) = (root.join("old/notes"), root.join("new/app/notes"));
        bring(&old, &new).unwrap();
        assert!(!new.exists());

        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("a.json"), "first").unwrap();
        bring(&old, &new).unwrap();
        assert_eq!(fs::read(new.join("a.json")).unwrap(), b"first");
        assert!(!root.join("old").exists());

        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("a.json"), "second").unwrap();
        bring(&old, &new).unwrap();
        assert_eq!(fs::read(new.join("a.json")).unwrap(), b"first");
        assert!(old.join("a.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_has_all_folders_and_replaces_an_unfinished_one() {
        let root = std::env::temp_dir().join(format!("odin-eye-copy-{}", std::process::id()));
        let (old, new) = (root.join("old"), root.join("new"));
        fs::create_dir_all(old.join("a/b")).unwrap();
        fs::write(old.join("a/b/c.json"), "deep").unwrap();
        fs::create_dir_all(root.join("new.unfinished")).unwrap();
        fs::write(root.join("new.unfinished/half"), "").unwrap();

        copy_whole(&old, &new).unwrap();
        assert_eq!(fs::read(new.join("a/b/c.json")).unwrap(), b"deep");
        assert!(old.join("a/b/c.json").exists());
        assert!(!new.join("half").exists() && !root.join("new.unfinished").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
