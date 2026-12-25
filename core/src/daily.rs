//! Everyday sentences beyond the laptop's own controls: timers, sums, dates, looking things up, closing programs.
use crate::intent::{Action, Intent, ListAct, Look, Net, Power, Span};
use crate::timeparse::{self, When};
use jiff::Zoned;

/// Pages that people call by name.
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://www.youtube.com"), ("gmail", "https://mail.google.com"), ("google", "https://www.google.com"),
    ("google drive", "https://drive.google.com"), ("google docs", "https://docs.google.com"), ("google maps", "https://maps.google.com"),
    ("google photos", "https://photos.google.com"), ("google calendar", "https://calendar.google.com"),
    ("maps", "https://maps.google.com"), ("whatsapp web", "https://web.whatsapp.com"), ("instagram", "https://www.instagram.com"), ("facebook", "https://www.facebook.com"),
    ("twitter", "https://x.com"), ("reddit", "https://www.reddit.com"), ("netflix", "https://www.netflix.com"), ("prime video", "https://www.primevideo.com"),
    ("hotstar", "https://www.hotstar.com"), ("amazon", "https://www.amazon.com"), ("flipkart", "https://www.flipkart.com"), ("github", "https://github.com"),
    ("wikipedia", "https://www.wikipedia.org"), ("linkedin", "https://www.linkedin.com"), ("claude", "https://claude.ai"), ("chatgpt", "https://chatgpt.com"),
    ("stackoverflow", "https://stackoverflow.com"), ("stack overflow", "https://stackoverflow.com"), ("twitch", "https://www.twitch.tv"), ("pinterest", "https://www.pinterest.com"),
    ("speed test", "https://fast.com"), ("speedtest", "https://fast.com"),
];

const ENDS: &[&str] = &["com", "org", "net", "in", "io", "dev", "co", "ai", "app", "edu", "gov", "tv", "me", "uk", "de", "xyz", "gg", "ly"];

/// Kind of unit, its names, and how many of the first one of its kind it is.
const UNITS: &[(u8, &[&str], f64)] = &[
    (0, &["km", "kms", "kilometer", "kilometers", "kilometre", "kilometres"], 1000.0), (0, &["m", "meter", "meters", "metre", "metres"], 1.0),
    (0, &["cm", "centimeter", "centimeters", "centimetre", "centimetres"], 0.01), (0, &["mm", "millimeter", "millimeters"], 0.001),
    (0, &["mile", "miles", "mi"], 1609.344), (0, &["ft", "foot", "feet"], 0.3048), (0, &["inch", "inches"], 0.0254), (0, &["yard", "yards", "yd"], 0.9144),
    (1, &["kg", "kgs", "kilo", "kilos", "kilogram", "kilograms"], 1000.0), (1, &["g", "gram", "grams"], 1.0), (1, &["lb", "lbs", "pound", "pounds"], 453.592_37),
    (1, &["oz", "ounce", "ounces"], 28.349_523), (1, &["ton", "tons", "tonne", "tonnes"], 1e6),
    (2, &["l", "liter", "liters", "litre", "litres"], 1.0), (2, &["ml", "milliliter", "milliliters", "millilitres"], 0.001), (2, &["gallon", "gallons"], 3.785_412),
    (2, &["cup", "cups"], 0.236_588), (2, &["tbsp", "tablespoon", "tablespoons"], 0.014_787), (2, &["tsp", "teaspoon", "teaspoons"], 0.004_929),
    (3, &["kb", "kilobytes"], 1e3), (3, &["mb", "megabytes"], 1e6), (3, &["gb", "gigabytes"], 1e9), (3, &["tb", "terabytes"], 1e12),
    (4, &["kmh", "kph", "km/h"], 1.0), (4, &["mph"], 1.609_344), (4, &["m/s"], 3.6),
    (5, &["second", "seconds", "sec", "secs"], 1.0), (5, &["minute", "minutes", "min", "mins"], 60.0), (5, &["hour", "hours", "hr", "hrs"], 3600.0), (5, &["day", "days"], 86400.0), (5, &["week", "weeks"], 604_800.0),
    (6, &["c", "°c", "celsius"], 0.0), (6, &["f", "°f", "fahrenheit"], 1.0),
];

fn say(s: String) -> Option<Intent> {
    Some(Intent::Do(Action::Say(s)))
}

