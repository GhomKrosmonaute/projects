use crate::agent::{AgentDef, Quota};
use crate::process::{RunOptions, run};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, Duration as Delta, NaiveDate, NaiveTime, TimeZone, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    #[serde(default)]
    pub name: String,
    pub remaining_percent: f64,
    #[serde(default)]
    pub resets_at: Option<DateTime<Utc>>,
}

/// Also the JSON a custom quota script has to print.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuotaStatus {
    pub exhausted: bool,
    #[serde(default)]
    pub resets_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub remaining_percent: Option<f64>,
    #[serde(default)]
    pub windows: Vec<Window>,
}

impl QuotaStatus {
    fn from_windows(windows: Vec<Window>) -> Self {
        let empty: Vec<_> = windows.iter().filter(|w| w.remaining_percent <= 0.0).collect();
        // Usable again only once every empty window has been reset.
        let resets_at = if empty.iter().any(|w| w.resets_at.is_none()) {
            None
        } else {
            empty.iter().filter_map(|w| w.resets_at).max()
        };
        Self {
            exhausted: !empty.is_empty(),
            resets_at,
            remaining_percent: windows.iter().map(|w| w.remaining_percent).reduce(f64::min),
            windows,
        }
    }
}

/// `Ok(None)` when the agent has no quota command.
pub fn read(def: &AgentDef, model: Option<&str>) -> Result<Option<QuotaStatus>> {
    let Some(q) = def.quota.as_ref().filter(|q| !q.command.is_empty()) else { return Ok(None) };
    let until = q.until.as_deref().map(Regex::new).transpose()?;
    let opts = RunOptions {
        stdin: &q.stdin,
        until: until.as_ref(),
        unset_env: &def.launch.unset_env,
        ..Default::default()
    };
    let out = run(&q.command, Duration::from_secs(30), opts)?;
    parse(q, &out, model, Utc::now()).map(Some)
}

pub fn parse(q: &Quota, out: &str, model: Option<&str>, now: DateTime<Utc>) -> Result<QuotaStatus> {
    let mut windows = vec![];
    if let Some(pattern) = &q.pattern {
        let text = match &q.text {
            Some(p) => {
                let json: Value = serde_json::from_str(out)?;
                json.pointer(p).and_then(Value::as_str).context("quota text not found")?.to_owned()
            }
            None => out.to_owned(),
        };
        for c in Regex::new(pattern)?.captures_iter(&text) {
            let used: f64 = c.name("used").context("pattern without 'used'")?.as_str().parse()?;
            windows.push(Window {
                name: c.name("name").map(|m| m.as_str().to_owned()).unwrap_or_default(),
                remaining_percent: 100.0 - used,
                resets_at: c.name("reset").and_then(|m| parse_reset(m.as_str(), now)),
            });
        }
    } else if let Some(path) = &q.windows {
        let json: Value = serde_json::from_str(out)?;
        for w in select(&json, path) {
            let num = |p: &Option<String>| p.as_ref().and_then(|p| w.pointer(p)).and_then(Value::as_f64);
            let remaining = num(&q.remaining_fraction)
                .map(|f| f * 100.0)
                .or_else(|| num(&q.used_percent).map(|u| 100.0 - u));
            let Some(remaining_percent) = remaining else { continue };
            windows.push(Window {
                name: q.name.as_ref().and_then(|p| w.pointer(p)).map(plain).unwrap_or_default(),
                remaining_percent,
                resets_at: q.reset.as_ref().and_then(|p| w.pointer(p)).and_then(|v| reset_value(v, now)),
            });
        }
    } else {
        return Ok(serde_json::from_str(out)?);
    }
    // An unreadable answer must not pass for a full quota.
    if windows.is_empty() {
        bail!("no quota window in the output");
    }
    for scope in &q.scopes {
        if Regex::new(&scope.model)?.is_match(model.unwrap_or("")) {
            let re = Regex::new(&scope.window)?;
            windows.retain(|w| re.is_match(&w.name));
            if windows.is_empty() {
                bail!("no quota window for this model");
            }
            break;
        }
    }
    Ok(QuotaStatus::from_windows(windows))
}

fn plain(v: &Value) -> String {
    v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())
}

/// JSON pointer in which a `*` segment goes through every child.
fn select<'a>(root: &'a Value, path: &str) -> Vec<&'a Value> {
    path.split('/').skip(1).fold(vec![root], |nodes, seg| {
        nodes
            .into_iter()
            .flat_map(|n| match (seg, n) {
                ("*", Value::Array(a)) => a.iter().collect(),
                ("*", Value::Object(o)) => o.values().collect(),
                _ => n.pointer(&format!("/{seg}")).into_iter().collect::<Vec<_>>(),
            })
            .collect()
    })
}

pub fn reset_value(v: &Value, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    match v {
        Value::Number(n) => Utc.timestamp_opt(n.as_i64()?, 0).single(),
        Value::String(s) => parse_reset(s, now),
        _ => None,
    }
}

