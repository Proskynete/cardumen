//! How much of each agent's plan is used.
//!
//! Every agent reports its limits in its own format, and the methods of `Agent` here adapt it
//! to `Limits`, the only thing the rest of the app knows.

use serde::{Deserialize, Serialize};

use crate::agent::Agent;

/// From this percentage of a limit on, it shows warm and with its reset time.
const WARN: u8 = 80;
/// The reset time of one window can vary a little between reports.
const SAME_WINDOW: i64 = 60;

impl Agent {
    /// Its JSON as windows; one with a field missing is left out.
    fn windows(self, v: &serde_json::Value) -> Vec<Window> {
        match self {
            // What Claude Code gives its status line.
            Agent::Claude => [("five_hour", 5), ("seven_day", 7 * 24)]
                .into_iter()
                .filter_map(|(key, hours)| {
                    let w = &v["rate_limits"][key];
                    Some(Window::new(hours, w["used_percentage"].as_f64()?, w["resets_at"].as_f64()? as i64))
                })
                .collect(),
            // The `rate_limits` of its transcript. Those of a single model have another id.
            Agent::Codex if v["limit_id"].as_str().is_none_or(|id| id == "codex") => ["primary", "secondary"]
                .into_iter()
                .filter_map(|key| {
                    let w = &v[key];
                    Some(Window::new((w["window_minutes"].as_u64()? / 60) as u32, w["used_percent"].as_f64()?, w["resets_at"].as_i64()?))
                })
                .collect(),
            Agent::Codex => vec![],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Window {
    /// Length: what tells one window of an agent from another.
    hours: u32,
    /// Percentage, 0 to 100.
    pub used: u8,
    /// Epoch seconds.
    resets_at: i64,
}

impl Window {
    fn new(hours: u32, used: f64, resets_at: i64) -> Self {
        Self { hours, used: used.round().clamp(0.0, 100.0) as u8, resets_at }
    }

    /// "5 h", "7 d".
    pub fn name(&self) -> String {
        if self.hours.is_multiple_of(24) { format!("{} d", self.hours / 24) } else { format!("{} h", self.hours) }
    }

    pub fn near(&self) -> bool {
        self.used >= WARN
    }

    /// "37%", or "84% · hasta 17:50" when it is near its limit.
    pub fn status(&self, now: i64) -> String {
        if self.near() { format!("{}% · hasta {}", self.used, clock(self.resets_at, now)) } else { format!("{}%", self.used) }
    }
}

/// The windows of every agent, shortest first. They belong to the account: every session of
/// an agent reports the same ones.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Limits(Vec<(Agent, Window)>);

/// Parse Claude Code's report, `<pane id> limits <json>`; `None` if it is another line or has
/// no limits.
pub fn parse(line: &str) -> Option<Limits> {
    let (event, json) = line.trim().split_once(' ')?.1.split_once(' ')?;
    if event != "limits" {
        return None;
    }
    Some(Limits::read(Agent::Claude, &serde_json::from_str(json).ok()?)).filter(|l| *l != Limits::default())
}

impl Limits {
    /// The windows in an agent's own JSON; empty when it has none.
    pub fn read(agent: Agent, v: &serde_json::Value) -> Self {
        Limits(agent.windows(v).into_iter().map(|w| (agent, w)).collect())
    }

    /// Take a report in. An idle session repeats old values, and usage only goes up inside a
    /// window: a later window replaces this one, the same one keeps the highest value.
    /// Returns the windows that got near their limit with this report: each one only once.
    pub fn merge(&mut self, new: Limits) -> Vec<(Agent, Window)> {
        let before = self.clone();
        for (agent, n) in new.0 {
            match self.0.iter_mut().find(|(a, w)| *a == agent && w.hours == n.hours) {
                None => self.0.push((agent, n)),
                Some((_, w)) if n.resets_at > w.resets_at + SAME_WINDOW => *w = n,
                Some((_, w)) if n.resets_at >= w.resets_at - SAME_WINDOW => w.used = w.used.max(n.used),
                _ => {}
            }
        }
        self.0.sort_by_key(|(_, w)| w.hours);
        let same = |a: &(Agent, Window), b: &(Agent, Window)| a.0 == b.0 && a.1.hours == b.1.hours && a.1.resets_at == b.1.resets_at;
        let was_near = |x| before.0.iter().any(|b| same(b, x) && b.1.near());
        self.0.iter().filter(|x| x.1.near() && !was_near(x)).copied().collect()
    }

    /// An agent's windows at `now`. One past its reset is gone.
    pub fn of(&self, agent: Agent, now: i64) -> Vec<Window> {
        self.0.iter().filter(|(a, w)| *a == agent && w.resets_at > now).map(|(_, w)| *w).collect()
    }

    /// "Claude 84% · hasta 17:50" for each agent near a limit, with its fullest window.
    pub fn warnings(&self, now: i64) -> Vec<String> {
        let fullest = |agent| self.of(agent, now).into_iter().filter(Window::near).max_by_key(|w| w.used);
        Agent::ALL.into_iter().filter_map(|a| Some(format!("{} {}", a.name(), fullest(a)?.status(now)))).collect()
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

    /// Claude's windows as (hours, used, seconds to the reset).
    fn limits(windows: &[(u32, u8, i64)]) -> Limits {
        Limits(windows.iter().map(|&(hours, used, after)| (Agent::Claude, Window { hours, used, resets_at: NOW + after })).collect())
    }

    #[test]
    fn parses_what_claude_code_sends() {
        let line = r#"77 limits {"cwd":"/x","rate_limits":{"five_hour":{"used_percentage":3,"resets_at":1798782600},"seven_day":{"used_percentage":36.6,"resets_at":1798952400}}}"#;
        let w = |hours, used, resets_at| (Agent::Claude, Window { hours, used, resets_at });
        assert_eq!(parse(line), Some(Limits(vec![w(5, 3, 1_798_782_600), w(168, 37, 1_798_952_400)])));
        assert_eq!(parse(r#"1 limits {"rate_limits":{"seven_day":{"used_percentage":140,"resets_at":5}}}"#), Some(Limits(vec![w(168, 100, 5)])));
        // API key, a window without a reset time, broken JSON, other events.
        for other in [r#"1 limits {"cwd":"/x"}"#, r#"1 limits {"rate_limits":{"five_hour":{"used_percentage":3}}}"#, "1 limits {", "1 limits", r#"1 stop {"rate_limits":{}}"#, ""] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn reads_what_codex_writes() {
        let read = |json: &str| Limits::read(Agent::Codex, &serde_json::from_str(json).unwrap());
        let w = |hours, used, resets_at| (Agent::Codex, Window { hours, used, resets_at });
        let both = r#"{"limit_id":"codex","primary":{"used_percent":37.4,"window_minutes":300,"resets_at":1999999999},"secondary":{"used_percent":12.0,"window_minutes":10080,"resets_at":1999999990}}"#;
        assert_eq!(read(both), Limits(vec![w(5, 37, 1_999_999_999), w(168, 12, 1_999_999_990)]));
        assert_eq!(read(&both.replace("\"codex\"", "\"one-model\"")), Limits::default());
        assert_eq!(read(r#"{"limit_id":null,"primary":{"used_percent":1,"window_minutes":null,"resets_at":5},"secondary":null}"#), Limits::default());
        // Each agent has its own windows.
        let mut l = limits(&[(5, 84, 1_000)]);
        l.merge(read(both));
        assert_eq!((l.of(Agent::Claude, NOW).len(), l.of(Agent::Codex, NOW).len()), (1, 2));
        assert_eq!(l.warnings(NOW).len(), 1);
    }

    #[test]
    fn merges_reports_of_every_session() {
        let mut l = Limits::default();
        l.merge(limits(&[(168, 30, 90_000)]));
        l.merge(limits(&[(5, 62, 1_000)]));
        // Old value of the same window from an idle session; its reset moved a little.
        l.merge(limits(&[(5, 35, 1_030), (168, 40, 90_000)]));
        assert_eq!(l, limits(&[(5, 62, 1_000), (168, 40, 90_000)]));
        l.merge(limits(&[(5, 64, 950)]));
        // An earlier window is old news; a later one starts over.
        l.merge(limits(&[(5, 99, -17_000), (168, 10, 1_000)]));
        assert_eq!(l, limits(&[(5, 64, 1_000), (168, 40, 90_000)]));
        l.merge(limits(&[(5, 2, 19_000)]));
        assert_eq!(l, limits(&[(5, 2, 19_000), (168, 40, 90_000)]));
    }

    #[test]
    fn a_window_gets_near_once() {
        let mut l = Limits::default();
        let mut crossed = |w: &[(u32, u8, i64)]| l.merge(limits(w)).iter().map(|(_, w)| (w.hours, w.used)).collect::<Vec<_>>();
        assert_eq!(crossed(&[(5, 79, 1_000), (168, 85, 90_000)]), [(168, 85)]);
        assert_eq!(crossed(&[(5, 80, 1_010), (168, 86, 90_000)]), [(5, 80)]);
        // Higher, or an old value from an idle session: already told.
        assert_eq!(crossed(&[(5, 95, 990)]), []);
        assert_eq!(crossed(&[(5, 35, 1_000)]), []);
        // The next window starts over.
        assert_eq!(crossed(&[(5, 10, 19_000)]), []);
        assert_eq!(crossed(&[(5, 81, 19_000)]), [(5, 81)]);
    }

    #[test]
    fn what_is_shown() {
        let show = |l: &Limits| l.of(Agent::Claude, NOW).iter().map(|w| format!("{} {}", w.name(), w.status(NOW))).collect::<Vec<_>>();
        let calm = limits(&[(5, 62, 1_000), (168, 40, 90_000)]);
        assert_eq!(show(&calm), ["5 h 62%", "7 d 40%"]);
        assert!(calm.warnings(NOW).is_empty());
        // Reset passed and no new report: gone from both places.
        let expired = limits(&[(5, 95, 0), (168, 40, 90_000)]);
        assert_eq!(show(&expired), ["7 d 40%"]);
        assert!(expired.warnings(NOW).is_empty());
        let near = limits(&[(5, 84, 1), (168, 91, 90_000)]);
        assert_eq!(show(&near)[0], format!("5 h 84% · hasta {}", clock(NOW + 1, NOW)));
        // One line per agent, for the fullest window.
        assert_eq!(near.warnings(NOW), [format!("Claude 91% · hasta {}", clock(NOW + 90_000, NOW))]);
    }

    #[test]
    fn clock_names_another_day() {
        assert_eq!(clock(NOW, NOW).len(), 5);
        let later = clock(NOW + 3 * 86_400, NOW);
        assert_eq!((later.chars().count(), later.split(' ').nth(1)), (9, Some(clock(NOW, NOW).as_str())));
    }
}