/// Up to four decimals, and spaces are for people: 1234567.5 is 1,234,567.5.
pub fn number(n: f64) -> String {
    let s = format!("{:.4}", n.abs());
    let (whole, rest) = s.split_once('.').unwrap_or((&s, ""));
    let rest = rest.trim_end_matches('0');
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if n < 0.0 && (whole != "0" || !rest.is_empty()) { "-" } else { "" };
    if rest.is_empty() { format!("{sign}{out}") } else { format!("{sign}{out}.{rest}") }
}

/// A calculation such as "12*(3+4)" or "15% of 2300".
struct Sum<'a> {
    t: &'a [Part],
    at: usize,
    deep: u8,
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Num(f64),
    Op(char),
}

impl Sum<'_> {
    fn next(&mut self, ops: &[char]) -> Option<char> {
        match self.t.get(self.at) {
            Some(Part::Op(c)) if ops.contains(c) => {
                self.at += 1;
                Some(*c)
            }
            _ => None,
        }
    }
    fn add(&mut self) -> Option<f64> {
        self.deep += 1;
        if self.deep > 40 {
            return None;
        }
        let mut a = self.mul()?;
        while let Some(op) = self.next(&['+', '-']) {
            let from = self.at;
            let b = self.mul()?;
            // "500 + 10%" is ten percent more.
            let b = if self.t.get(self.at - 1) == Some(&Part::Op('%')) && self.at == from + 2 { a * b } else { b };
            a = if op == '+' { a + b } else { a - b };
        }
        self.deep -= 1;
        Some(a)
    }
    fn mul(&mut self) -> Option<f64> {
        let mut a = self.pow()?;
        while let Some(op) = self.next(&['*', '/']) {
            let b = self.pow()?;
            a = if op == '*' { a * b } else { a / b };
        }
        Some(a)
    }
    fn pow(&mut self) -> Option<f64> {
        let a = self.one()?;
        if self.next(&['^']).is_some() { Some(a.powf(self.pow()?)) } else { Some(a) }
    }
    fn one(&mut self) -> Option<f64> {
        if self.next(&['-']).is_some() {
            return Some(-self.one()?);
        }
        let mut a = if self.next(&['(']).is_some() {
            let a = self.add()?;
            self.next(&[')'])?;
            a
        } else {
            let Some(Part::Num(n)) = self.t.get(self.at) else { return None };
            self.at += 1;
            *n
        };
        while self.next(&['%']).is_some() {
            a /= 100.0;
        }
        Some(a)
    }
}

/// The result of what is written there, if it is a calculation and nothing else.
fn calc(t: &[&str]) -> Option<f64> {
    let mut l = Vec::new();
    let s = t.join(" ").replace("divided by", "/").replace("multiplied by", "*").replace("to the power of", "^");
    for w in s.split(' ') {
        match w {
            "plus" => l.push(Part::Op('+')),
            "minus" => l.push(Part::Op('-')),
            "times" | "x" | "×" | "of" | "into" => l.push(Part::Op('*')),
            "by" | "over" | "÷" => l.push(Part::Op('/')),
            "percent" => l.push(Part::Op('%')),
            "squared" => l.extend([Part::Op('^'), Part::Num(2.0)]),
            _ => {
                let mut c = w.chars().peekable();
                while let Some(x) = c.next() {
                    match x {
                        '0'..='9' | '.' => {
                            let mut n = x.to_string();
                            while let Some(y) = c.next_if(|y| y.is_ascii_digit() || matches!(y, '.' | ',')) {
                                if y != ',' {
                                    n.push(y);
                                }
                            }
                            l.push(Part::Num(n.parse().ok()?));
                        }
                        '+' | '-' | '*' | '/' | '^' | '(' | ')' | '%' => l.push(Part::Op(x)),
                        '×' | 'x' => l.push(Part::Op('*')),
                        '÷' => l.push(Part::Op('/')),
                        _ => return None,
                    }
                }
            }
        }
    }
    // A number alone, a date such as 12-25 or a telephone number is no question.
    let nums = l.iter().filter(|p| matches!(p, Part::Num(_))).count();
    if nums < 2 || l.len() > 60 {
        return None;
    }
    let mut s = Sum { t: &l, at: 0, deep: 0 };
    let r = s.add()?;
    (s.at == l.len() && r.is_finite()).then_some(r)
}

