//! Moving over from the old name, Oxigit: the settings file, the settings inside it, and git's
//! difftool/mergetool registrations (see `gitout_core::gittools::replace_old_registration`).

use std::path::Path;

use crate::settings::Settings;

/// The app's name before the rename; eframe keeps settings in a folder named after it.
pub const OLD_APP_NAME: &str = "Oxigit";
/// The key the settings were saved under before the rename.
pub const OLD_SETTINGS_KEY: &str = "oxigit_settings";
/// eframe's settings file in its storage folder.
const STORAGE_FILE: &str = "app.ron";

/// Copies the old settings file into `new_dir` when that has none yet. Returns whether it did.
pub fn copy_settings(old_dir: Option<&Path>, new_dir: Option<&Path>) -> bool {
    let (Some(old_dir), Some(new_dir)) = (old_dir, new_dir) else { return false };
    let (old, new) = (old_dir.join(STORAGE_FILE), new_dir.join(STORAGE_FILE));
    if new.exists() || !old.is_file() {
        return false;
    }
    std::fs::create_dir_all(new_dir).is_ok() && std::fs::copy(&old, &new).is_ok()
}

/// [`copy_settings`] between eframe's folders for the old and the new name.
pub fn copy_old_settings(app_name: &str) -> bool {
    copy_settings(eframe::storage_dir(OLD_APP_NAME).as_deref(), eframe::storage_dir(app_name).as_deref())
}

/// The saved settings: under the current key, else under the old one; then
/// [`rename_tools`]. Defaults when there are none.
pub fn load_settings(storage: Option<&dyn eframe::Storage>, key: &str) -> Settings {
    let mut s: Settings = storage
        .and_then(|st| eframe::get_value(st, key).or_else(|| eframe::get_value(st, OLD_SETTINGS_KEY)))
        .unwrap_or_default();
    rename_tools(&mut s);
    s
}

/// Diff and merge tool settings that name the old tool name the new one.
pub fn rename_tools(s: &mut Settings) {
    use gitout_core::gittools::{OLD_TOOL_NAME, TOOL_NAME};
    for t in [&mut s.diff_tool, &mut s.merge_tool] {
        if t.trim() == OLD_TOOL_NAME {
            *t = TOOL_NAME.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn the_old_settings_file_is_copied_once() {
        let d = tempfile::TempDir::new().unwrap();
        let (old, new) = (d.path().join("oxigit"), d.path().join("gitout"));
        assert!(!copy_settings(Some(&old), Some(&new)), "nothing to copy");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("app.ron"), "old").unwrap();
        assert!(copy_settings(Some(&old), Some(&new)));
        assert_eq!(std::fs::read_to_string(new.join("app.ron")).unwrap(), "old");
        std::fs::write(new.join("app.ron"), "new").unwrap();
        assert!(!copy_settings(Some(&old), Some(&new)), "never over the new settings");
        assert_eq!(std::fs::read_to_string(new.join("app.ron")).unwrap(), "new");
        assert!(!copy_settings(None, Some(&new)));
    }

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn settings_load_from_the_old_key_and_tool_names_follow() {
        let saved =
            Settings { dark: false, diff_tool: "oxigit".into(), merge_tool: "meld".into(), ..Default::default() };
        let mut old = Memory::default();
        eframe::set_value(&mut old, OLD_SETTINGS_KEY, &saved);
        let s = load_settings(Some(&old), "gitout_settings");
        assert!(!s.dark, "the old settings were read");
        assert_eq!(s.diff_tool, "gitout");
        assert_eq!(s.merge_tool, "meld", "other tools stay");

        // the current key wins
        let mut both = old;
        eframe::set_value(&mut both, "gitout_settings", &Settings { dark: true, ..Default::default() });
        assert!(load_settings(Some(&both), "gitout_settings").dark);
        assert_eq!(load_settings(None, "gitout_settings"), Settings::default());
    }
}
