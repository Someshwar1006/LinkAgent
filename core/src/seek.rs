//! Reads what somebody says about a file instead of its name: "the camera logs I downloaded last Tuesday", "latest pdf on
//! my phone", "photos from last week".
use jiff::civil::{Date, Weekday};
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Pdf,
    Document,
    Sheet,
    Slides,
    Photo,
    Screenshot,
    Video,
    Music,
    Archive,
    App,
    Folder,
}

impl Kind {
    pub fn ends(self) -> &'static [&'static str] {
        match self {
            Kind::Pdf => &["pdf"],
            Kind::Document => &["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "epub", "pages"],
            Kind::Sheet => &["xls", "xlsx", "ods", "csv"],
            Kind::Slides => &["ppt", "pptx", "odp", "key"],
            Kind::Photo | Kind::Screenshot => &["jpg", "jpeg", "png", "webp", "heic", "gif", "avif", "bmp"],
            Kind::Video => &["mp4", "mkv", "webm", "mov", "avi", "3gp", "m4v"],
            Kind::Music => &["mp3", "flac", "ogg", "opus", "wav", "m4a", "aac"],
            Kind::Archive => &["zip", "rar", "7z", "tar", "gz", "xz", "zst", "tgz", "bz2"],
            Kind::App => &["apk", "exe", "msi", "appimage", "deb", "rpm", "flatpakref", "iso"],
            Kind::Folder => &[],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Pdf => "PDF",
            Kind::Document => "document",
            Kind::Sheet => "spreadsheet",
            Kind::Slides => "presentation",
            Kind::Photo => "photo",
            Kind::Screenshot => "screenshot",
            Kind::Video => "video",
            Kind::Music => "song",
            Kind::Archive => "archive",
            Kind::App => "app file",
            Kind::Folder => "folder",
        }
    }

    pub fn of(w: &str) -> Option<Kind> {
        Some(match w {
            "pdf" | "pdfs" => Kind::Pdf,
            "document" | "documents" | "doc" | "docs" | "docx" => Kind::Document,
            "spreadsheet" | "spreadsheets" | "excel" | "xlsx" | "csv" => Kind::Sheet,
            "presentation" | "presentations" | "slides" | "ppt" | "pptx" | "powerpoint" => Kind::Slides,
            "photo" | "photos" | "picture" | "pictures" | "image" | "images" | "pic" | "pics" | "jpg" | "png" => Kind::Photo,
            "screenshot" | "screenshots" | "screnshot" => Kind::Screenshot,
            "video" | "videos" | "movie" | "movies" | "clip" | "clips" | "recording" | "recordings" => Kind::Video,
            "song" | "songs" | "mp3" | "audio" => Kind::Music,
            "zip" | "zips" | "archive" | "archives" | "rar" => Kind::Archive,
            "apk" | "apks" | "installer" | "installers" | "iso" => Kind::App,
            "folder" | "folders" | "directory" => Kind::Folder,
            _ => return None,
        })
    }
}

/// What is known about the file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    /// Has to be in its name, or in the name of its folder.
    pub words: Vec<String>,
    pub kind: Option<Kind>,
    /// Changed or downloaded between these, in seconds since 1970.
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// On the phone, not on the laptop.
    pub phone: bool,
    /// Only among the downloads.
    pub downloads: bool,
    /// One is wanted, the latest.
    pub newest: bool,
    /// Not the latest one but the largest.
    pub biggest: bool,
}

impl Query {
    pub fn of(words: &str) -> Query {
        Query { words: words.to_lowercase().split_whitespace().map(String::from).collect(), ..Query::default() }
    }

    /// Nothing at all to go by.
    pub fn empty(&self) -> bool {
        self.words.is_empty() && self.kind.is_none() && self.from.is_none() && !self.downloads
    }