/// RFC 3339, epoch seconds, or human forms such as "Jan 1, 2027, 6am (Europe/Paris)" and "10pm".
pub fn parse_reset(s: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.to_utc());
    }
    if let Ok(epoch) = s.parse::<i64>() {
        return Utc.timestamp_opt(epoch, 0).single();
    }
    let re = Regex::new(
        r"(?i)^(?:([a-z]{3})[a-z]* (\d{1,2})(?:, (\d{4}))?(?:,| at)? )?(\d{1,2})(?::(\d{2}))?\s?([ap])m(?: \(([^)]+)\))?",
    )
    .ok()?;
    let c = re.captures(s)?;
    let num = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
    let hour = num(4)? % 12 + if c[6].eq_ignore_ascii_case("p") { 12 } else { 0 };
    let time = NaiveTime::from_hms_opt(hour, num(5).unwrap_or(0), 0)?;
    match c.get(7) {
        Some(tz) => resolve(&c, time, now.with_timezone(&tz.as_str().parse::<chrono_tz::Tz>().ok()?)),
        None => resolve(&c, time, now.with_timezone(&chrono::Local)),
    }
}

fn resolve<Z: TimeZone>(c: &regex::Captures, time: NaiveTime, now: DateTime<Z>) -> Option<DateTime<Utc>> {
    let tz = now.timezone();
    let at = |d: NaiveDate| tz.from_local_datetime(&d.and_time(time)).earliest().map(|d| d.to_utc());
    let today = now.date_naive();
    let Some(month) = c.get(1) else {
        return at(today).filter(|d| *d > now.to_utc()).or_else(|| at(today.succ_opt()?));
    };
    let month = month.as_str().parse::<chrono::Month>().ok()?.number_from_month();
    let day = c[2].parse().ok()?;
    if let Some(year) = c.get(3) {
        return at(NaiveDate::from_ymd_opt(year.as_str().parse().ok()?, month, day)?);
    }
    // No year: a date well in the past means next year.
    let date = at(NaiveDate::from_ymd_opt(today.year(), month, day)?)?;
    if date < now.to_utc() - Delta::days(30) {
        return at(NaiveDate::from_ymd_opt(today.year() + 1, month, day)?);
    }
    Some(date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Registry;

    fn now() -> DateTime<Utc> {
        "2026-12-30T17:00:00Z".parse().unwrap()
    }

    fn quota(id: &str) -> Quota {
        Registry::builtin().get(id).unwrap().quota.clone().unwrap()
    }

    #[test]
    fn human_dates() {
        let p = |s| parse_reset(s, now()).unwrap().to_rfc3339();
        assert_eq!(p("Dec 30, 9:30pm (Europe/Paris)"), "2026-12-30T20:30:00+00:00");
        assert_eq!(p("Jan 1, 2027, 6am (Europe/Paris)"), "2027-01-01T05:00:00+00:00");
        assert_eq!(p("Jan 2, 6am (Europe/Paris)"), "2027-01-02T05:00:00+00:00");
        assert_eq!(p("10pm (Europe/Paris)"), "2026-12-30T21:00:00+00:00");
        assert_eq!(p("5pm (Europe/Paris)"), "2026-12-31T16:00:00+00:00");
        assert!(parse_reset("soon", now()).is_none());
    }

    #[test]
    fn claude_usage() {
        let text = "Intro\n\nCurrent session: 100% used · 1h 22m of 5h · resets Dec 30, 9:30pm (Europe/Paris)\nCurrent week (all models): 57% used · day 6 of 7 · resets Jan 1, 2027, 6am (Europe/Paris)\n";
        let out = serde_json::json!({ "result": text }).to_string();
        let s = parse(&quota("claude"), &out, None, now()).unwrap();
        assert_eq!(s.windows.len(), 2);
        assert!(s.exhausted);
        assert_eq!(s.resets_at.unwrap().to_rfc3339(), "2026-12-30T20:30:00+00:00");
    }

    #[test]
    fn agy_scopes_by_model() {
        let out = r#"{"command":{"data":{"groups":[
            {"buckets":[{"id":"gemini-5h","remaining_fraction":0,"reset_time":"2026-12-30T18:26:26Z"}]},
            {"buckets":[{"id":"3p-5h","remaining_fraction":1}]}]}}}"#;
        assert!(parse(&quota("agy"), out, None, now()).unwrap().exhausted);
        assert!(!parse(&quota("agy"), out, Some("claude-opus-5-5-low"), now()).unwrap().exhausted);
    }

    #[test]
    fn codex_windows() {
        let out = r#"{"id":1,"result":{"rateLimits":{"limitId":"codex","credits":null,
            "primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1798655000},
            "secondary":{"usedPercent":100,"windowDurationMins":10080,"resetsAt":1798900000}}}}"#;
        let s = parse(&quota("codex"), out, None, now()).unwrap();
        assert_eq!((s.windows.len(), s.exhausted), (2, true));
        assert_eq!(s.resets_at.unwrap().timestamp(), 1798900000);
    }

    #[test]
    fn script_json_and_unreadable_output() {
        let s = parse(&Quota::default(), r#"{"exhausted":true}"#, None, now()).unwrap();
        assert!(s.exhausted);
        assert!(parse(&quota("claude"), r#"{"result":"new format"}"#, None, now()).is_err());
    }
}
