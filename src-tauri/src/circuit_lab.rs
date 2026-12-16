//! Circuit Lab window shell (plan `docs/features/241-circuit-lab-3d-panel-plan.md`, phase C0).
//!
//! A plain frameless NEXUS panel (`circuit-lab`, the pinned `?pin=circuit` sidebar view) placed by `panel_layout` beside
//! the response sidebar at twice its width. This phase only opens and closes the empty window; the 3D viewer (C1), the
//! circuit checker (C2) and voice control (C3) come later. Nothing is loaded until the window is opened, and closing
//! destroys the window so its memory (and later its WebGL context) is returned.

use tauri::{AppHandle, Manager, Runtime};

use crate::panel_layout::{self, Panel};

/// Open (or bring forward) the Circuit Lab beside the response sidebar. Returns whether the window already existed.
pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    let existed = app.get_webview_window(Panel::Circuit.label()).is_some();
    panel_layout::note_opened(Panel::Circuit);
    let win = crate::dyn_windows::get_or_create_window(app, crate::dyn_windows::WindowConfig::circuit_lab())?;
    panel_layout::apply(app);
    win.show().map_err(|e| format!("circuit lab show: {e}"))?;
    #[cfg(target_os = "windows")]
    crate::dwm_corners::round_corners(&win);
    tracing::info!("circuit-lab: open (existed={existed})");
    Ok(existed)
}

/// Close the Circuit Lab and give its space back to the other panels.
pub fn close<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    panel_layout::note_closed(Panel::Circuit);
    let r = crate::dyn_windows::destroy_window(app, Panel::Circuit.label());
    panel_layout::apply(app);
    r
}

/// IPC: open the Circuit Lab window.
#[tauri::command]
pub async fn open_circuit_lab<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    open(&app).map(|_| ())
}

/// IPC: close the Circuit Lab window (Escape inside it).
#[tauri::command]
pub async fn close_circuit_lab<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    close(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_config_matches_the_panel() {
        let c = crate::dyn_windows::WindowConfig::circuit_lab();
        assert_eq!(c.label, Panel::Circuit.label());
        assert_eq!(c.width, Panel::Circuit.widths().0);
        assert_eq!(c.url, "sidebar.html?pin=circuit");
        assert!(!c.decorations && c.transparent && !c.resizable && c.skip_taskbar);
    }

    #[test]
    fn the_window_may_use_the_sidebar_capability() {
        let cap = include_str!("../capabilities/sidebar-cap.json");
        assert!(cap.contains("\"circuit-lab\""), "sidebar-cap.json must list circuit-lab so the page can listen and close itself");
    }

    #[test]
    fn nothing_opens_the_window_at_start_up() {
        // Opening is only reachable from the two commands above; the boot code must not create it.
        let lib = include_str!("lib.rs");
        assert!(!lib.contains("WindowConfig::circuit_lab()"), "the lab must be created on demand only");
    }
}
