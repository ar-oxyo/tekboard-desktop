//! What differs between Linux and Windows, in one place, so the rest of the backend does not
//! branch on the system.
//!
//! - Unix: exactly what TekBoard always did (`$HOME`, modes 0600/0700, process groups ended
//!   with `kill -KILL -- -<pgid>`, `xdg-open`, `/dev/urandom`).
//! - Windows: there are no POSIX modes; TekBoard's folders live in the user profile
//!   (`%APPDATA%`, `%LOCALAPPDATA%`), whose ACL already keeps other accounts out, so the
//!   permission calls do nothing there. A process tree is ended with `taskkill /T /F`. Links
//!   and folders open through the Windows shell (`ShellExecuteW`), and a file that could run
//!   (`.exe`, `.bat`, script…) is only shown in Explorer, never started. Console programs
//!   start without a console window.
//! - Linux only, with nothing in their place on Windows: bubblewrap (agent commands and the
//!   Labo are disabled there, never run without isolation: see `ai::sandbox`), MPRIS, valgrind,
//!   Banana/epiclang, Criterion tests and the moulinette (`linux_only`).

use crate::error::Result;
use std::fs::{Metadata, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// The user's home folder (`$HOME` on Unix, the profile folder on Windows).
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        dirs::home_dir()
    }
}

/// The home folder in the form `std::fs::canonicalize` gives, for "is this inside the home
/// folder?" checks on canonical paths: a `$HOME` reached through a link (`/home` moved
/// elsewhere) is resolved like the paths it is compared with; on Windows a canonical path
/// starts with `\\?\`. A home that cannot be resolved is kept as it is.
pub fn home_canonical() -> Option<PathBuf> {
    home_dir().map(|h| std::fs::canonicalize(&h).unwrap_or(h))
}

/// Whether `p` itself is a symbolic link (writing to it would land elsewhere).
pub fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Whether a canonical path lies in the home folder. False when the home folder is unknown
/// (an empty home would contain every path).
pub fn in_home(canonical: &Path) -> bool {
    home_canonical().is_some_and(|h| !h.as_os_str().is_empty() && canonical.starts_with(h))
}

/// Whether `name` is a path (it has a separator) rather than a program to look up.
/// Unix: `/` only, as before. Windows: `/` or `\`.
pub fn is_path_like(name: &str) -> bool {
    name.contains(std::path::is_separator)
}

// ───────────────────────────── permissions ─────────────────────────────

/// A path part Windows would not write as a plain file of that name: a device (`CON`, `NUL`,
/// `COM1`…, with any extension), an alternate data stream (`a:b`), or a trailing dot or space
/// (dropped by Windows, so two names could land on one file). Pure, so tested on any system.
pub fn windows_unsafe_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    device || part.contains(':') || part.ends_with('.') || part.ends_with(' ')
}

/// Sets the permission bits of `p` (Unix). Windows has no such bits: nothing is done.
pub fn set_mode(p: &Path, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(windows)]
    {
        let _ = (p, mode);
        Ok(())
    }
}

/// A folder only its owner can open (0700). Windows: the profile's ACL already does it.
pub fn restrict_dir(p: &Path) -> std::io::Result<()> {
    set_mode(p, 0o700)
}

/// A file only its owner can read (0600). Windows: the profile's ACL already does it.
pub fn restrict_file(p: &Path) -> std::io::Result<()> {
    set_mode(p, 0o600)
}

/// Files opened with these options are created with `mode` (Unix).
pub fn create_mode(o: &mut OpenOptions, mode: u32) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode)
    }
    #[cfg(windows)]
    {
        let _ = mode;
        o
    }
}

/// Files opened with these options are created owner-only (0600 on Unix).
pub fn private(o: &mut OpenOptions) -> &mut OpenOptions {
    create_mode(o, 0o600)
}

/// The permission bits (`0o777` part), or `None` where there are none (Windows).
pub fn mode_of(meta: &Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(meta.permissions().mode() & 0o777)
    }
    #[cfg(windows)]
    {
        let _ = meta;
        None
    }
}

