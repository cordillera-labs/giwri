//! Read-only project-resolution facts for the startup instrument.
//!
//! This module does not define project resolution. It calls
//! `giwri_cli::resolve_project`, the same library operation used by the CLI,
//! and translates that result into a small presentation-facing probe. The
//! command is intentionally read-only and provisional until the GUI protocol
//! is designed.

use serde::Serialize;

/// Current implicit project-resolution state as observed by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectResolutionProbe {
    pub resolved: bool,
    pub root: Option<String>,
    pub location: Option<String>,
    pub message: Option<String>,
}

/// Resolve from the desktop process working directory using canonical GIWRI
/// project-resolution semantics.
#[must_use]
pub fn project_resolution_facts() -> ProjectResolutionProbe {
    match giwri_cli::resolve_project(None) {
        Ok(root) => ProjectResolutionProbe {
            resolved: true,
            root: Some(root.display().to_string()),
            location: None,
            message: None,
        },
        Err(error) => ProjectResolutionProbe {
            resolved: false,
            root: None,
            location: Some(error.location().to_owned()),
            message: Some(error.to_string()),
        },
    }
}

#[tauri::command]
pub(crate) fn project_resolution_probe() -> ProjectResolutionProbe {
    project_resolution_facts()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialized_shape_is_stable_for_the_frontend_probe() {
        let value = serde_json::to_value(ProjectResolutionProbe {
            resolved: false,
            root: None,
            location: Some(".".to_owned()),
            message: Some("no enclosing project".to_owned()),
        })
        .expect("the probe is plain serializable data");
        let object = value.as_object().expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["location", "message", "resolved", "root"]);
    }
}
