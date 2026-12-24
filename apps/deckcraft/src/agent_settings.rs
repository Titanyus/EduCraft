//! The agent settings of Preferences › KI-Zugriff, in `agents.json` in the settings folder
//! (`app_dirs.rs`). The desktop app writes them when they change (`app.agents`, `main.rs`); `deckcraft-cli`
//! (which shares this file) reads them on every tool call of plain `mcp`, for the closed-app choice
//! and the agent folders.

use std::io::Read as _;
use std::path::Path;

use craft::automation::agents::AgentSettings;
use serde_json::Value;

/// The file in the settings folder: `{"controlPort", "readRoot", "writeRoot", "whenAppClosed",
/// "allowAgentControl"}`, the framework's `AgentSettings`.
pub const SETTINGS_FILE: &str = "agents.json";

/// The largest settings file read; the settings are a few short strings.
const MAX_SETTINGS_FILE: u64 = 64 * 1024;

/// The settings while nothing is saved: AI programs stay out until the person lets them in.
fn defaults() -> AgentSettings {
    let mut settings = AgentSettings::default();
    settings.allow_agent_control = false;
    settings
}

/// The agent settings saved in `dir`; the defaults when nothing is saved or the file can't be read,
/// so neither the app nor the CLI fails over them. One bad value resets only itself.
pub fn read_settings(dir: &Path) -> AgentSettings {
    let Ok(file) = std::fs::File::open(dir.join(SETTINGS_FILE)) else { return defaults() };
    let mut text = String::new();
    if file.take(MAX_SETTINGS_FILE + 1).read_to_string(&mut text).is_err() || text.len() as u64 > MAX_SETTINGS_FILE {
        return defaults();
    }
    let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(&text) else { return defaults() };
    let mut settings = defaults();
    for (key, value) in saved {
        let Ok(Value::Object(mut one)) = serde_json::to_value(&settings) else { continue };
        if one.contains_key(&key) {
            one.insert(key, value);
            if let Ok(next) = serde_json::from_value(Value::Object(one)) {
                settings = next;
            }
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use craft::automation::agents::WhenAppClosed;

    // Settings saved by the app read back in the CLI, and a damaged file or value never fails it.
    #[test]
    fn saved_settings_read_back_and_bad_values_reset_alone() {
        let dir = std::env::temp_dir().join(format!("dc-agent-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!read_settings(&dir).allow_agent_control, "off until the person turns it on");
        let mut settings = AgentSettings::default();
        settings.read_root = "/in".into();
        settings.when_app_closed = WhenAppClosed::Headless;
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SETTINGS_FILE), serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(read_settings(&dir), settings);
        std::fs::write(dir.join(SETTINGS_FILE), "not json").unwrap();
        assert_eq!(read_settings(&dir), defaults());
        std::fs::write(dir.join(SETTINGS_FILE), r#"{"whenAppClosed": "error", "readRoot": 5, "unknown": true}"#).unwrap();
        let read = read_settings(&dir);
        assert_eq!(read.when_app_closed, WhenAppClosed::Error);
        assert_eq!(read.read_root, "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
