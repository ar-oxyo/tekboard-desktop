//! Backend → window events. Two kinds only:
//! - `data-changed` with the list of data domains that changed (`plan`, `repos`, `focus`,
//!   `memory`, `insights`, `runs`, `subjects`, `my`, `libraries`…). The window maps each
//!   domain to the queries it must re-read, so every screen stays current without a refresh.
//! - `job-progress` with a job id: the window fetches what is new in that job.
//!
//! Outside the app (unit tests, the MCP bridge) there is no window and every call is a no-op.

use serde::Serialize;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

pub fn app() -> Option<&'static AppHandle> {
    APP.get()
}

/// Tells the window that these data domains changed.
pub fn changed(domains: &[&str]) {
    if let Some(app) = APP.get() {
        let _ = app.emit("data-changed", domains);
    }
}

pub fn emit<S: Serialize + Clone>(event: &str, payload: S) {
    if let Some(app) = APP.get() {
        let _ = app.emit(event, payload);
    }
}

/// A system notification, text only: `notify-send` on Linux, `osascript` on macOS, the text
/// passed as arguments (never through a shell), off in tests. On Windows the window shows it.
pub fn system(title: &str, body: &str) {
    if cfg!(test) {
        return;
    }
    let clip = |s: &str| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
    let (title, body) = (clip(title), clip(body));
    #[cfg(target_os = "linux")]
    let cmd = {
        let mut c = std::process::Command::new("notify-send");
        c.args(["--app-name=TekBoard", "--", &title, &body]);
        Some(c)
    };
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = std::process::Command::new("osascript");
        c.args(["-e", "on run argv", "-e", "display notification (item 2 of argv) with title (item 1 of argv)", "-e", "end run", &title, &body]);
        Some(c)
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let cmd: Option<std::process::Command> = {
        let _ = (&title, &body);
        None
    };
    if let Some(mut c) = cmd {
        crate::toolenv::scrub_env(&mut c);
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // Waited for on its own thread: no zombie, nothing blocks.
        std::thread::spawn(move || {
            let _ = c.status();
        });
    }
}