/// Extensions Windows starts as programs (`PATHEXT`, lowercase, with the dot).
#[cfg(windows)]
pub fn exe_extensions() -> Vec<String> {
    let raw = std::env::var("PATHEXT").unwrap_or_default();
    let mut v: Vec<String> = raw.split(';').map(|e| e.trim().to_ascii_lowercase()).filter(|e| e.starts_with('.') && e.len() > 1).collect();
    if v.is_empty() {
        v = [".com", ".exe", ".bat", ".cmd"].iter().map(|s| s.to_string()).collect();
    }
    v
}

/// Whether the file can be started as a program: an execute bit (Unix), an extension of
/// `PATHEXT` (Windows).
pub fn is_executable(p: &Path, meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = p;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()));
        meta.is_file() && ext.is_some_and(|e| exe_extensions().contains(&e))
    }
}

/// Adds the execute bits a file has for reading (Unix `chmod +x`). Windows: nothing to do.
pub fn add_exec_bits(p: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(p)?.permissions();
        perms.set_mode(perms.mode() | 0o111);
        std::fs::set_permissions(p, perms)
    }
    #[cfg(windows)]
    {
        let _ = p;
        Ok(())
    }
}

/// A new read/write file at `path` that disappears once closed (a child's output, read back
/// by the app). Unix: created, then unlinked at once. Windows, where an open file cannot be
/// removed: opened with `FILE_FLAG_DELETE_ON_CLOSE`, removed when the last handle closes.
pub fn scratch_file(path: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(path)?;
        let _ = std::fs::remove_file(path);
        Ok(file)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        OpenOptions::new().read(true).write(true).create_new(true).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(path)
    }
}

// ───────────────────────────── processes ─────────────────────────────

/// Windows creation flags: no console window, own process group.
#[cfg(windows)]
const NO_WINDOW: u32 = windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
#[cfg(windows)]
const NEW_GROUP: u32 = windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

/// A console program started by the app opens no console window (Windows). Unix: nothing.
pub fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW)
    }
    #[cfg(unix)]
    {
        cmd
    }
}

/// Starts the command as the head of its own group, so `kill_tree` ends it with everything it
/// started: a process group on Unix (`setpgid(0)`), a new process group without a console
/// window on Windows.
pub fn own_group(cmd: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW | NEW_GROUP)
    }
}

/// Ends the process `pid` started with `own_group`, and what it started. Best effort; waits for
/// the killer to finish. Unix: `SIGKILL` to the whole group. Windows: `taskkill /T /F`, which
/// follows the parent links (a grandchild whose parent already exited is missed).
pub fn kill_tree(pid: u32) {
    use std::process::Stdio;
    #[cfg(unix)]
    let mut cmd = {
        let mut c = Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new(system32("taskkill.exe"));
        c.args(["/T", "/F", "/PID", &pid.to_string()]);
        no_window(&mut c);
        c
    };
    let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// The signal that ended a process (Unix). Windows has none.
pub fn exit_signal(s: &ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        s.signal()
    }
    #[cfg(windows)]
    {
        let _ = s;
        None
    }
}

/// A program of the Windows system folder, by its full path (never looked up in `PATH`).
#[cfg(windows)]
fn system32(name: &str) -> PathBuf {
    windows_dir().join("System32").join(name)
}

/// Windows PowerShell, by its full path.
#[cfg(windows)]
pub fn powershell() -> PathBuf {
    system32("WindowsPowerShell").join("v1.0").join("powershell.exe")
}

#[cfg(windows)]
fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

// ───────────────────────────── randomness ─────────────────────────────

/// Fills `buf` from the system's random source (`/dev/urandom`, `BCryptGenRandom` on Windows).
pub fn fill_random(buf: &mut [u8]) {
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let _ = f.read_exact(buf);
        }
    }
    #[cfg(windows)]
    {
        let _ = getrandom::fill(buf);
    }
}

// ───────────────────────────── opening things ─────────────────────────────