    /// The same in words, for an answer: "PDF with "camera" in its name from last Tuesday".
    pub fn describe(&self) -> String {
        let mut s = String::new();
        if self.biggest {
            s.push_str("biggest ");
        } else if self.newest {
            s.push_str("latest ");
        }
        s.push_str(self.kind.map_or(if self.downloads { "download" } else { "file" }, Kind::name));
        if !self.words.is_empty() {
            s.push_str(&format!(" called \"{}\"", self.words.join(" ")));
        }
        if self.downloads && self.kind.is_some() {
            s.push_str(" among the downloads");
        }
        if self.phone {
            s.push_str(" on your phone");
        }
        s
    }

    /// How well a file fits. None if it does not. `path` is where it lies below the folder that is searched.
    pub fn score(&self, path: &str, at: i64) -> Option<i32> {
        let low = path.to_lowercase();
        let name = low.rsplit('/').next().unwrap_or(&low);
        let end = name.rsplit_once('.').map_or("", |e| e.1);
        if self.from.is_some_and(|f| at < f) || self.to.is_some_and(|t| at >= t) {
            return None;
        }
        match self.kind {
            Some(Kind::Folder) | None => {}
            Some(Kind::Screenshot) => {
                if !Kind::Photo.ends().contains(&end) || !low.contains("screenshot") && !low.contains("screen_") && !low.contains("bildschirmfoto") {
                    return None;
                }
            }
            Some(k) if !k.ends().contains(&end) => return None,
            Some(_) => {}
        }
        let mut n = 0;
        for w in &self.words {
            let one = |w: &str| {
                if parts(name).any(|p| p == w) { 12 } else if name.contains(w) { 9 } else if low.contains(w) { 4 } else { 0 }
            };
            // "logs" is also "log", and a "cv" may be called "resume".
            let same = SAME.iter().find(|l| l.contains(&w.as_str())).copied().unwrap_or(&[]);
            let single = w.strip_suffix('s').filter(|s| s.len() > 2);
            let best = one(w).max(single.map_or(0, one)).max(same.iter().map(|w| one(w) - 1).max().unwrap_or(0));
            if best <= 0 {
                return None;
            }
            n += best;
        }
        Some(n)
    }
}

/// Words for the same kind of paper.
const SAME: &[&[&str]] = &[
    &["cv", "resume", "résumé", "curriculum", "lebenslauf"],
    &["invoice", "bill", "receipt"],
    &["ticket", "boarding", "booking"],
    &["aadhaar", "aadhar", "adhar"],
    &["photo", "img", "image", "pic"],
];

fn parts(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty())
}

fn day(w: &str) -> Option<Weekday> {
    Some(match w {
        "monday" | "mon" => Weekday::Monday,
        "tuesday" | "tue" | "tues" => Weekday::Tuesday,
        "wednesday" | "wed" => Weekday::Wednesday,
        "thursday" | "thu" | "thurs" => Weekday::Thursday,
        "friday" | "fri" => Weekday::Friday,
        "saturday" | "sat" => Weekday::Saturday,
        "sunday" | "sun" => Weekday::Sunday,
        _ => return None,
    })
}

fn month(w: &str) -> Option<i8> {
    const M: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    M.iter().position(|m| *m == w || w.len() == 3 && *w != *"may" && m.starts_with(w)).map(|i| i as i8 + 1)
}

