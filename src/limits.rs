//! How much of the Claude plan's limits is used, reported by Claude Code's status line.

/// From this percentage of a limit on, it shows warm and with its reset time.
const WARN: u8 = 80;
/// The reset time of one window can vary a little between reports.
const SAME_WINDOW: i64 = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Window {
    /// Percentage, 0 to 100.
    used: u8,
    /// Epoch seconds.
    resets_at: i64,
}

/// The values belong to the account: every session reports the same windows.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Limits {
    five_hour: Option<Window>,
    seven_day: Option<Window>,
}

/// Parse `<pane id> limits <status line json>`; `None` if it is another line or has no limits.
pub fn parse(line: &str) -> Option<Limits> {
    let json = line.trim().split_once(' ')?.1.strip_prefix("limits ")?;
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let window = |name: &str| {
        let w = &v["rate_limits"][name];
        Some(Window { used: w["used_percentage"].as_f64()?.round().clamp(0.0, 100.0) as u8, resets_at: w["resets_at"].as_f64()? as i64 })
    };
    let limits = Limits { five_hour: window("five_hour"), seven_day: window("seven_day") };
    (limits != Limits::default()).then_some(limits)
}

impl Limits {
    /// Take a report in. An idle session repeats old values, and usage only goes up inside a
    /// window: a later window replaces this one, the same one keeps the highest value.
    pub fn merge(&mut self, new: Limits) {
        for (cur, new) in [(&mut self.five_hour, new.five_hour), (&mut self.seven_day, new.seven_day)] {
            match (cur.as_mut(), new) {
                (None, Some(_)) => *cur = new,
                (Some(c), Some(n)) if n.resets_at > c.resets_at + SAME_WINDOW => *c = n,
                (Some(c), Some(n)) if n.resets_at >= c.resets_at - SAME_WINDOW => c.used = c.used.max(n.used),
                _ => {}
            }
        }
    }

    /// Lines to show at `now`, and whether each is near its limit: one line for both windows,
    /// or one each when a reset time has to fit. A window past its reset is gone.
    pub fn lines(&self, now: i64) -> Vec<(String, bool)> {
        let windows = [("5 h", self.five_hour), ("7 d", self.seven_day)].into_iter().filter_map(|(name, w)| Some((name, w.filter(|w| w.resets_at > now)?)));
        let each: Vec<(String, bool)> = windows
            .map(|(name, w)| {
                let warn = w.used >= WARN;
                let until = if warn { format!(" · hasta {}", clock(w.resets_at, now)) } else { String::new() };
                (format!("{name} {}%{until}", w.used), warn)
            })
            .collect();
        if each.len() == 2 && each.iter().all(|(_, warn)| !warn) {
            return vec![(format!("{} · {}", each[0].0, each[1].0), false)];
        }
        each
    }
}

/// Local "17:50", or "sáb 17:50" when it is not the same day as `now`.
fn clock(at: i64, now: i64) -> String {
    let local = |t: i64| {
        // SAFETY: localtime_r writes into the zeroed tm we own.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&t, &mut tm);
            tm
        }
    };
    let (at, now) = (local(at), local(now));
    let day = ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"][at.tm_wday as usize % 7];
    let day = if (at.tm_year, at.tm_yday) == (now.tm_year, now.tm_yday) { String::new() } else { format!("{day} ") };
    format!("{day}{:02}:{:02}", at.tm_hour, at.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_773_686;

    fn limits(five: Option<(u8, i64)>, seven: Option<(u8, i64)>) -> Limits {
        let w = |w: Option<(u8, i64)>| w.map(|(used, after)| Window { used, resets_at: NOW + after });
        Limits { five_hour: w(five), seven_day: w(seven) }
    }

    #[test]
    fn parses_what_claude_code_sends() {
        let line = r#"77 limits {"cwd":"/x","rate_limits":{"five_hour":{"used_percentage":3,"resets_at":1798782600},"seven_day":{"used_percentage":36.6,"resets_at":1798952400}}}"#;
        let w = |used, resets_at| Some(Window { used, resets_at });
        assert_eq!(parse(line), Some(Limits { five_hour: w(3, 1_798_782_600), seven_day: w(37, 1_798_952_400) }));
        assert_eq!(parse(r#"1 limits {"rate_limits":{"seven_day":{"used_percentage":140,"resets_at":5}}}"#), Some(Limits { five_hour: None, seven_day: w(100, 5) }));
        // API key, a window without a reset time, broken JSON, other events.
        for other in [r#"1 limits {"cwd":"/x"}"#, r#"1 limits {"rate_limits":{"five_hour":{"used_percentage":3}}}"#, "1 limits {", "1 limits", r#"1 stop {"rate_limits":{}}"#, ""] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn merges_reports_of_every_session() {
        let mut l = Limits::default();
        l.merge(limits(Some((62, 1_000)), None));
        // Old value of the same window from an idle session; its reset moved a little.
        l.merge(limits(Some((35, 1_030)), Some((40, 90_000))));
        assert_eq!(l, limits(Some((62, 1_000)), Some((40, 90_000))));
        l.merge(limits(Some((64, 950)), None));
        assert_eq!(l.five_hour.unwrap().used, 64);
        // An earlier window is old news; a later one starts over.
        l.merge(limits(Some((99, -17_000)), Some((10, 1_000))));
        assert_eq!(l, limits(Some((64, 1_000)), Some((40, 90_000))));
        l.merge(limits(Some((2, 19_000)), None));
        assert_eq!(l, limits(Some((2, 19_000)), Some((40, 90_000))));
    }

    #[test]
    fn lines_to_show() {
        let show = |l: Limits| l.lines(NOW);
        assert_eq!(show(Limits::default()), []);
        assert_eq!(show(limits(Some((62, 1_000)), Some((40, 90_000)))), [("5 h 62% · 7 d 40%".to_string(), false)]);
        // Reset passed and no new report: only the other one.
        assert_eq!(show(limits(Some((62, 0)), Some((40, 90_000)))), [("7 d 40%".to_string(), false)]);
        let near = show(limits(Some((84, 1)), Some((40, 90_000))));
        assert_eq!(near, [(format!("5 h 84% · hasta {}", clock(NOW + 1, NOW)), true), ("7 d 40%".to_string(), false)]);
    }

    #[test]
    fn clock_names_another_day() {
        assert_eq!(clock(NOW, NOW).len(), 5);
        let later = clock(NOW + 3 * 86_400, NOW);
        assert_eq!((later.chars().count(), later.split(' ').nth(1)), (9, Some(clock(NOW, NOW).as_str())));
    }
}