/// The last operator there is a clear sign that it is a sum, not "5-6" or "24/7".
fn sums(t: &[&str]) -> Option<Intent> {
    let asked = matches!(t, ["what's" | "whats", ..] | ["what", "is", ..] | ["calculate" | "calc" | "solve", ..] | ["how", "much", "is" | "are", ..]);
    let skip = match t {
        ["what", "is", ..] => 2,
        ["how", "much", "is" | "are", ..] => 3,
        ["what's" | "whats" | "calculate" | "calc" | "solve", ..] => 1,
        _ => 0,
    };
    let t = &t[skip..];
    // "20% off 500"
    if let [p, "off", n] | [p, "discount", "on", n] | [p, "off", "on", n] = t {
        let (p, n) = (p.strip_suffix('%')?.parse::<f64>().ok()?, n.replace(',', "").parse::<f64>().ok()?);
        return say(format!("{} (you save {})", number(n * (1.0 - p / 100.0)), number(n * p / 100.0)));
    }
    let r = calc(t)?;
    let text = t.join(" ");
    let clear = asked || t.len() > 1 || text.contains(['*', '+', '^', '%', '×', '(']);
    if !clear {
        return None;
    }
    say(format!("{text} = {}", number(r)))
}

fn unit(w: &str) -> Option<&'static (u8, &'static [&'static str], f64)> {
    UNITS.iter().find(|u| u.1.contains(&w))
}

fn convert(t: &[&str]) -> Option<Intent> {
    let t: Vec<&str> = t.iter().copied().filter(|w| !matches!(*w, "convert" | "what's" | "whats" | "what" | "is" | "are" | "how" | "much" | "a" | "an" | "degrees" | "degree" | "there")).collect();
    let (n, from, to) = match t.as_slice() {
        ["many", to, "in", from] => (1.0, *from, *to),
        ["many", to, n, from] | ["many", to, "in", n, from] | [n, from, "to" | "in" | "into" | "as", to] => (n.replace(',', "").parse::<f64>().ok()?, *from, *to),
        // "5km to miles"
        [both, "to" | "in" | "into", to] => {
            let i = both.find(|c: char| !c.is_ascii_digit() && c != '.')?;
            (both[..i].parse().ok()?, &both[i..], *to)
        }
        _ => return None,
    };
    let (a, b) = (unit(from)?, unit(to)?);
    if a.0 != b.0 || std::ptr::eq(a, b) {
        return None;
    }
    let r = match (a.0, a.2 > 0.5) {
        (6, false) => n * 1.8 + 32.0,
        (6, true) => (n - 32.0) / 1.8,
        _ => n * a.2 / b.2,
    };
    // Four decimals are too many for a kitchen, and too few for very small ones.
    let r = if r.abs() >= 1.0 { (r * 100.0).round() / 100.0 } else { r };
    say(format!("{} {from} = {} {to}", number(n), number(r)))
}

fn clock(t: &[&str], now: &Zoned) -> Option<Intent> {
    let l: Vec<&str> = t.iter().copied().filter(|w| !matches!(*w, "what's" | "whats" | "what" | "is" | "it" | "the" | "right" | "now" | "today" | "today's" | "todays" | "tell" | "me" | "current" | "a" | "please")).collect();
    match l.as_slice() {
        ["time"] => return say(now.strftime("It is %H:%M.").to_string()),
        ["date"] | ["day"] | ["day", "date"] => return say(now.strftime("It is %A, %-d %B %Y.").to_string()),
        _ => {}
    }
    let i = t.iter().position(|w| matches!(*w, "until" | "till" | "til" | "to"))?;
    if !matches!(&t[..i], ["how", "many", "days"] | ["days"] | ["how", "long"] | ["how", "many", "days", "left" | "are"]) {
        return None;
    }
    let day = |m: i8, d: i8| {
        let mut z = now.with().month(m).day(d).hour(0).minute(0).second(0).subsec_nanosecond(0).build().ok()?;
        if z.date() < now.date() {
            z = z.with().year(now.year() + 1).build().ok()?;
        }
        Some(z)
    };
    let at = match &t[i + 1..] {
        ["christmas" | "xmas"] => day(12, 25)?,
        ["new", "year" | "years" | "year's"] => day(1, 1)?,
        ["halloween"] => day(10, 31)?,
        rest => match timeparse::parse(rest, now, true)? {
            Ok((When::At(z), n)) if n == rest.len() => z,
            _ => return None,
        },
    };
    let n = (at.date() - now.date()).get_days();
    say(match n {
        0 => "That is today!".into(),
        1 => "One day. It is tomorrow.".into(),
        n => format!("{n} days, until {}.", at.strftime("%A, %-d %B")),
    })
}

