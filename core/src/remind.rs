//! Reminders as both devices see them. Each device keeps its own copy and rings from its own timer, so a
//! reminder fires even when the network or the other device is down. The laptop's list is the reference.
use crate::timeparse::{Rule, When, MAX_INTERVAL};
use jiff::{tz::TimeZone, Timestamp, Zoned};
use serde::{Deserialize, Serialize};

/// Fired later than this means the device was off or asleep at the time.
pub const MISSED_AFTER: i64 = 60;
/// How long a change to the reminders may wait in the relay. Unlike a command it does no harm late.
pub const SYNC_TTL: i64 = 86400;
pub const SNOOZE: i64 = 600;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub text: String,
    /// Unix seconds. A one-shot reminder is a fixed instant, whatever the time zone does later.
    pub due: i64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rule: Option<Rule>,
    /// An alarm: it rings aloud on every device until somebody stops it on one of them.
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub ring: bool,
}

impl Reminder {
    /// Whether one that came from another device can be trusted to be stored and shown.
    pub fn valid(&self) -> bool {
        let id = !self.id.is_empty() && self.id.len() <= 64 && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let rule = match self.rule {
            None => true,
            Some(Rule::Interval { secs }) => (60..=MAX_INTERVAL).contains(&secs),
            Some(Rule::Days { mask, hour, minute }) => mask & 0x7f != 0 && (0..24).contains(&hour) && (0..60).contains(&minute),
        };
        // Up to the year 9000, so that no later sum can overflow.
        id && rule && (0..221_845_392_000).contains(&self.due) && !self.text.trim().is_empty() && self.text.len() <= 2000
    }

    /// Enough of the id to name it in a list.
    pub fn short(&self) -> &str {
        self.id.get(..6).unwrap_or(&self.id)
    }

    pub fn new(id: String, text: String, when: When, now: &Zoned) -> Reminder {
        let (due, rule) = match when {
            When::At(z) => (z.timestamp().as_second(), None),
            When::Every(r) => (r.next(now).timestamp().as_second(), Some(r)),
        };
        Reminder { id, text, due, rule, ring: false }
    }

    /// The time after the one at `due` has fired, or None for a one-shot reminder.
    /// A week of sleep gives one "missed" notice and not seven.
    pub fn after(&self, due: i64, now: &Zoned) -> Option<i64> {
        let n = now.timestamp().as_second().max(due);
        let next = match self.rule.as_ref()? {
            // Keep the original rhythm: 10:00, 10:45, 11:30 even if one fired late.
            Rule::Interval { secs } if *secs > 0 => {
                let times = (n.checked_sub(due)? / secs).checked_add(1)?;
                due.checked_add(times.checked_mul(*secs)?)?
            }
            Rule::Interval { .. } => return None,
            rule => rule.next(&zoned(n, now.time_zone())).timestamp().as_second(),
        };
        // Damaged data must neither crash a device nor make it ring forever.
        (next > due).then_some(next)
    }

    /// The reminder that "Snooze" makes. Both devices derive the same id, so it is never doubled.
    pub fn snoozed(&self, due: i64, until: i64) -> Reminder {
        Reminder { id: format!("{}-{due}", self.id), text: self.text.clone(), due: until, rule: None, ring: self.ring }
    }

    pub fn describe(&self, now: &Zoned) -> String {
        let repeat = self.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
        format!("{}{repeat}: {}", pretty(self.due, now), self.text)
    }
}

/// A change made on a phone, sent to the laptop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Change {
    Add {
        r: Reminder,
    },
    Cancel {
        rid: String,
    },
    /// The time at `due` was seen and dismissed.
    Done {
        rid: String,
        due: i64,
    },
    Snooze {
        rid: String,
        due: i64,
        until: i64,
    },
}

pub fn zoned(secs: i64, tz: &TimeZone) -> Zoned {
    Timestamp::from_second(secs).unwrap_or_default().to_zoned(tz.clone())
}

pub fn pretty(secs: i64, now: &Zoned) -> String {
    let z = zoned(secs, now.time_zone());
    let day = match z.date() {
        d if d == now.date() => "today".to_string(),
        d if Some(d) == now.date().tomorrow().ok() => "tomorrow".to_string(),
        _ => z.strftime("%a %-d %b %Y").to_string(),
    };
    format!("{day} at {}", z.strftime("%H:%M"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    #[test]
    fn next_times() {
        let now = at("2026-12-20T15:30:00[Asia/Kolkata]");
        let daily = Reminder::new("a".into(), "x".into(), When::Every(Rule::Days { mask: 0x7f, hour: 16, minute: 0 }), &now);
        assert_eq!(daily.due, at("2026-12-20T16:00:00[Asia/Kolkata]").timestamp().as_second());
        let late = at("2026-12-23T09:00:00[Asia/Kolkata]");
        assert_eq!(daily.after(daily.due, &late), Some(at("2026-12-23T16:00:00[Asia/Kolkata]").timestamp().as_second()));
        let hourly = Reminder { rule: Some(Rule::Interval { secs: 3600 }), ..daily.clone() };
        assert_eq!(hourly.after(hourly.due, &late), Some(hourly.due + 66 * 3600));
        let once = Reminder { rule: None, ..daily.clone() };
        assert_eq!(once.after(once.due, &late), None);
        assert_eq!(once.snoozed(5, 605), Reminder { id: "a-5".into(), text: "x".into(), due: 605, rule: None, ring: false });
    }

    #[test]
    fn hostile_ones() {
        let ok = Reminder { id: "a-1".into(), text: "x".into(), due: 5, rule: None, ring: false };
        assert!(ok.valid() && ok.short() == "a-1");
        let every = |rule| Reminder { rule: Some(rule), ..ok.clone() };
        let bad = [
            Reminder { id: "".into(), ..ok.clone() },
            Reminder { id: "äöüäöü".into(), ..ok.clone() },
            Reminder { due: i64::MAX, ..ok.clone() },
            Reminder { due: -1, ..ok.clone() },
            Reminder { text: " ".into(), ..ok.clone() },
            every(Rule::Interval { secs: 0 }),
            every(Rule::Interval { secs: -5 }),
            every(Rule::Days { mask: 0, hour: 1, minute: 1 }),
            every(Rule::Days { mask: 1, hour: 24, minute: 0 }),
        ];
        let now = at("2026-12-20T15:30:00[Asia/Kolkata]");
        for r in bad {
            assert!(!r.valid(), "{r:?}");
            // Even so, neither device may crash on one or ring forever.
            r.describe(&now);
            for due in [r.due, i64::MIN, -1, 0, i64::MAX] {
                assert!(r.after(due, &now).is_none_or(|n| n > due), "{r:?}");
            }
        }
    }

    /// 8am stays 8am on the wall clock through a daylight-saving change and in another time zone.
    #[test]
    fn wall_clock() {
        let rule = Rule::Days { mask: 0x7f, hour: 8, minute: 0 };
        let now = at("2026-03-28T09:00:00[Europe/Berlin]");
        let r = Reminder::new("a".into(), "x".into(), When::Every(rule), &now);
        assert_eq!(zoned(r.due, now.time_zone()).to_string(), "2026-03-29T08:00:00+02:00[Europe/Berlin]");
        let elsewhere = at("2026-03-29T10:00:00[America/New_York]");
        let next = r.after(r.due, &elsewhere).unwrap();
        assert_eq!(zoned(next, elsewhere.time_zone()).to_string(), "2026-03-30T08:00:00-04:00[America/New_York]");
    }
}
