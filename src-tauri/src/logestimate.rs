//! Logtime of the days MY Epitech has not counted yet (it does so once, in the evening),
//! estimated from the time spent on the campus Wi-Fi while TekBoard is open.
//!
//! An estimate is never mixed into the official figure: it is kept apart, per day, and starts
//! again from zero when the official figure of that day changes.

use crate::commands::AppState;
use crate::error::Result;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering};
use tauri::{AppHandle, Emitter, Manager};

/// Official seconds per day (`YYYY-MM-DD`).
pub type Official = BTreeMap<String, f64>;

/// Seconds between two looks at the Wi-Fi. Windows starts a PowerShell each time: less often.
const POLL: u64 = if cfg!(windows) { 60 } else { 30 };
/// A longer hole between two looks means the computer slept: it is not counted.
const MAX_GAP: i64 = POLL as i64 * 3;
const KEEP_DAYS: i64 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Campus = 0,
    Elsewhere = 1,
    /// The Wi-Fi cannot be read on this computer, or was not looked at yet.
    Unknown = 2,
}

static NETWORK: AtomicU8 = AtomicU8::new(Network::Unknown as u8);

pub fn network() -> Network {
    match NETWORK.load(Ordering::Relaxed) {
        0 => Network::Campus,
        1 => Network::Elsewhere,
        _ => Network::Unknown,
    }
}

fn look() -> Network {
    match crate::wifi::current_networks() {
        None => Network::Unknown,
        Some(names) if names.iter().any(|n| crate::wifi::is_campus(n)) => Network::Campus,
        Some(_) => Network::Elsewhere,
    }
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}

/// Adds the time between two looks made on campus, each side of midnight to its own day.
/// `official` is `None` when MY Epitech's answer cannot be read: nothing is reset then.
pub fn add(conn: &Connection, from: NaiveDateTime, to: NaiveDateTime, official: Option<&Official>) -> Result<()> {
    let gap = (to - from).num_seconds();
    if gap <= 0 || gap > MAX_GAP {
        return Ok(());
    }
    let mut start = from;
    while start < to {
        let midnight = (start.date() + Duration::days(1)).and_time(chrono::NaiveTime::MIN);
        let end = to.min(midnight);
        add_day(conn, &iso(start.date()), (end - start).num_milliseconds() as f64 / 1000.0, official)?;
        start = end;
    }
    Ok(())
}

fn add_day(conn: &Connection, date: &str, seconds: f64, official: Option<&Official>) -> Result<()> {
    let known = official.map(|o| o.get(date).copied().unwrap_or(0.0));
    let row: Option<(f64, f64)> = conn.query_row("SELECT seconds, official_seen FROM logtime_estimate WHERE date = ?1", [date], |r| Ok((r.get(0)?, r.get(1)?))).ok();
    let (before, seen) = match (row, known) {
        (Some((_, seen)), Some(o)) if !same(seen, o) => (0.0, o),
        (Some((s, seen)), _) => (s, seen),
        (None, o) => (0.0, o.unwrap_or(0.0)),
    };
    conn.execute(
        "INSERT INTO logtime_estimate (date, seconds, official_seen) VALUES (?1, ?2, ?3)
         ON CONFLICT(date) DO UPDATE SET seconds = excluded.seconds, official_seen = excluded.official_seen",
        params![date, before + seconds, seen],
    )?;
    Ok(())
}

/// Estimated seconds of the 7 days from `monday`, for what MY Epitech has not counted yet:
/// nothing for a day whose official figure changed since, nor before a later day it counted.
pub fn days(conn: &Connection, official: &Official, monday: NaiveDate, today: NaiveDate) -> Vec<f64> {
    (0..7)
        .map(|i| {
            let day = monday + Duration::days(i);
            let key = iso(day);
            let row: Option<(f64, f64)> = conn.query_row("SELECT seconds, official_seen FROM logtime_estimate WHERE date = ?1", [&key], |r| Ok((r.get(0)?, r.get(1)?))).ok();
            let Some((seconds, seen)) = row else { return 0.0 };
            let counted = !same(seen, official.get(&key).copied().unwrap_or(0.0));
            let later = official.iter().any(|(d, s)| *d > key && *s > 0.0);
            if day > today || counted || later { 0.0 } else { seconds.max(0.0) }
        })
        .collect()
}

pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM logtime_estimate", [])?;
    Ok(())
}

fn sweep(conn: &Connection, today: NaiveDate) -> Result<()> {
    conn.execute("DELETE FROM logtime_estimate WHERE date < ?1", [iso(today - Duration::days(KEEP_DAYS))])?;
    Ok(())
}