/// "set a timer for 5 minutes", "pasta timer 10 min", "wake me up at 7". They ring as reminders do, on both devices.
fn timer(raw: &[&str], t: &[&str], now: &Zoned) -> Option<Intent> {
    let wake = t.windows(2).any(|w| w == ["wake", "me"]) || t.windows(2).any(|w| w == ["wake", "up"]) && t[0] == "wake";
    let timer = t.iter().any(|w| matches!(*w, "timer" | "countdown"));
    let alarm = t.contains(&"alarm") && matches!(t[0], "set" | "make" | "create" | "put" | "add" | "alarm" | "new" | "start");
    if !(wake || timer || alarm) || t.len() > 14 {
        return None;
    }
    if t.iter().any(|w| matches!(*w, "stop" | "cancel" | "delete" | "remove" | "off" | "clear")) {
        return timer.then(|| Intent::Do(Action::CancelReminder("timer".into())));
    }
    if t.iter().any(|w| matches!(*w, "snooze" | "dismiss" | "ringing" | "when" | "laptop" | "how")) {
        return None;
    }
    // Nobody wants to be woken at five in the afternoon by accident.
    let late = t.iter().any(|w| matches!(*w, "evening" | "tonight" | "afternoon" | "pm"));
    let mut words: Vec<String> = t.iter().map(|w| w.to_string()).collect();
    for i in 1..words.len() {
        let hour = words[i].split(':').next().and_then(|h| h.parse::<u8>().ok()).is_some_and(|h| (3..=11).contains(&h));
        let unit = words.get(i + 1).is_some_and(|w| w.starts_with("min") || w.starts_with("hour") || w.starts_with("hr") || w.starts_with("sec") || w == "am");
        if !timer && !late && hour && !unit && matches!(words[i - 1].as_str(), "at" | "for" | "by" | "alarm" | "up") {
            words[i].push_str("am");
        }
    }
    // "alarm for 6 30"
    let mut i = 1;
    while !timer && i + 1 < words.len() {
        let two = |w: &str, most: u8| w.len() <= 2 && w.parse::<u8>().is_ok_and(|n| n <= most);
        let hour = words[i].trim_end_matches("am").to_string();
        if two(&hour, 23) && words[i + 1].len() == 2 && two(&words[i + 1], 59) {
            let m = words.remove(i + 1);
            words[i] = format!("{hour}:{m}{}", if words[i].ends_with("am") { "am" } else { "" });
        }
        i += 1;
    }
    // "for" stands where the time parser wants "at".
    for i in 0..words.len().saturating_sub(1) {
        if words[i] == "for" && !timer && words[i + 1].starts_with(|c: char| c.is_ascii_digit()) {
            words[i] = "at".into();
        }
    }
    let t: Vec<&str> = words.iter().map(String::as_str).collect();
    let (i, when, n) = (0..t.len()).find_map(|i| match timeparse::parse(&t[i..], now, true) {
        Some(Ok((when, n))) => Some((i, when, n)),
        _ => None,
    })?;
    let small = ["set", "a", "an", "the", "my", "for", "of", "timer", "countdown", "alarm", "start", "make", "create", "put", "add", "new", "me", "please", "wake", "up", "to", "called", "named", "on", "and", "give", "with", "at", "in", "it"];
    let label: Vec<&str> = (0..t.len()).filter(|k| (*k < i || *k >= i + n) && !small.contains(&t[*k])).map(|k| raw[k].trim_matches([',', '.', '"'])).collect();
    let what = if timer { "Timer" } else if wake { "Wake up" } else { "Alarm" };
    let text = if label.is_empty() { if timer { "The timer is over".into() } else { what.to_string() } } else { format!("{what}: {}", label.join(" ")) };
    Some(Intent::Do(Action::Remind { when, text }))
}

/// Letters and digits stay, everything else is written so that an address can hold it.
pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The address of a page that was called by its name, or that was written out.
pub fn site(name: &str) -> Option<String> {
    let low = name.to_lowercase();
    if let Some(s) = SITES.iter().find(|s| s.0 == low) {
        return Some(s.1.into());
    }
    let host = low.split('/').next().unwrap_or_default();
    let parts: Vec<&str> = host.split('.').collect();
    let fine = parts.len() > 1 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) && ENDS.contains(parts.last()?);
    (fine && !name.contains(char::is_whitespace)).then(|| format!("https://{name}"))
}