/// Opens a web address in the default browser. Only `http(s)` addresses (the callers check
/// which ones they allow).
pub fn open_url(url: &str, cwd: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        crate::workspace::spawn_detached(&["xdg-open".to_string(), url.to_string()], cwd)
    }
    #[cfg(windows)]
    {
        let _ = cwd;
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.chars().any(|c| c.is_control()) {
            return Err(crate::error::AppError::new("url_refused", "Seules les adresses http(s) s'ouvrent dans le navigateur."));
        }
        shell_open(std::ffi::OsStr::new(url))
    }
}

/// Opens a folder in the file manager, or a file with its default application. On Windows a
/// file that would run as a program is shown selected in Explorer instead of being started.
pub fn open_path(path: &Path, cwd: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        crate::workspace::spawn_detached(&["xdg-open".to_string(), path.to_string_lossy().into_owned()], cwd)
    }
    #[cfg(windows)]
    {
        let _ = cwd;
        if path.is_file() && runs_when_opened(path) {
            return reveal_in_explorer(path);
        }
        shell_open(path.as_os_str())
    }
}

/// Extensions Windows would execute (or install, or interpret) when the file is opened.
#[cfg(any(windows, test))]
const RUNNABLE: &[&str] = &["exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msp", "scr", "hta", "cpl", "lnk", "url", "reg", "pif", "appref-ms", "application", "jar", "msc", "inf", "sct", "gadget"];

/// Whether opening this file could run code (Windows rules, testable everywhere).
#[cfg(any(windows, test))]
pub fn runs_when_opened(p: &Path) -> bool {
    let Some(ext) = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()) else { return false };
    #[cfg(windows)]
    let pathext = exe_extensions().iter().any(|x| x.trim_start_matches('.') == ext);
    #[cfg(not(windows))]
    let pathext = false;
    pathext || RUNNABLE.contains(&ext.as_str())
}

#[cfg(windows)]
fn shell_open(target: &std::ffi::OsStr) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let verb = wide(std::ffi::OsStr::new("open"));
    let file = wide(target);
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call; the other
    // pointers are null, which ShellExecuteW accepts (no window, no parameters, no folder).
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    // Values above 32 mean success (documented return convention of ShellExecute).
    if r as usize > 32 {
        Ok(())
    } else {
        Err(crate::error::AppError::new("no_opener", format!("Windows n'a pas pu ouvrir « {} » (code {}).", target.to_string_lossy(), r as usize)))
    }
}