/// The days that are meant, from the first to the one after the last, and how many words say so.
fn span(t: &[&str], now: &Zoned) -> Option<(Date, Date, usize)> {
    let today = now.date();
    let ago = |n: i64| today.checked_sub(n.days()).unwrap_or(today);
    let next = |d: Date| d.checked_add(1.day()).unwrap_or(d);
    let monday = ago(today.weekday().to_monday_zero_offset() as i64);
    let first = today.first_of_month();
    let number = |w: &str| match w {
        "a" | "one" => Some(1),
        "two" | "couple" => Some(2),
        "few" | "three" => Some(3),
        w => w.parse::<i64>().ok().filter(|n| (1..1000).contains(n)),
    };
    let unit = |w: &str| match w {
        "day" | "days" => Some(1),
        "week" | "weeks" => Some(7),
        "month" | "months" => Some(30),
        _ => None,
    };
    Some(match t {
        ["today", ..] => (today, next(today), 1),
        ["tonight", ..] => (today, next(today), 1),
        ["yesterday", ..] => (ago(1), today, 1),
        ["this", "morning" | "evening" | "afternoon", ..] => (today, next(today), 2),
        ["last", "night", ..] => (ago(1), next(today), 2),
        ["this", "week", ..] => (monday, next(today), 2),
        ["last" | "past" | "previous", "week", ..] => (monday.checked_sub(7.days()).ok()?, monday, 2),
        ["this", "month", ..] => (first, next(today), 2),
        ["last" | "past" | "previous", "month", ..] => (first.checked_sub(1.month()).ok()?, first, 2),
        ["last" | "past", n, u, ..] if number(n).is_some() && unit(u).is_some() => (ago(number(n)? * unit(u)?), next(today), 3),
        [n, u, "ago" | "back", ..] if number(n).is_some() && unit(u).is_some() => {
            let (n, u) = (number(n)?, unit(u)?);
            // "two weeks ago" is not one certain day.
            let about = if u == 1 { 0 } else { u / 2 };
            (ago(n * u + about), next(ago(n * u - about)), 3)
        }
        ["last" | "previous" | "this", w, ..] if day(w).is_some() => {
            let d = before(today, day(w)?);
            (d, next(d), 2)
        }
        [w, ..] if day(w).is_some() => {
            let d = if today.weekday() == day(w)? { today } else { before(today, day(w)?) };
            (d, next(d), 1)
        }
        ["last", w, ..] if month(w).is_some() => (whole_month(today, month(w)?)?.0, whole_month(today, month(w)?)?.1, 2),
        [w, ..] if month(w).is_some() => (whole_month(today, month(w)?)?.0, whole_month(today, month(w)?)?.1, 1),
        _ => return None,
    })
}

/// The last such day before today.
fn before(today: Date, d: Weekday) -> Date {
    let back = (today.weekday().to_monday_zero_offset() - d.to_monday_zero_offset()).rem_euclid(7);
    today.checked_sub((if back == 0 { 7 } else { back as i64 }).days()).unwrap_or(today)
}

/// The last month of that name.
fn whole_month(today: Date, m: i8) -> Option<(Date, Date)> {
    let year = if m > today.month() { today.year() - 1 } else { today.year() };
    let first = Date::new(year, m, 1).ok()?;
    Some((first, first.checked_add(1.month()).ok()?))
}

const SMALL: &[&str] = &[
    "the", "my", "a", "an", "that", "i", "saved", "got", "made", "took", "have", "had", "from", "on", "in", "of", "at", "file", "files", "named", "called", "with", "name", "me",
    "please", "for", "to", "all", "any", "is", "are", "was", "were", "which", "where", "it", "ones", "one", "here", "there", "this", "some", "put", "received", "created",
    "edited", "changed", "worked", "somewhere", "about", "and", "just", "recently", "new", "added", "by", "stored", "sent", "make", "takes", "space", "we", "you", "can", "up", "out", "so", "or", "its", "it's", "thing", "things", "stuff", "do", "does", "havve", "hav", "did",
];