fn web(raw: &[&str], t: &[&str]) -> Option<Intent> {
    let go = |url: String| Some(Intent::Do(Action::Web(url)));
    let look = |base: &str, from: usize, to: usize| {
        let q = raw.get(from..to)?.join(" ");
        let q = q.trim_matches(['"', '?', ' ']);
        (!q.is_empty()).then(|| Intent::Do(Action::Web(format!("{base}{}", escape(q)))))
    };
    const GOOGLE: &str = "https://www.google.com/search?q=";
    const TUBE: &str = "https://www.youtube.com/results?search_query=";
    const MAPS: &str = "https://www.google.com/maps/search/?api=1&query=";
    let n = t.len();
    match t {
        ["go", "to", rest @ ..] | ["open" | "visit" | "browse", rest @ ..] if rest.len() <= 3 => {
            let at = n - rest.len();
            let name = raw[at + usize::from(rest.first() == Some(&"the") || rest.first() == Some(&"my"))..].join(" ");
            let name = name.trim_end_matches(['.', '!', '?']);
            // Programs with the name of a page are looked for first, where the names of programs are known.
            if t[0] == "open" && !name.contains('.') { None } else { go(site(name)?) }
        }
        ["search" | "look", .., "on" | "in", "youtube"] if n > 3 => look(TUBE, 1 + usize::from(t[1] == "for") + usize::from(t[1] == "up"), n - 2),
        ["search" | "look", .., "on" | "in", "google"] if n > 3 => look(GOOGLE, 1 + usize::from(t[1] == "for") + usize::from(t[1] == "up"), n - 2),
        ["play", .., "on", "youtube"] if n > 3 => look(TUBE, 1, n - 2),
        ["search", "youtube", "for", _, ..] => look(TUBE, 3, n),
        ["youtube", _, ..] if !matches!(t[1], "volume" | "vol" | "mute" | "pause" | "play" | "louder" | "quieter" | "up" | "down" | "to" | "at" | "on" | "off") && t[1].parse::<u8>().is_err() => look(TUBE, 1, n),
        ["google", w, ..] if !matches!(*w, "chrome" | "drive" | "docs" | "maps" | "photos" | "calendar" | "meet" | "earth") => look(GOOGLE, 1, n),
        ["search", "google" | "online" | "web", "for", _, ..] => look(GOOGLE, 3, n),
        ["search", "the", "web" | "internet", "for", _, ..] => look(GOOGLE, 4, n),
        ["search", "for", w, ..] if !matches!(*w, "file" | "files" | "a" | "my" | "the") => look(GOOGLE, 2, n),
        ["look", "up", _, ..] => look(GOOGLE, 2, n),
        ["wikipedia", _, ..] => look("https://en.wikipedia.org/w/index.php?search=", 1, n),
        ["directions" | "navigate", "to", _, ..] | ["route", "to", _, ..] => look(MAPS, 2, n),
        ["how", "fast", "is", "my" | "the", "internet" | "wifi" | "connection"] | ["test", "my", "internet" | "speed"] | ["speed", "test"] | ["speedtest"] | ["internet", "speed"] => go("https://fast.com".into()),
        _ => None,
    }
}

/// Wi-Fi and Bluetooth of the laptop.
fn net(t: &[&str]) -> Option<Intent> {
    let l: Vec<&str> = t
        .iter()
        .copied()
        .filter(|w| !matches!(*w, "the" | "my" | "laptop" | "laptop's" | "is" | "am" | "i" | "a" | "to" | "do" | "have" | "what's" | "whats" | "what" | "please" | "turn" | "switch" | "are" | "we" | "address" | "of" | "connected" | "which"))
        .collect();
    let turned = t.iter().any(|w| matches!(*w, "turn" | "switch")) || l.len() == 2;
    let on = |w: &str| w == "on";
    Some(Intent::Do(Action::Net(match l.as_slice() {
        ["wifi" | "wi-fi", s @ ("on" | "off")] | [s @ ("on" | "off"), "wifi" | "wi-fi"] if turned => Net::Wifi(on(s)),
        ["bluetooth" | "bt", s @ ("on" | "off")] | [s @ ("on" | "off"), "bluetooth" | "bt"] if turned => Net::Blue(on(s)),
        ["ip"] | ["wifi" | "wi-fi" | "network"] | ["wifi" | "wi-fi" | "network", "name" | "status" | "on"] | ["internet" | "wifi" | "wi-fi" | "network", "working" | "down" | "up" | "okay" | "ok" | "slow"] | ["online"] | ["internet"] if t.len() > 1 || matches!(t[0], "ip" | "wifi" | "internet") => Net::Status,
        _ => return None,
    })))
}