#[cfg(windows)]
fn reveal_in_explorer(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // `/select,"<path>"`: Explorer parses its own command line; a Windows path has no `"`.
    let arg = format!("/select,\"{}\"", path.display());
    let mut child = Command::new(windows_dir().join("explorer.exe")).raw_arg(arg).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ───────────────────────────── Linux-only features ─────────────────────────────

/// Linux tools TekBoard drives (bubblewrap, valgrind, Banana/epiclang, Criterion, the
/// moulinette, MPRIS) do not exist on this system.
pub const fn linux_only() -> bool {
    cfg!(windows)
}

/// Whether WSL is installed (Windows). Always `false` elsewhere.
pub fn wsl_available() -> bool {
    #[cfg(windows)]
    {
        system32("wsl.exe").is_file()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// What to tell the user about a Linux-only feature on Windows.
pub fn needs_linux(what: &str) -> String {
    if wsl_available() {
        format!("Nécessite WSL/Linux : {what} n'existe pas sous Windows. WSL est installé sur ce PC : TekBoard pour Linux peut y tourner.")
    } else {
        format!("Nécessite WSL/Linux : {what} n'existe pas sous Windows. Installe WSL (`wsl --install`) pour utiliser TekBoard pour Linux.")
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn links_are_seen_and_only_the_home_folder_is_home() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, link) = (tmp.path().join("a.md"), tmp.path().join("b.md"));
        std::fs::write(&file, "x").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(is_link(&link) && !is_link(&file) && !is_link(&tmp.path().join("absent.md")));
        if let Some(home) = home_canonical().filter(|h| h.as_os_str().len() > 1) {
            assert!(in_home(&home.join("x")));
            assert!(!in_home(Path::new("/")), "the root is never inside the home folder");
        }
    }

    #[test]
    fn device_names_and_streams_are_not_plain_windows_files() {
        for bad in ["CON", "nul.txt", "Com1.c", "LPT9", "a:b", "notes.", "notes ", "conout$"] {
            assert!(windows_unsafe_name(bad), "{bad}");
        }
        for ok in ["console.c", "COM10", "main.c", "LPT", "nullable.h", ".gitignore"] {
            assert!(!windows_unsafe_name(ok), "{ok}");
        }
    }

    use super::*;

    #[test]
    fn a_separator_makes_a_path_and_a_bare_name_is_looked_up() {
        assert!(is_path_like("/usr/bin/git"));
        assert!(is_path_like("./run"));
        assert!(!is_path_like("git"));
        assert!(!is_path_like(""));
        // A backslash separates only on Windows; on Unix it is a plain file-name character.
        assert_eq!(is_path_like(r"C:\Tools\git.exe"), cfg!(windows));
    }

    #[test]
    fn opening_a_runnable_file_is_recognised_whatever_its_case() {
        for f in ["setup.EXE", "x.bat", "a.Cmd", "s.ps1", "i.msi", "l.lnk", "w.js", "r.reg"] {
            assert!(runs_when_opened(Path::new(f)), "{f}");
        }
        for f in ["notes.pdf", "photo.png", "README", "main.c", "report.docx"] {
            assert!(!runs_when_opened(Path::new(f)), "{f}");
        }
    }

    #[test]
    fn a_scratch_file_is_read_back_then_leaves_nothing_behind() {
        use std::io::{Read, Seek, SeekFrom, Write};
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("out");
        {
            let mut f = scratch_file(&p).unwrap();
            let mut w = f.try_clone().unwrap();
            w.write_all(b"hello").unwrap();
            f.seek(SeekFrom::Start(0)).unwrap();
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            assert_eq!(s, "hello");
        }
        assert!(!p.exists(), "gone once closed");
    }

    #[test]
    fn random_bytes_are_filled() {
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        fill_random(&mut a);
        fill_random(&mut b);
        assert_ne!(a, [0u8; 32], "the system source answered");
        assert_ne!(a, b);
    }

    #[test]
    fn permissions_are_owner_only_on_unix_and_left_to_the_profile_on_windows() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("secret");
        {
            use std::io::Write;
            let mut o = OpenOptions::new();
            let mut file = private(o.write(true).create_new(true)).open(&f).unwrap();
            file.write_all(b"x").unwrap();
        }
        restrict_dir(d.path()).unwrap();
        restrict_file(&f).unwrap();
        let (dm, fm) = (mode_of(&std::fs::metadata(d.path()).unwrap()), mode_of(&std::fs::metadata(&f).unwrap()));
        if cfg!(unix) {
            assert_eq!((dm, fm), (Some(0o700), Some(0o600)));
        } else {
            assert_eq!((dm, fm), (None, None));
        }
    }

    #[test]
    fn a_plain_file_is_not_a_program_until_it_can_run() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(if cfg!(windows) { "tool.txt" } else { "tool" });
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        assert!(!is_executable(&p, &std::fs::metadata(&p).unwrap()));
        assert!(!is_executable(d.path(), &std::fs::metadata(d.path()).unwrap()), "a folder is not a program");
        if cfg!(unix) {
            add_exec_bits(&p).unwrap();
            assert!(is_executable(&p, &std::fs::metadata(&p).unwrap()));
        } else {
            let exe = d.path().join("tool.exe");
            std::fs::write(&exe, "MZ").unwrap();
            assert!(is_executable(&exe, &std::fs::metadata(&exe).unwrap()));
        }
    }

    #[test]
    fn a_process_tree_is_ended() {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 30 127.0.0.1 >NUL"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 30 & sleep 30; wait"]);
            c
        };
        let mut child = own_group(&mut cmd).spawn().unwrap();
        let started = std::time::Instant::now();
        kill_tree(child.id());
        let _ = child.wait();
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_linux_only_feature_says_what_to_do() {
        let msg = needs_linux("valgrind");
        assert!(msg.starts_with("Nécessite WSL/Linux"));
        assert!(msg.contains("valgrind"));
        assert_eq!(linux_only(), cfg!(windows));
    }
}
