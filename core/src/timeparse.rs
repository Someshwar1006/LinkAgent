//! Small natural-time parser. Works on lower-case tokens, no network, no AI.
use jiff::civil::{Date, Time, Weekday};
use jiff::{Span, ToSpan, Zoned};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Rule {
    /// Bit 0 is Monday. Follows the wall clock, so 8am stays 8am across time zones and DST.
    Days {
        mask: u8,
        hour: i8,
        minute: i8,
    },
    Interval {
        secs: i64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum When {
    At(Zoned),
    Every(Rule),
}

/// The longest pause between two repetitions.
pub const MAX_INTERVAL: i64 = 366 * 86400;

const ALL: u8 = 0x7f;
const WEEKDAYS: u8 = 0x1f;
const WEEKEND: u8 = 0x60;

impl Rule {
    /// First occurrence strictly after `after`, in the time zone of `after`.
    pub fn next(&self, after: &Zoned) -> Zoned {
        match *self {
            Rule::Interval { secs } => {
                let span = Span::new().try_seconds(secs);
                span.and_then(|s| after.checked_add(s)).unwrap_or_else(|_| after.clone())
            }
            Rule::Days { mask, hour, minute } => {
                let mut day = after.date();
                for _ in 0..9 {
                    if mask & (1 << day.weekday().to_monday_zero_offset()) != 0 {
                        if let Some(z) = on(day, hour, minute, after) {
                            if z > *after {
                                return z;
                            }
                        }
                    }
                    day = day.tomorrow().unwrap_or(day);
                }
                after.clone()
            }
        }
    }

    pub fn describe(&self) -> String {
        match *self {
            Rule::Interval { secs } if secs % 3600 == 0 => format!("every {} h", secs / 3600),
            Rule::Interval { secs } => format!("every {} min", secs / 60),
            Rule::Days { mask, hour, minute } => {
                let d = match mask {
                    ALL => "day".to_string(),
                    WEEKDAYS => "weekday".to_string(),
                    WEEKEND => "weekend day".to_string(),
                    m => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| m & (1 << i) != 0)
                        .map(|(_, n)| *n)
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                format!("every {d} at {hour:02}:{minute:02}")
            }
        }
    }
}

/// A wall-clock time in a DST gap moves to just after it; in a fold the first one is used.
fn on(day: Date, h: i8, m: i8, like: &Zoned) -> Option<Zoned> {
    day.to_datetime(Time::new(h, m, 0, 0).ok()?).to_zoned(like.time_zone().clone()).ok()
}

fn number(t: &[&str]) -> Option<(f64, usize)> {
    let first = *t.first()?;
    if first.starts_with(|c: char| c.is_ascii_digit()) {
        return first.parse().ok().map(|n| (n, 1));
    }
    const UNITS: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 5] = ["twenty", "thirty", "forty", "fifty", "sixty"];
    let unit = |w: &str| UNITS.iter().position(|u| *u == w);
    let ten = |w: &str| TENS.iter().position(|u| *u == w).map(|i| (i + 2) * 10);
    if let Some(n) = unit(first) {
        return Some((n as f64, 1));
    }
    if let Some((a, b)) = first.split_once('-') {
        return Some(((ten(a)? + unit(b)?) as f64, 1));
    }
    let n = ten(first)?;
    match t.get(1).and_then(|w| unit(w)) {
        Some(u @ 1..=9) => Some(((n + u) as f64, 2)),
        _ => Some((n as f64, 1)),
    }
}

/// Seconds in a unit. Days and weeks are returned as whole days so DST does not shift them.
fn unit(w: &str) -> Option<(i64, i64)> {
    Some(match w {
        "s" | "sec" | "secs" | "second" | "seconds" => (0, 1),
        "m" | "min" | "mins" | "minute" | "minutes" => (0, 60),
        "h" | "hr" | "hrs" | "hour" | "hours" => (0, 3600),
        "d" | "day" | "days" => (1, 0),
        "w" | "week" | "weeks" => (7, 0),
        _ => return None,
    })
}

#[derive(Default, Debug, PartialEq, Clone, Copy)]
struct Dur {
    days: i64,
    secs: i64,
}

impl Dur {
    fn add(&mut self, n: f64, (d, s): (i64, i64)) {
        if d > 0 {
            self.more((n * d as f64) as i64, ((n * d as f64).fract() * 86400.0).round() as i64);
        } else {
            self.more(0, (n * s as f64).round() as i64);
        }
    }

    /// People type any number, so nothing here may overflow.
    fn more(&mut self, days: i64, secs: i64) {
        self.days = self.days.saturating_add(days);
        self.secs = self.secs.saturating_add(secs);
    }

    fn after(self, now: &Zoned) -> Result<Zoned, jiff::Error> {
        now.checked_add(Span::new().try_days(self.days)?)?.checked_add(Span::new().try_seconds(self.secs)?)
    }
}

/// "1h30m", "90s", "1.5h"
fn compact(tok: &str) -> Option<Dur> {
    let (mut out, mut rest) = (Dur::default(), tok);
    while !rest.is_empty() {
        let n = rest.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let tail = &rest[n..];
        let u = tail.find(|c: char| c.is_ascii_digit()).unwrap_or(tail.len());
        out.add(rest[..n].parse().ok()?, unit(&tail[..u])?);
        rest = &tail[u..];
    }
    Some(out)
}

fn duration(t: &[&str]) -> Option<(Dur, usize)> {
    let mut out = Dur::default();
    let mut i = 0;
    loop {
        let at = if i > 0 && t.get(i) == Some(&"and") { i + 1 } else { i };
        let r = &t[at..];
        let step = match r {
            ["half", "an", "hour", ..] | ["a", "half", "hour", ..] => {
                out.secs += 1800;
                3
            }
            ["half", "hour", ..] => {
                out.secs += 1800;
                2
            }
            ["quarter", "of", "an", "hour", ..] => {
                out.secs += 900;
                4
            }
            ["a", "quarter", "of", "an", "hour", ..] => {
                out.secs += 900;
                5
            }
            _ => {
                let parsed = match r.first() {
                    Some(&"a" | &"an") => Some((1.0, 1)),
                    _ => number(r),
                };
                if let Some((mut n, mut used)) = parsed {
                    if r.get(used..used + 3) == Some(&["and", "a", "half"]) && r.get(used + 3).is_some_and(|w| unit(w).is_some())
                    {
                        n += 0.5;
                        used += 3;
                    }
                    match r.get(used).and_then(|w| unit(w)) {
                        Some(u) => {
                            out.add(n, u);
                            used += 1;
                            if r.get(used..used + 3) == Some(&["and", "a", "half"]) {
                                out.add(0.5, u);
                                used += 3;
                            }
                            used
                        }
                        None => 0,
                    }
                } else if let Some(d) = r.first().and_then(|w| compact(w)) {
                    out.more(d.days, d.secs);
                    1
                } else {
                    0
                }
            }
        };
        if step == 0 {
            return (i > 0).then_some((out, i));
        }
        i = at + step;
    }
}

#[derive(Debug, Clone, Copy)]
struct Clock {
    h: i8,
    m: i8,
    /// No am/pm and not clearly 24-hour.
    vague: bool,
}

fn meridiem(h: i8, pm: bool) -> Option<i8> {
    (1..=12).contains(&h).then_some(h % 12 + if pm { 12 } else { 0 })
}

/// `bare` allows a lone number such as the 5 in "at 5".
fn clock(t: &[&str], bare: bool) -> Option<(Clock, usize)> {
    let first = *t.first()?;
    let exact = |h, m, used| Some((Clock { h, m, vague: false }, used));
    match t {
        ["noon" | "midday", ..] => return exact(12, 0, 1),
        ["midnight", ..] => return exact(0, 0, 1),
        [q @ ("half" | "quarter"), dir @ ("past" | "to"), rest @ ..] => {
            let (c, used) = clock(rest, true)?;
            if c.m != 0 {
                return None;
            }
            let mins = match (*q, *dir) {
                ("half", "past") => 30,
                ("quarter", "past") => 15,
                ("quarter", "to") => -15,
                _ => return None,
            };
            let total = (c.h as i32 * 60 + mins).rem_euclid(1440);
            let h = if c.vague && total / 60 == 0 { 12 } else { total / 60 };
            return Some((Clock { h: h as i8, m: (total % 60) as i8, vague: c.vague }, used + 2));
        }
        _ => {}
    }
    let (digits, glued) = match first.strip_suffix("am").or_else(|| first.strip_suffix("pm")) {
        Some(d) if !d.is_empty() => (d, Some(first.ends_with("pm"))),
        _ => (first, None),
    };
    let (hs, ms) = digits.split_once(':').or_else(|| digits.split_once('.')).map_or((digits, None), |(h, m)| (h, Some(m)));
    if hs.is_empty() || hs.len() > 2 || ms.is_some_and(|m| m.len() != 2) {
        // Spelled hours: "five pm", "at five"
        let (n, used) = number(t)?;
        if first.starts_with(|c: char| c.is_ascii_digit()) || used != 1 || !(1.0..=12.0).contains(&n) {
            return None;
        }
        return finish(n as i8, 0, None, &t[1..], bare, false, false);
    }
    let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(hs) || !ms.is_none_or(all_digits) {
        let (n, _) = number(t).filter(|(n, u)| *u == 1 && (1.0..=12.0).contains(n))?;
        return finish(n as i8, 0, None, &t[1..], bare, false, false);
    }
    let h: i8 = hs.parse().ok()?;
    let m: i8 = ms.map_or(Some(0), |m| m.parse().ok())?;
    // "5.30" alone is a number, "5:30" is a time
    finish(h, m, glued, &t[1..], bare, digits.contains(':'), hs.len() == 2 && hs.starts_with('0'))
}

fn finish(h: i8, m: i8, glued: Option<bool>, after: &[&str], bare: bool, colon: bool, zero: bool) -> Option<(Clock, usize)> {
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    let mut used = 1;
    let mut sure = false;
    let mut pm = glued;
    if after.first().is_some_and(|w| matches!(*w, "o'clock" | "oclock")) {
        used += 1;
        sure = true;
    }
    if pm.is_none() {
        if let Some(w @ ("am" | "pm")) = after.get(used - 1).copied() {
            pm = Some(w == "pm");
            used += 1;
        }
    }
    if let Some(pm) = pm {
        return Some((Clock { h: meridiem(h, pm)?, m, vague: false }, used));
    }
    (bare || colon || sure).then_some((Clock { h, m, vague: (1..=12).contains(&h) && !zero }, used))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl Part {
    fn of(w: &str) -> Option<Part> {
        Some(match w {
            "morning" => Part::Morning,
            "afternoon" => Part::Afternoon,
            "evening" => Part::Evening,
            "night" => Part::Night,
            _ => return None,
        })
    }
    fn hour(self) -> i8 {
        match self {
            Part::Morning => 9,
            Part::Afternoon => 15,
            Part::Evening => 18,
            Part::Night => 20,
        }
    }
}

fn weekday(w: &str, abbreviated: bool) -> Option<Weekday> {
    const NAMES: [(&str, Weekday); 7] = [
        ("monday", Weekday::Monday),
        ("tuesday", Weekday::Tuesday),
        ("wednesday", Weekday::Wednesday),
        ("thursday", Weekday::Thursday),
        ("friday", Weekday::Friday),
        ("saturday", Weekday::Saturday),
        ("sunday", Weekday::Sunday),
    ];
    let w = if w.len() > 6 { w.strip_suffix('s').unwrap_or(w) } else { w };
    NAMES.iter().find(|(n, _)| *n == w || (abbreviated && w.len() >= 3 && w.len() <= 5 && n.starts_with(w))).map(|(_, d)| *d)
}

fn month(w: &str) -> Option<i8> {
    const M: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    M.iter().position(|m| *m == w || (w.len() >= 3 && w.len() <= 4 && m.starts_with(w))).map(|i| i as i8 + 1)
}

fn ordinal(w: &str) -> Option<i8> {
    let d = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &w[d.len()..];
    let n: i8 = d.parse().ok()?;
    ((1..=31).contains(&n) && matches!(suffix, "" | "st" | "nd" | "rd" | "th")).then_some(n)
}

#[derive(Debug, Clone, Copy)]
enum Day {
    Today,
    Tonight,
    Plus(i64),
    Next(Weekday, bool),
    Month(i8, i8),
    Full(Date),
}

fn day(t: &[&str], abbreviated: bool) -> Option<(Day, usize)> {
    Some(match t {
        ["today", ..] => (Day::Today, 1),
        ["tonight", ..] => (Day::Tonight, 1),
        ["tomorrow" | "tomorow" | "tommorow" | "tommorrow" | "tmrw", ..] => (Day::Plus(1), 1),
        ["day", "after", "tomorrow", ..] => (Day::Plus(2), 3),
        ["next", "week", ..] => (Day::Plus(7), 2),
        ["weekend", ..] => (Day::Next(Weekday::Saturday, false), 1),
        ["next" | "the", "weekend", ..] => (Day::Next(Weekday::Saturday, false), 2),
        ["next", w, ..] if weekday(w, true).is_some() => (Day::Next(weekday(w, true)?, true), 2),
        [w, ..] if weekday(w, abbreviated).is_some() => (Day::Next(weekday(w, abbreviated)?, false), 1),
        [d, "of", m, ..] if ordinal(d).is_some() && month(m).is_some() => (Day::Month(month(m)?, ordinal(d)?), 3),
        [d, m, ..] if ordinal(d).is_some() && month(m).is_some() => (Day::Month(month(m)?, ordinal(d)?), 2),
        [m, d, ..] if month(m).is_some() && ordinal(d).is_some() => (Day::Month(month(m)?, ordinal(d)?), 2),
        [w, ..] if w.len() == 10 && w.as_bytes()[4] == b'-' => (Day::Full(w.parse().ok()?), 1),
        _ => return None,
    })
}

type Parsed = Result<(When, usize), String>;

/// Parses a time expression starting at the first token. `None` means "this is not a time".
/// `start` is true when the time leads the sentence, where "30 min" needs no "in".
pub fn parse(t: &[&str], now: &Zoned, start: bool) -> Option<Parsed> {
    let first = *t.first()?;
    if matches!(first, "in" | "after" | "within") || start {
        let skip = usize::from(matches!(first, "in" | "after" | "within"));
        if let Some((d, used)) = duration(&t[skip..]) {
            return Some(match d.after(now) {
                Ok(z) if z > *now => Ok((When::At(z), used + skip)),
                _ => Err("That time is not valid.".into()),
            });
        }
    }
    let (mut dy, mut ck, mut part, mut rule) = (None, None, None, None);
    let mut i = 0;
    while i < t.len() {
        let r = &t[i..];
        let lead = usize::from(matches!(r[0], "on" | "at" | "by" | "this" | "around" | "from"));
        let r2 = &r[lead..];
        if rule.is_none() && dy.is_none() {
            match every(r) {
                Some(Ok((m, p, used))) => {
                    rule = Some(m);
                    part = part.or(p);
                    i += used;
                    continue;
                }
                Some(Err(e)) => return Some(Err(e)),
                None => {}
            }
        }
        if dy.is_none() && rule.is_none() {
            if let Some((d, used)) = day(r2, lead == 1 && r[0] == "on") {
                dy = Some(d);
                i += lead + used;
                continue;
            }
        }
        if ck.is_none() {
            let bare = (lead == 1 && matches!(r[0], "at" | "by" | "around")) || (lead == 0 && (dy.is_some() || rule.is_some()));
            if let Some((c, used)) = clock(r2, bare) {
                ck = Some(c);
                i += lead + used;
                continue;
            }
        }
        if part.is_none() {
            let (p, used) = match r {
                ["in", "the", w, ..] => (Part::of(w), 3),
                ["this", w, ..] => (Part::of(w), 2),
                ["at", "night", ..] => (Some(Part::Night), 2),
                [w, ..] if dy.is_some() || ck.is_some() => (Part::of(w), 1),
                _ => (None, 0),
            };
            if p.is_some() {
                part = p;
                i += used;
                continue;
            }
        }
        break;
    }
    if i == 0 {
        return None;
    }
    Some(resolve(dy, ck, part, rule, now).map(|w| (w, i)))
}

type Every = Result<(Rule, Option<Part>, usize), String>;

fn every(t: &[&str]) -> Option<Every> {
    let days = |mask| Rule::Days { mask, hour: -1, minute: 0 };
    let rest = match t {
        ["daily" | "everyday", ..] => return Some(Ok((days(ALL), None, 1))),
        ["weekdays", ..] => return Some(Ok((days(WEEKDAYS), None, 1))),
        ["weekends", ..] => return Some(Ok((days(WEEKEND), None, 1))),
        ["every" | "each", rest @ ..] => rest,
        _ => return None,
    };
    let w = *rest.first()?;
    match w {
        "day" => return Some(Ok((days(ALL), None, 2))),
        "weekday" | "weekdays" => return Some(Ok((days(WEEKDAYS), None, 2))),
        "weekend" | "weekends" => return Some(Ok((days(WEEKEND), None, 2))),
        _ => {}
    }
    if let Some(p) = Part::of(w) {
        return Some(Ok((days(ALL), Some(p), 2)));
    }
    let (mut mask, mut used, mut i) = (0u8, 0, 0);
    while i < rest.len() {
        if let Some(d) = weekday(rest[i], true) {
            mask |= 1 << d.to_monday_zero_offset();
            i += 1;
            used = i;
        } else if rest[i] == "and" && used == i {
            i += 1;
        } else {
            break;
        }
    }
    if mask != 0 {
        return Some(Ok((days(mask), None, used + 1)));
    }
    let interval = unit(w).map(|u| (u, 1)).or_else(|| {
        let (n, k) = number(rest)?;
        let (d, s) = unit(rest.get(k)?)?;
        Some((((n * d as f64) as i64, (n * s as f64) as i64), k + 1))
    });
    Some(match interval {
        Some(((0, s), k)) if (60..=MAX_INTERVAL).contains(&s) => Ok((Rule::Interval { secs: s }, None, k + 1)),
        _ => Err("I can repeat every day, weekday, weekend, named weekdays, or every N minutes/hours.".into()),
    })
}

/// Picks am or pm for a vague hour when nothing else decides it: 7-11 am, 12 noon, 1-6 pm.
fn usual(c: Clock, part: Option<Part>) -> (i8, i8) {
    if !c.vague {
        return (c.h, c.m);
    }
    let pm = match part {
        Some(Part::Morning) => false,
        Some(Part::Night) if c.h == 12 => false,
        Some(_) => true,
        None => c.h == 12 || c.h < 7,
    };
    (c.h % 12 + if pm { 12 } else { 0 }, c.m)
}

fn resolve(dy: Option<Day>, ck: Option<Clock>, part: Option<Part>, rule: Option<Rule>, now: &Zoned) -> Result<When, String> {
    let bad = || "That date is not valid.".to_string();
    let default = part.map_or(9, Part::hour);
    if let Some(r) = rule {
        return Ok(When::Every(match r {
            Rule::Days { mask, .. } => {
                let (hour, minute) = ck.map_or((default, 0), |c| usual(c, part));
                Rule::Days { mask, hour, minute }
            }
            r => r,
        }));
    }
    let today = now.date();
    let part = if matches!(dy, Some(Day::Tonight)) { part.or(Some(Part::Night)) } else { part };
    let (h, m) = ck.map_or((part.map_or(9, Part::hour), 0), |c| usual(c, part));
    let vague = ck.is_some_and(|c| c.vague) && part.is_none();
    // 12 or midnight "tonight" belongs to the next calendar day
    let late = matches!(dy, Some(Day::Tonight)) && h == 0;
    let at = |d: Date| on(d, h, m, now).ok_or_else(bad);
    let soonest = |d: Date| {
        let c = ck.unwrap();
        [c.h % 12, c.h % 12 + 12].into_iter().filter_map(|h| on(d, h, m, now)).find(|z| z > now)
    };
    let tomorrow = today.tomorrow().map_err(|_| bad())?;
    let z = match dy {
        // Late in the evening "at 5" is not 5 in the morning.
        None if vague => soonest(today).or_else(|| at(tomorrow).ok()).ok_or_else(bad)?,
        None => {
            let z = at(today)?;
            if z > *now {
                z
            } else {
                at(tomorrow)?
            }
        }
        Some(Day::Today) if ck.is_none() && part.is_none() => return Err("What time today?".into()),
        Some(Day::Today) if vague => soonest(today).ok_or("That time has already passed today.")?,
        Some(Day::Today | Day::Tonight) => at(if late { tomorrow } else { today })?,
        Some(Day::Plus(n)) => at(today.checked_add(n.days()).map_err(|_| bad())?)?,
        Some(Day::Next(w, strict)) => {
            let ahead = (w.to_monday_zero_offset() - today.weekday().to_monday_zero_offset()).rem_euclid(7) as i64;
            let z = at(today.checked_add(ahead.days()).map_err(|_| bad())?)?;
            if z > *now && !(strict && ahead == 0) {
                z
            } else {
                at(today.checked_add((ahead + 7).days()).map_err(|_| bad())?)?
            }
        }
        Some(Day::Month(mo, d)) => {
            let z = at(Date::new(today.year(), mo, d).map_err(|_| bad())?)?;
            if z > *now {
                z
            } else {
                at(Date::new(today.year() + 1, mo, d).map_err(|_| bad())?)?
            }
        }
        Some(Day::Full(d)) => at(d)?,
    };
    if z <= *now {
        return Err("That time has already passed.".into());
    }
    Ok(When::At(z))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunday 20 December 2026, 15:30 in India.
    fn now() -> Zoned {
        "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap()
    }

    fn at(s: &str) -> String {
        let t: Vec<&str> = s.split_whitespace().collect();
        match parse(&t, &now(), true) {
            Some(Ok((When::At(z), n))) if n == t.len() => z.strftime("%m-%d %H:%M:%S").to_string(),
            Some(Ok((When::Every(r), n))) if n == t.len() => r.describe(),
            Some(Ok((_, n))) => format!("only {n} tokens"),
            Some(Err(e)) => format!("error: {e}"),
            None => "none".into(),
        }
    }

    #[test]
    fn one_shot_times() {
        for (s, want) in [
            ("in an hour", "12-20 16:30:00"),
            ("in 30 min", "12-20 16:00:00"),
            ("30 min", "12-20 16:00:00"),
            ("1h30m", "12-20 17:00:00"),
            ("in 1h", "12-20 16:30:00"),
            ("in half an hour", "12-20 16:00:00"),
            ("in an hour and a half", "12-20 17:00:00"),
            ("in one and a half hours", "12-20 17:00:00"),
            ("in 1 hour and 15 minutes", "12-20 16:45:00"),
            ("in twenty five minutes", "12-20 15:55:00"),
            ("in forty-five minutes", "12-20 16:15:00"),
            ("in 90 seconds", "12-20 15:31:30"),
            ("in 2 days", "12-22 15:30:00"),
            ("in a week", "12-27 15:30:00"),
            ("at 5pm", "12-20 17:00:00"),
            ("5pm", "12-20 17:00:00"),
            ("at 5 pm", "12-20 17:00:00"),
            ("at five pm", "12-20 17:00:00"),
            ("at 5", "12-20 17:00:00"),
            ("at 3", "12-21 15:00:00"),
            ("at 5:45", "12-20 17:45:00"),
            ("at 17:45", "12-20 17:45:00"),
            ("at 9am", "12-21 09:00:00"),
            ("at 12am", "12-21 00:00:00"),
            ("at 12pm", "12-21 12:00:00"),
            ("at noon", "12-21 12:00:00"),
            ("at midnight", "12-21 00:00:00"),
            ("at half past 5", "12-20 17:30:00"),
            ("at quarter to 6 pm", "12-20 17:45:00"),
            ("tomorrow 9am", "12-21 09:00:00"),
            ("tomorrow at 9", "12-21 09:00:00"),
            ("tomorrow at 5", "12-21 17:00:00"),
            ("tomorrow", "12-21 09:00:00"),
            ("tomorrow morning", "12-21 09:00:00"),
            ("tomorrow evening at 7", "12-21 19:00:00"),
            ("9am tomorrow", "12-21 09:00:00"),
            ("day after tomorrow at 8am", "12-22 08:00:00"),
            ("next week", "12-27 09:00:00"),
            ("next week at 4pm", "12-27 16:00:00"),
            ("this weekend", "12-26 09:00:00"),
            ("tonight", "12-20 20:00:00"),
            ("tonight at 9", "12-20 21:00:00"),
            ("tonight at 12", "12-21 00:00:00"),
            ("today at 6pm", "12-20 18:00:00"),
            ("this evening", "12-20 18:00:00"),
            ("at 8 in the morning", "12-21 08:00:00"),
            ("on friday at 5pm", "12-25 17:00:00"),
            ("sunday at 5pm", "12-20 17:00:00"),
            ("next sunday at 5pm", "12-27 17:00:00"),
            ("sunday at 9am", "12-27 09:00:00"),
            ("on 25 december at 10am", "12-25 10:00:00"),
            ("on dec 25th", "12-25 09:00:00"),
            ("on 3 jan", "01-03 09:00:00"),
            ("2026-12-31 at 23:59", "12-31 23:59:00"),
            ("today at 9am", "error: That time has already passed."),
            ("today", "error: What time today?"),
            ("on 31 feb", "error: That date is not valid."),
        ] {
            assert_eq!(at(s), want, "{s}");
        }
    }

    #[test]
    fn recurring_times() {
        for (s, want) in [
            ("every weekday 8am", "every weekday at 08:00"),
            ("every weekday at 8", "every weekday at 08:00"),
            ("every day at 9:30pm", "every day at 21:30"),
            ("daily at noon", "every day at 12:00"),
            ("every morning", "every day at 09:00"),
            ("every evening at 7", "every day at 19:00"),
            ("every monday and thursday at 6pm", "every Mon, Thu at 18:00"),
            ("every sun at 10am", "every Sun at 10:00"),
            ("every weekend", "every weekend day at 09:00"),
            ("every 2 hours", "every 2 h"),
            ("every hour", "every 1 h"),
            ("every 45 minutes", "every 45 min"),
        ] {
            assert_eq!(at(s), want, "{s}");
        }
        assert!(at("every month").starts_with("error"));
        assert!(at("every 10 seconds").starts_with("error"));
    }

    #[test]
    fn not_a_time() {
        for s in ["the sun", "milk", "every", "in the kitchen", "may", "25", "at home"] {
            assert_eq!(at(s), "none", "{s}");
        }
    }

    #[test]
    fn next_occurrence_skips_the_weekend() {
        let r = Rule::Days { mask: WEEKDAYS, hour: 8, minute: 0 };
        let fri: Zoned = "2026-12-25T08:00:00[Asia/Kolkata]".parse().unwrap();
        assert_eq!(r.next(&fri).to_string(), "2026-12-28T08:00:00+05:30[Asia/Kolkata]");
    }

    #[test]
    fn daylight_saving() {
        let r = Rule::Days { mask: ALL, hour: 2, minute: 30 };
        // 02:30 does not exist on 8 March 2026 in New York: fires right after the gap.
        let before: Zoned = "2026-03-08T00:00:00[America/New_York]".parse().unwrap();
        assert_eq!(r.next(&before).to_string(), "2026-03-08T03:30:00-04:00[America/New_York]");
        // 01:30 happens twice on 1 November 2026: fires only the first time.
        let r = Rule::Days { mask: ALL, hour: 1, minute: 30 };
        let before: Zoned = "2026-11-01T00:00:00[America/New_York]".parse().unwrap();
        let first = r.next(&before);
        assert_eq!(first.to_string(), "2026-11-01T01:30:00-04:00[America/New_York]");
        assert_eq!(r.next(&first).date().to_string(), "2026-11-02");
        // "in 1 hour" is an hour of real time even across the gap.
        let z: Zoned = "2026-03-08T01:30:00[America/New_York]".parse().unwrap();
        let Some(Ok((When::At(x), _))) = parse(&["in", "1", "hour"], &z, true) else { panic!() };
        assert_eq!(x.timestamp().as_second() - z.timestamp().as_second(), 3600);
    }

    /// These used to crash instead of being refused.
    #[test]
    fn absurd_numbers() {
        for s in
            ["in 99999999999 days", "in 9999999999999999999999 hours", "in 8000 years", "1e300 weeks", "9223372036854775807s1h"]
        {
            assert!(!at(s).starts_with(|c: char| c.is_ascii_digit()), "{s}: {}", at(s));
        }
        for s in ["every 99999999999999 minutes", "every 1e300 hours", "every 9000 hours"] {
            assert!(at(s).starts_with("error: I can repeat"), "{s}: {}", at(s));
        }
    }
}