fn wants(raw: &[&str], t: &[&str]) -> Option<Intent> {
    let act = |a| Some(Intent::Do(a));
    let rest = |from: usize| raw[from..].join(" ").trim_matches([',', '.', '?', '!', '"', ' ']).to_string();
    let has = |w: &str| t.contains(&w);
    let bare: Vec<&str> = t.iter().copied().filter(|w| !matches!(*w, "please" | "the" | "a" | "is" | "it" | "today" | "now" | "outside" | "what's" | "whats" | "what" | "how's" | "hows" | "how" | "will" | "tomorrow" | "like" | "going" | "to")).collect();
    match t {
        _ if matches!(bare.as_slice(), ["weather"] | ["rain"] | ["raining"] | ["temperature", "outside"] | ["weather", "forecast"]) => act(Action::Web("https://www.google.com/search?q=weather".into())),
        ["translate", _, ..] => act(Action::Web(format!("https://www.google.com/search?q={}", escape(&raw.join(" "))))),
        ["what", "did", "i", "copy"] | ["what's" | "whats", "copied"] => act(Action::ClipboardGet),
        ["did", who, "text" | "message" | "write" | "reply" | "call", ..] | ["did", "my", who, "text" | "message" | "write" | "reply", ..] if t.len() <= 6 && !matches!(*who, "i" | "you" | "anyone" | "someone" | "anybody") => {
            act(Action::Look(Look::From(raw[1 + usize::from(t[1] == "my")].to_string())))
        }
        ["did", "anyone" | "someone" | "anybody", "text" | "message" | "write" | "reply" | "call", ..] => act(Action::Look(Look::Missed)),
        ["what's" | "whats", "on" | "in", "my" | "the", "list" | "lists"] | ["what", "is", "on" | "in", "my" | "the", "list" | "lists"] => act(Action::List(ListAct::All)),
        ["how", "much", "did", "i", "spend", "on" | "at", ..] | ["what", "did", "i", "spend", ..] => act(Action::Look(Look::Spent(Span::Month))),
        ["send" | "say", "hi" | "hello" | "hey" | "thanks" | "ok" | "yes" | "no", "to", who @ ..] if (1..=3).contains(&who.len()) && !t.contains(&"phone") => act(Action::Text(rest(3), raw[1].to_string())),
        ["show" | "open", "my" | "the" | "me", "photos" | "pictures" | "gallery"] => act(Action::Open("photos".into())),
        ["close" | "quit" | "kill" | "exit", ..] if t.len() <= 5 => {
            let from = 1 + usize::from(matches!(t.get(1), Some(&"the" | &"my" | &"down")));
            let end = t.len() - usize::from(t.len() > from + 1 && matches!(t[t.len() - 1], "app" | "window" | "windows" | "program" | "game"));
            let name = raw.get(from..end)?.join(" ").trim_matches(['.', '!', '?']).to_string();
            (!name.is_empty() && !["everything", "all", "it", "this", "that"].contains(&name.to_lowercase().as_str())).then(|| Intent::Do(Action::Close(name)))
        }
        ["find" | "search", "for", "file" | "files", _, ..] | ["search", "for", "my" | "the", _, ..] => act(Action::Find(rest(3))),
        ["find" | "search", "file" | "files", _, ..] => act(Action::Find(rest(2))),
        ["find" | "search", "the" | "my" | "a", "file", _, ..] => act(Action::Find(rest(3 + usize::from(matches!(t[3], "named" | "called"))))),
        ["where's" | "wheres", "the" | "my", ..] | ["where", "is", "the" | "my", ..]
            if t.last().is_some_and(|w| matches!(*w, "file" | "pdf" | "document" | "doc" | "photo" | "picture" | "video" | "folder" | "sheet" | "presentation" | "resume")) || t.iter().any(|w| w.rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && (2..=4).contains(&b.len()))) =>
        {
            let from = if t[0] == "where" { 3 } else { 2 };
            let end = t.len() - usize::from(t.len() > from + 1 && t[t.len() - 1] == "file");
            act(Action::Find(raw[from..end].join(" ").trim_matches(['?', '.', ' ']).to_string()))
        }
        ["call" | "dial" | "ring", rest_ @ ..] if (1..=3).contains(&rest_.len()) && !rest_.iter().any(|w| matches!(*w, "me" | "phone" | "laptop" | "back" | "off" | "it" | "is" | "alarm" | "the" | "bell" | "them" | "him" | "her" | "a" | "again" | "when" | "my" if *w != "my" || rest_.len() == 1)) => {
            act(Action::Dial(rest(1 + usize::from(t[1] == "my"))))
        }
        ["play", w, ..] if t.len() <= 10 && !matches!(*w, "music" | "song" | "songs" | "video" | "it" | "again" | "next" | "previous" | "something" | "anything" | "pause" | "the" | "my" | "last" | "sound" | "phone" | "some" | "this" | "that" | "on" | "now" | "spotify" | "youtube") => {
            let n = t.len();
            let end = if n > 3 && t[n - 2] == "on" && matches!(t[n - 1], "spotify" | "steam" | "laptop") { n - 2 } else { n };
            act(Action::Play(raw[1..end].join(" ").trim_matches(['.', '!', '"', ' ']).to_string()))
        }
        ["play", "something" | "anything" | "some", ..] if t.len() <= 4 => act(Action::Media(crate::intent::Media::Play)),
        ["pause" | "stop", "everything" | "all"] | ["pause" | "stop", "all", "music" | "media" | "sound"] => act(Action::Media(crate::intent::Media::Pause)),
        ["show" | "see", .., "desktop"] | ["minimize" | "minimise", "everything" | "all" | "windows"] | ["minimize" | "minimise", "all", ..] | ["hide", "all" | "everything", ..] if t.len() <= 5 => act(Action::Desk),
        _ if (has("temperature") || has("hot") || has("temp") || has("temps") || has("overheating") || has("heat")) && t.len() <= 7 && (has("laptop") || has("cpu") || has("gpu") || has("pc") || has("computer") || has("it") || t.len() <= 2) => act(Action::Heat),
        _ if has("phone") && t.len() <= 9 && t.iter().any(|w| matches!(*w, "battery" | "charge" | "charging" | "charged")) && !t.iter().any(|w| matches!(*w, "when" | "if" | "low" | "send" | "turn" | "tell" | "remind" | "text" | "auto" | "warn")) => act(Action::PhoneBattery),
        _ => None,
    }
}