/// Looks at the Wi-Fi every `POLL` seconds while the setting is on.
pub fn start_background(app: AppHandle) {
    std::thread::spawn(move || {
        let _ = sweep(&app.state::<AppState>().conn(), chrono::Local::now().date_naive());
        // When the previous look found the campus network: both ends of a counted stretch are on it.
        let mut since: Option<NaiveDateTime> = None;
        loop {
            let state = app.state::<AppState>();
            let on = state.settings().map(|s| s.logtime_live).unwrap_or(false);
            let found = if on { look() } else { Network::Unknown };
            let at = chrono::Local::now().naive_local();
            if found == Network::Campus {
                if let Some(from) = since {
                    let conn = state.conn();
                    let official = crate::logtime::official(&conn);
                    if let Err(e) = add(&conn, from, at, official.as_ref()) {
                        eprintln!("TekBoard: logtime estimate not saved: {e}");
                    }
                }
            }
            since = (found == Network::Campus).then_some(at);
            let changed = network() != found;
            NETWORK.store(found as u8, Ordering::Relaxed);
            if changed {
                let _ = app.emit("logtime-live", found);
            }
            std::thread::sleep(std::time::Duration::from_secs(POLL));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-12-03"; // a Thursday

    fn at(day: u32, h: u32, m: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(h, m, s).unwrap()
    }
    fn official(list: &[(&str, f64)]) -> Official {
        list.iter().map(|(d, s)| (d.to_string(), *s)).collect()
    }
    fn week(conn: &Connection, o: &Official) -> Vec<f64> {
        days(conn, o, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(), NaiveDate::from_ymd_opt(2026, 12, 4).unwrap())
    }

    #[test]
    fn time_on_campus_adds_up_until_the_official_figure_changes() {
        let conn = crate::db::open_in_memory().unwrap();
        let none = official(&[]);
        add(&conn, at(3, 10, 0, 0), at(3, 10, 0, 30), Some(&none)).unwrap();
        add(&conn, at(3, 10, 0, 30), at(3, 10, 1, 0), Some(&none)).unwrap();
        assert_eq!(week(&conn, &none)[3], 60.0);
        // A sync that lists the day at zero has not counted it.
        let zero = official(&[(DAY, 0.0)]);
        assert_eq!(week(&conn, &zero)[3], 60.0);
        // Counted: nothing is left, and what follows starts again from zero.
        let counted = official(&[(DAY, 3600.0)]);
        assert_eq!(week(&conn, &counted)[3], 0.0);
        add(&conn, at(3, 23, 30, 0), at(3, 23, 30, 30), Some(&counted)).unwrap();
        assert_eq!(week(&conn, &counted)[3], 30.0);
    }

    #[test]
    fn a_sleeping_computer_counts_nothing() {
        let conn = crate::db::open_in_memory().unwrap();
        add(&conn, at(3, 10, 0, 0), at(3, 12, 0, 0), None).unwrap();
        add(&conn, at(3, 10, 0, 30), at(3, 10, 0, 0), None).unwrap();
        assert_eq!(week(&conn, &official(&[])).iter().sum::<f64>(), 0.0);
    }

    #[test]
    fn midnight_splits_the_time_between_two_days() {
        let conn = crate::db::open_in_memory().unwrap();
        add(&conn, at(3, 23, 59, 50), at(4, 0, 0, 20), None).unwrap();
        let w = week(&conn, &official(&[]));
        assert_eq!((w[3], w[4]), (10.0, 20.0));
    }

    #[test]
    fn an_unreadable_answer_resets_nothing() {
        let conn = crate::db::open_in_memory().unwrap();
        let seen = official(&[(DAY, 3600.0)]);
        add(&conn, at(3, 10, 0, 0), at(3, 10, 0, 30), Some(&seen)).unwrap();
        add(&conn, at(3, 10, 0, 30), at(3, 10, 1, 0), None).unwrap();
        assert_eq!(week(&conn, &seen)[3], 60.0);
    }

    #[test]
    fn a_later_day_counted_hides_the_estimates_before_it() {
        let conn = crate::db::open_in_memory().unwrap();
        add(&conn, at(3, 10, 0, 0), at(3, 10, 0, 30), None).unwrap();
        assert_eq!(week(&conn, &official(&[("2026-12-04", 0.0)]))[3], 30.0);
        assert_eq!(week(&conn, &official(&[("2026-12-04", 60.0)]))[3], 0.0);
    }

    #[test]
    fn old_estimates_are_swept() {
        let conn = crate::db::open_in_memory().unwrap();
        add(&conn, at(3, 10, 0, 0), at(3, 10, 0, 30), None).unwrap();
        sweep(&conn, NaiveDate::from_ymd_opt(2026, 12, 17).unwrap()).unwrap();
        assert_eq!(week(&conn, &official(&[]))[3], 30.0);
        sweep(&conn, NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()).unwrap();
        assert_eq!(week(&conn, &official(&[]))[3], 0.0);
    }
}
