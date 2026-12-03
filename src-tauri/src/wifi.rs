//! Which Wi-Fi network this computer is on, to know whether the student is on campus. Read only:
//! no scan is started, no special right is needed, and no network name is stored or sent.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The campus network.
const CAMPUS: &str = "IONIS";

#[cfg(not(windows))]
const TIMEOUT: Duration = Duration::from_secs(3);
/// PowerShell is slow to start on a cold machine.
#[cfg(windows)]
const TIMEOUT: Duration = Duration::from_secs(8);

/// Names of the networks this computer is connected to. `None`: they cannot be read here.
#[cfg(not(windows))]
pub fn current_networks() -> Option<Vec<String>> {
    output("nmcli", &["-t", "-f", "ACTIVE,SSID", "dev", "wifi", "list", "--rescan", "no"]).map(|o| parse_nmcli(&o)).or_else(|| output("iw", &["dev"]).map(|o| parse_iw(&o)))
}

/// The connection profiles and not `netsh wlan`, which asks for the location right on Windows 11.
#[cfg(windows)]
pub fn current_networks() -> Option<Vec<String>> {
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-NetConnectionProfile | ForEach-Object { $_.Name }";
    output(&crate::platform::powershell().to_string_lossy(), &["-NoProfile", "-NonInteractive", "-Command", script]).map(|o| parse_profiles(&o))
}

/// Whether a network is the campus one. Windows numbers a profile it has met twice (`IONIS 2`).
pub fn is_campus(name: &str) -> bool {
    let name = name.trim();
    let base = match name.rsplit_once(' ') {
        Some((b, n)) if cfg!(windows) && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => b,
        _ => name,
    };
    base.eq_ignore_ascii_case(CAMPUS)
}

/// What a program prints, when it succeeds in time.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd: Command = crate::toolenv::command(program);
    cmd.args(args).env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    // Read on the side: a full pipe would block the program until the timeout.
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out, &mut buf);
        buf
    });
    let started = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let buf = reader.join().ok()?;
    ok.then(|| String::from_utf8_lossy(&buf).into_owned())
}

/// `nmcli -t -f ACTIVE,SSID`: `yes:NAME`, where `:` and `\` of the name are escaped.
#[cfg_attr(windows, allow(dead_code))]
fn parse_nmcli(out: &str) -> Vec<String> {
    let unescape = |s: &str| {
        let mut name = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            name.extend(if c == '\\' { chars.next() } else { Some(c) });
        }
        name
    };
    out.lines().filter_map(|l| l.strip_prefix("yes:")).map(unescape).filter(|n| !n.is_empty()).collect()
}

/// `iw dev`: one block per interface. A network this computer itself shares (`type AP`) is left out.
#[cfg_attr(windows, allow(dead_code))]
fn parse_iw(out: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut ssid: Option<String> = None;
    for line in out.lines().map(str::trim) {
        if line.starts_with("Interface ") {
            ssid = None;
        } else if let Some(name) = line.strip_prefix("ssid ") {
            ssid = Some(name.to_string());
        } else if line == "type managed" {
            found.extend(ssid.take());
        }
    }
    found
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_profiles(out: &str) -> Vec<String> {
    out.lines().map(|l| l.trim().trim_start_matches('\u{feff}')).filter(|l| !l.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nmcli_gives_the_active_network_only() {
        assert_eq!(parse_nmcli("no:Voisin\nyes:IONIS\nno:IONIS\n"), vec!["IONIS"]);
        assert_eq!(parse_nmcli("yes:a\\:b\\\\c\n"), vec!["a:b\\c"]);
        assert!(parse_nmcli("no:IONIS\nyes:\n").is_empty(), "seen around, or hidden, is not connected");
    }

    #[test]
    fn iw_gives_the_joined_network_not_a_shared_one() {
        let out = "phy#0\n\tInterface wlo1\n\t\tifindex 3\n\t\tssid IONIS\n\t\ttype managed\n\tInterface ap0\n\t\tssid IONIS-chez-moi\n\t\ttype AP\n\tInterface wlx\n\t\ttype managed\n";
        assert_eq!(parse_iw(out), vec!["IONIS"]);
    }

    #[test]
    fn profiles_are_one_per_line() {
        assert_eq!(parse_profiles("\u{feff}IONIS\r\nRéseau 2\r\n\r\n"), vec!["IONIS", "Réseau 2"]);
    }

    #[test]
    fn only_the_campus_network_counts() {
        assert!(is_campus("IONIS") && is_campus(" ionis "));
        assert!(!is_campus("IONIS-Guest") && !is_campus("Mon IONIS") && !is_campus(""));
        assert_eq!(is_campus("IONIS 2"), cfg!(windows));
    }
}