/// "sleep in 30 min", "turn off the laptop at 11pm"
fn later(t: &[&str], now: &Zoned) -> Option<Intent> {
    let (i, at, n) = (0..t.len()).find_map(|i| match timeparse::parse(&t[i..], now, true) {
        Some(Ok((When::At(z), n))) => Some((i, z, n)),
        _ => None,
    })?;
    let l: Vec<&str> = t[..i].iter().chain(&t[i + n..]).copied().filter(|w| !matches!(*w, "the" | "my" | "laptop" | "pc" | "computer" | "it" | "please" | "to" | "go" | "put" | "itself")).collect();
    let p = match l.as_slice() {
        ["shut", "down"] | ["shutdown"] | ["turn" | "switch" | "power", "off"] => Power::Shutdown,
        ["sleep"] | ["suspend"] => Power::Sleep,
        ["restart"] | ["reboot"] => Power::Restart,
        _ => return None,
    };
    let far = at.timestamp().as_second() - now.timestamp().as_second();
    Some(if far > 24 * 3600 { Intent::Ask("I can plan that for the next 24 hours.".into()) } else { Intent::Do(Action::Later(p, at)) })
}

pub(crate) fn read(raw: &[&str], t: &[&str], now: &Zoned) -> Option<Intent> {
    if t.is_empty() {
        return None;
    }
    if let Some(i) = later(t, now) {
        return Some(i);
    }
    // Here a % says something.
    let signs: Vec<String> = raw.iter().map(|w| w.to_lowercase().trim_matches([',', '.', '!', '?', ';', '"', '=']).to_string()).filter(|w| !w.is_empty()).collect();
    let signs: Vec<&str> = signs.iter().map(String::as_str).collect();
    timer(raw, t, now).or_else(|| clock(t, now)).or_else(|| convert(&signs)).or_else(|| sums(&signs)).or_else(|| web(raw, t)).or_else(|| net(t)).or_else(|| wants(raw, t))
}

#[cfg(test)]
mod tests {
    use crate::intent::{understand, Intent};