/// Reads the words that describe a file. `strong` tells whether they clearly mean one: a kind, a day, "file", the downloads.
pub fn read(raw: &[&str], t: &[&str], now: &Zoned) -> (Query, bool) {
    let mut q = Query::default();
    let mut strong = false;
    let mut i = 0;
    while i < t.len() {
        if let Some((from, to, n)) = span(&t[i..], now) {
            // "may" and "march" are also ordinary words, so they need "in" or "from" before them.
            let month_alone = n == 1 && month(t[i]).is_some();
            if !month_alone || i > 0 && matches!(t[i - 1], "in" | "from" | "of" | "since") {
                let start = |d: Date| now.with().date(d).hour(0).minute(0).second(0).subsec_nanosecond(0).build().map(|z| z.timestamp().as_second()).ok();
                (q.from, q.to) = (start(from), start(to));
                strong = true;
                i += n;
                continue;
            }
        }
        match t[i] {
            "phone" | "phone's" | "phones" | "mobile" => q.phone = true,
            "laptop" | "laptop's" | "computer" | "pc" => {}
            "latest" | "newest" | "last" | "recent" | "most" => q.newest = true,
            "biggest" | "largest" | "heaviest" => (q.newest, q.biggest, strong) = (true, true, true),
            "downloaded" | "download" | "downloads" | "downloading" => {
                q.downloads = true;
                strong = true;
            }
            "file" | "files" => strong = true,
            w if SMALL.contains(&w) => {}
            w if Kind::of(w).is_some() && q.kind.is_none() => {
                q.kind = Kind::of(w);
                strong = true;
            }
            // "report.pdf" is a name.
            w => {
                strong |= w.rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && (2..=4).contains(&b.len()) && b.chars().all(char::is_alphanumeric));
                let w = raw.get(i).map_or(w.to_string(), |r| r.to_lowercase().trim_matches([',', '?', '!', '"', '\'', '(', ')', ';']).trim_end_matches('.').to_string());
                q.words.push(w);
            }
        }
        i += 1;
    }
    (q, strong)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> (Query, bool) {
        let now: Zoned = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap(); // a Saturday
        let raw: Vec<&str> = s.split_whitespace().collect();
        let t: Vec<String> = raw.iter().map(|w| crate::intent::clean(w)).collect();
        read(&raw, &t.iter().map(String::as_str).collect::<Vec<_>>(), &now)
    }

    fn days(q: &Query) -> (String, String) {
        let d = |s: Option<i64>| s.map(|s| jiff::Timestamp::from_second(s).unwrap().in_tz("Asia/Kolkata").unwrap().strftime("%d.%m.%y").to_string()).unwrap_or_default();
        (d(q.from), d(q.to))
    }

    #[test]
    fn what_a_file_is_like() {
        let (a, strong) = q("the camera logs I downloaded last Tuesday");
        assert!(strong && a.downloads && a.words == ["camera", "logs"]);
        assert_eq!(days(&a), ("22.12.26".into(), "23.12.26".into()));
        let (a, _) = q("latest pdf on my phone");
        assert!(a.phone && a.newest && a.kind == Some(Kind::Pdf) && a.words.is_empty());
        assert_eq!(days(&q("photos from last week").0), ("14.12.26".into(), "21.12.26".into()));
        assert_eq!(days(&q("the invoice from november").0), ("01.11.26".into(), "01.12.26".into()));
        assert_eq!(days(&q("video from 3 days ago").0), ("23.12.26".into(), "24.12.26".into()));
        assert_eq!(q("may be the file").0.words, ["may", "be"]);
    }

    #[test]
    fn fits() {
        let (a, _) = q("camera logs");
        assert!(a.score("Downloads/camera_2.log", 0) > a.score("Downloads/camera/x.log", 0) && a.score("Downloads/camera.txt", 0).is_none());
        assert!(q("cv").0.score("Documents/My Resume.pdf", 0).is_some());
        assert!(q("screenshots").0.score("Pictures/Screenshots/Screenshot_2.png", 0).is_some() && q("screenshots").0.score("Pictures/cat.png", 0).is_none());
        let (a, _) = q("pdf from yesterday");
        assert!(a.score("a.pdf", a.from.unwrap()).is_some() && a.score("a.pdf", a.from.unwrap() - 1).is_none() && a.score("a.pdf", a.to.unwrap()).is_none());
    }
}