    #[test]
    fn everyday() {
        let now = "2026-12-25T21:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        for (s, want) in [
            ("12*7", r#"Say("12*7 = 84")"#), ("what's 15% of 2300?", r#"Say("15% of 2300 = 345")"#), ("(2+3)*4^2", r#"Say("(2+3)*4^2 = 80")"#), ("500 + 10%", r#"Say("500 + 10% = 550")"#),
            ("1200 divided by 7", r#"Say("1200 divided by 7 = 171.4286")"#), ("20% off 1500", r#"Say("1,200 (you save 300)")"#),
            ("convert 5 miles to km", r#"Say("5 miles = 8.05 km")"#), ("how many cm in 6 feet", r#"Say("6 feet = 182.88 cm")"#), ("how many feet in a mile", r#"Say("1 mile = 5,280 feet")"#), ("98.6 f to c", r#"Say("98.6 f = 37 c")"#), ("5kg in lbs", r#"Say("5 kg = 11.02 lbs")"#),
            ("what time is it?", r#"Say("It is 21:00.")"#), ("whats the date", r#"Say("It is Friday, 25 December 2026.")"#), ("how many days until new year", r#"Say("7 days, until Friday, 1 January.")"#),
            ("google best biryani near me", r#"Web("https://www.google.com/search?q=best+biryani+near+me")"#), ("search youtube for lofi & rain", r#"Web("https://www.youtube.com/results?search_query=lofi+%26+rain")"#),
            ("open github.com/rust-lang", r#"Web("https://github.com/rust-lang")"#), ("go to youtube", r#"Web("https://www.youtube.com")"#), ("open spotify", r#"Open("spotify")"#),
            ("close chrome", r#"Close("chrome")"#), ("quit the spotify app", r#"Close("spotify")"#), ("find file resume", r#"Find("resume")"#), ("where is my resume pdf?", r#"Find("resume pdf")"#),
            ("call mom", r#"Dial("mom")"#), ("call my dad", r#"Dial("dad")"#), ("play despacito", r#"Play("despacito")"#), ("play gta 5", r#"Play("gta 5")"#), ("play something", "Media(Play)"), ("pause everything", "Media(Pause)"),
            ("turn off wifi", "Net(Wifi(false))"), ("bluetooth on", "Net(Blue(true))"), ("whats my ip", "Net(Status)"), ("is the internet working", "Net(Status)"),
            ("sleep in 30 min", "Later(Sleep, 2026-12-25T21:30:00+05:30[Asia/Kolkata])"), ("turn off the pc at 11pm", "Later(Shutdown, 2026-12-25T23:00:00+05:30[Asia/Kolkata])"),
            ("how hot is my laptop", "Heat"), ("did mom text?", r#"Look(From("mom"))"#), ("whats on my list", "List(All)"), ("what did i copy", "ClipboardGet"), ("show my photos", r#"Open("photos")"#), ("is it raining", r#"Web("https://www.google.com/search?q=weather")"#), ("send hi to mom", r#"Text("mom", "hi")"#), ("increase brightness to 80", "BrightnessSet(80)"), ("turn the volume up to 70", "VolumeSet(70)"), ("how is my phone battery", "PhoneBattery"), ("show me my desktop", "Desk"),
        ] {
            assert_eq!(format!("{:?}", understand(s, &now)), format!("Do({want})"), "{s}");
        }
        for (s, when, text) in [
            ("set a timer for 5 minutes", "2026-12-25T21:05", "The timer is over"), ("pasta timer 10 min", "2026-12-25T21:10", "Timer: pasta"),
            ("wake me up at 5", "2026-12-26T05:00", "Wake up"), ("set an alarm for 7:30", "2026-12-26T07:30", "Alarm"), ("remind me to call mom at 5", "2026-12-26T17:00", "call mom"),
            ("rmnd me 2 cal mom @ 5", "2026-12-26T17:00", "cal mom"), ("set alarm for 6 30", "2026-12-26T06:30", "Alarm"), ("alarm at 6 15 pm", "2026-12-26T18:15", "Alarm"), ("remind me to sleep at 11", "2026-12-25T23:00", "sleep"),
        ] {
            let got = format!("{:?}", understand(s, &now));
            assert!(got.contains(when) && got.contains(&format!("text: {text:?}")), "{s}: {got}");
        }
        // Nothing to do with these.
        for s in ["play", "call me when it is done", "24/7", "555-1234", "i am hot", "what is love", "close the deal with ravi tomorrow at the office", "my phone is great", "stop the alarm"] {
            let i = understand(s, &now);
            assert!(!matches!(i, Intent::Do(crate::intent::Action::Say(_) | crate::intent::Action::Dial(_) | crate::intent::Action::Close(_) | crate::intent::Action::PhoneBattery | crate::intent::Action::Heat | crate::intent::Action::Remind { .. })), "{s}: {i:?}");
        }
    }
}
