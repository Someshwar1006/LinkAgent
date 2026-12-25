//! What matters in messages and mails, found by rules alone. Nothing here leaves the device, and nothing is guessed: what
//! does not clearly fit is left out.
use serde::{Deserialize, Serialize};

/// An amount in hundredths, with its currency as it is written in front of a number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Money {
    pub cents: i64,
    pub cur: String,
}

impl std::fmt::Display for Money {
    /// "Rs 1,20,450", with paise only if there are some.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let whole = (self.cents / 100).to_string();
        let (head, tail) = whole.split_at(whole.len().saturating_sub(3));
        // India counts in lakhs, the others in thousands.
        let step = if self.cur == "Rs" { 2 } else { 3 };
        let mut out = String::new();
        for (i, c) in head.chars().enumerate() {
            if i > 0 && (head.len() - i).is_multiple_of(step) {
                out.push(',');
            }
            out.push(c);
        }
        if !out.is_empty() {
            out.push(',');
        }
        let space = if self.cur.chars().all(|c| c.is_ascii_alphabetic()) { " " } else { "" };
        write!(f, "{}{space}{out}{tail}", self.cur)?;
        match self.cents % 100 {
            0 => Ok(()),
            n => write!(f, ".{n:02}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trip {
    Ordered,
    Shipped,
    /// It comes today.
    Out,
    Late,
    Delivered,
}

impl Trip {
    pub fn say(self) -> &'static str {
        match self {
            Trip::Ordered => "ordered",
            Trip::Shipped => "on its way",
            Trip::Out => "comes today",
            Trip::Late => "is late",
            Trip::Delivered => "was delivered",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Fact {
    Spent { money: Money, to: String },
    Got { money: Money, from: String },
    /// A bill, or something else that has a last day. `by` as it is written there.
    Due { money: Option<Money>, by: String },
    Parcel { trip: Trip },
    /// Somebody waits for an answer.
    Asks,
    Advert,
}

/// Lower case words, with what belongs to numbers kept in one piece.
fn words(s: &str) -> Vec<String> {
    let low = s.to_lowercase();
    low.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | '*' | '!' | ';' | '|' | '[' | ']'))
        .flat_map(|w| {
            // "Rs.450" and "₹450" are two words.
            let w = w.trim_matches(|c: char| matches!(c, ',' | '.' | ':' | '\'' | '-' | '/'));
            let cut = ["rs.", "rs", "inr", "₹", "$", "€", "£", "usd"].iter().find_map(|c| {
                let rest = w.strip_prefix(c)?.trim_start_matches(['.', ':']);
                rest.starts_with(|c: char| c.is_ascii_digit()).then(|| vec![c.trim_end_matches('.').to_string(), rest.to_string()])
            });
            cut.unwrap_or_else(|| vec![w.to_string()])
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn number(w: &str) -> Option<i64> {
    let w = w.trim_end_matches("/-").trim_end_matches(['.', ',', '-']);
    let (whole, part) = w.split_once('.').unwrap_or((w, ""));
    let whole: String = whole.chars().filter(|c| *c != ',').collect();
    if whole.is_empty() || whole.len() > 10 || part.len() > 2 || !whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let cents = match part.len() {
        0 => 0,
        1 => part.parse::<i64>().ok()? * 10,
        _ => part.parse().ok()?,
    };
    Some(whole.parse::<i64>().ok()? * 100 + cents)
}

/// The amounts, each with the number of its word.
fn amounts(w: &[String]) -> Vec<(usize, Money)> {
    let cur = |s: &str| match s {
        "rs" | "inr" | "₹" | "rupees" => Some("Rs"),
        "$" | "usd" => Some("$"),
        "€" | "eur" => Some("€"),
        "£" | "gbp" => Some("£"),
        _ => None,
    };
    let mut l = Vec::new();
    for (i, x) in w.iter().enumerate() {
        let Some(cents) = number(x).filter(|n| *n > 0) else { continue };
        let before = i.checked_sub(1).and_then(|j| cur(&w[j]));
        let after = w.get(i + 1).filter(|_| before.is_none()).and_then(|n| cur(n)).filter(|_| w[i + 1] == "rupees" || w[i + 1] == "rs");
        if let Some(c) = before.or(after) {
            l.push((i, Money { cents, cur: c.into() }));
        }
    }
    l
}

fn has(w: &[String], any: &[&str]) -> bool {
    any.iter().any(|a| phrase(w, a).is_some())
}

/// Where a phrase begins.
fn phrase(w: &[String], p: &str) -> Option<usize> {
    let p: Vec<&str> = p.split(' ').collect();
    w.windows(p.len()).position(|x| x.iter().zip(&p).all(|(a, b)| a == b))
}

const CODE: [&str; 6] = ["otp", "one time password", "one-time", "verification code", "passcode", "do not share"];
const OFFER: [&str; 26] = [
    "off", "sale", "offer", "offers", "deal", "deals", "coupon", "voucher", "pre-approved", "preapproved", "loan", "win", "unsubscribe",
    "shop now", "order now", "buy now", "apply now", "limited time", "free gift", "hurry", "discount", "lowest price", "explore", "upgrade now",
    "eligible", "flat",
];

/// Whether this only wants to sell something.
pub fn advert(text: &str, person: bool) -> bool {
    let w = words(text);
    if person || has(&w, &["debited", "credited", "delivered", "out for delivery", "shipped", "dispatched", "invoice", "due date"]) {
        return false;
    }
    let hits = OFFER.iter().filter(|o| phrase(&w, o).is_some()).count() + usize::from(text.contains("% ") && phrase(&w, "off").is_some());
    hits >= 2 || (hits == 1 && (text.contains('%') || has(&w, &["today only", "last chance", "ends tonight", "cashback"])))
}

/// To whom, from the original text, so that names keep their capitals.
fn name_after(text: &str, marks: &[&str]) -> String {
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return String::new();
    }
    for m in marks {
        let mut from = 0;
        while let Some(i) = low[from..].find(m).map(|i| from + i + m.len()) {
            from = i;
            let mut out: Vec<&str> = Vec::new();
            for w in text[i..].split_whitespace().take(5) {
                let bare = w.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '"' | '*'));
                let l = bare.to_lowercase();
                let stop = matches!(l.as_str(), "on" | "ref" | "refno" | "upi" | "via" | "for" | "from" | "using" | "if" | "not" | "your" | "avl" | "bal" | "is" | "has" | "was" | "and" | "at" | "to" | "dated" | "in" | "info" | "txn" | "by" | "through" | "with" | "rs" | "inr" | "you" | "a/c" | "ac" | "account" | "card" | "vpa" | "the" | "-" | "")
                    || l.starts_with("rs.") || l.starts_with('₹') || l.starts_with("xx") || l.starts_with("a/c") || (l.bytes().all(|b| b.is_ascii_digit() || b == b'-' || b == b'/') );
                if stop {
                    // "to VPA swiggy@icici" and "to your a/c": what follows may still be a name.
                    if out.is_empty() && matches!(l.as_str(), "vpa" | "the") {
                        continue;
                    }
                    break;
                }
                out.push(bare);
                if w.ends_with(['.', ',', ';', ')']) {
                    break;
                }
            }
            let name = out.join(" ");
            let name = name.split('@').next().unwrap_or_default().trim().to_string();
            if name.chars().any(|c| c.is_alphabetic()) && name.len() <= 40 {
                return tidy(&name);
            }
        }
    }
    String::new()
}

/// "SWIGGY LIMITED" is easier to read as "Swiggy Limited".
fn tidy(s: &str) -> String {
    if s.chars().any(|c| c.is_lowercase()) && !s.chars().all(|c| !c.is_uppercase()) {
        return s.into();
    }
    let one = |w: &str| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect())
    };
    s.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

fn money(text: &str, w: &[String]) -> Option<Fact> {
    if has(w, &CODE) || has(w, &["will be debited", "requested", "requests", "request", "declined", "failed", "not completed", "scheduled", "e-mandate", "min due", "total due", "amount due"]) {
        return None;
    }
    let all = amounts(w);
    // The balance is no payment.
    let real = all.iter().find(|(i, _)| !w[i.saturating_sub(4)..*i].iter().any(|x| matches!(x.as_str(), "bal" | "balance" | "avl" | "limit" | "lmt" | "available")))?;
    let near = |any: &[&str]| {
        any.iter().filter_map(|a| phrase(w, a)).map(|p| p.abs_diff(real.0)).min()
    };
    let out = near(&["debited", "spent", "paid", "withdrawn", "sent", "charged", "purchase", "payment of", "deducted", "debit", "transferred"]);
    let into = near(&["credited", "received", "refund", "refunded", "deposited", "paid you", "sent you", "credit", "added"]);
    let got = match (out, into) {
        _ if has(w, &["paid you", "sent you", "you received", "you've received", "refund", "refunded"]) => true,
        // "Your a/c is debited for Rs 50 and Ravi credited": yours comes first.
        (Some(_), Some(_)) => phrase(w, "credited").unwrap_or(usize::MAX) < phrase(w, "debited").unwrap_or(usize::MAX) && has(w, &["credited"]),
        (Some(_), None) => false,
        (None, Some(_)) => true,
        (None, None) => return None,
    };
    let money = real.1.clone();
    Some(if got {
        let mut from = name_after(text, &[" from ", " by "]);
        if from.is_empty() {
            from = ["paid you", "sent you"].iter().find_map(|m| text.to_lowercase().find(m).and_then(|i| text.get(..i))).map(|s| s.trim().to_string()).unwrap_or_default();
        }
        Fact::Got { money, from }
    } else {
        Fact::Spent { money, to: name_after(text, &[" at ", " to ", " towards ", " trf to ", "info: ", "; "]) }
    })
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// A day as it is written after "by", "on" or "due": "28 Dec", "tomorrow", "05-01-2027".
fn day(w: &[String]) -> Option<String> {
    let month = |s: &str| MONTHS.iter().any(|m| s.starts_with(m) && s.len() <= 9);
    let num = |s: &str| s.trim_end_matches(['s', 't', 'n', 'd', 'r', 'h']).parse::<u32>().is_ok_and(|n| (1..=31).contains(&n));
    let big = |s: &str| {
        let mut c = s.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect::<String>())
    };
    for (i, x) in w.iter().enumerate() {
        let next = w.get(i + 1).map(String::as_str).unwrap_or_default();
        if num(x) && month(next) {
            return Some(format!("{x} {}", big(next)));
        }
        if month(x) && num(next) {
            return Some(format!("{next} {}", big(x)));
        }
        let parts: Vec<&str> = x.split(['-', '/']).collect();
        if parts.len() >= 2 && parts.len() <= 3 && num(parts[0]) && (month(parts[1]) || (parts.len() == 3 && parts[1].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m)))) {
            return Some(if month(parts[1]) { format!("{} {}", parts[0], big(parts[1])) } else { x.clone() });
        }
    }
    ["today", "tonight", "tomorrow", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().find(|d| w.iter().any(|x| x == *d)).map(|d| d.to_string())
}

fn due(w: &[String], person: bool) -> Option<Fact> {
    if person || has(w, &CODE) || has(w, &["payment received", "thank you for your payment", "paid successfully", "has been paid", "debited"]) {
        return None;
    }
    let bill = has(w, &["due", "overdue", "due date", "last date", "bill", "expires", "expiring", "pay by", "renew", "emi", "recharge now"]);
    let clear = has(w, &["due", "overdue", "last date", "expires", "expiring", "pay by", "is ending"]);
    if !bill || !clear {
        return None;
    }
    let money = amounts(w).into_iter().next().map(|m| m.1);
    let by = day(w).unwrap_or_default();
    // "Due to the rain": neither an amount nor a day.
    (money.is_some() || !by.is_empty()).then_some(Fact::Due { money, by })
}

fn parcel(w: &[String], person: bool) -> Option<Fact> {
    if person || has(w, &CODE) {
        return None;
    }
    let thing = has(w, &["order", "parcel", "package", "shipment", "delivery", "item", "courier", "awb", "delivered", "shipped"]);
    let trip = if has(w, &["out for delivery", "arriving today", "delivered today", "delivery today", "will be delivered today", "is arriving today"]) && !has(w, &["has been delivered", "was delivered"]) {
        Trip::Out
    } else if has(w, &["delayed", "running late", "could not be delivered", "delivery attempt", "undelivered"]) {
        Trip::Late
    } else if has(w, &["has been delivered", "was delivered", "is delivered", "delivered"]) && !has(w, &["will be delivered", "to be delivered", "yet to be"]) {
        Trip::Delivered
    } else if has(w, &["shipped", "dispatched", "on the way", "on its way", "in transit", "picked up", "will be delivered", "arriving"]) {
        Trip::Shipped
    } else if has(w, &["order placed", "order confirmed", "order is confirmed", "order has been placed", "has been confirmed"]) {
        Trip::Ordered
    } else {
        return None;
    };
    thing.then_some(Fact::Parcel { trip })
}

/// Whether a person asks or wants something, in English or in Hindi written with Latin letters.
fn asks(text: &str, w: &[String]) -> bool {
    if text.trim_end().ends_with('?') || text.contains("? ") || text.contains("?\n") {
        return true;
    }
    const FIRST: [&str; 22] = [
        "are you", "can you", "could you", "will you", "would you", "did you", "do you", "have you", "when are", "when will", "where are", "where r",
        "where is", "what time", "what about", "how many", "how much", "should i", "shall i", "shall we", "r u", "wanna",
    ];
    const WANT: [&str; 32] = [
        "call me", "ring me", "text me", "let me know", "lmk", "send me", "please send", "pls send", "plz send", "please call", "pls call", "plz call",
        "please confirm", "pls confirm", "please reply", "pls reply", "reply asap", "get back to me", "waiting for your", "need your", "tell me",
        "call back", "call karo", "call karna", "phone karo", "bhej do", "bhej dena", "bhejo", "bata do", "batao", "bata dena", "le aana",
    ];
    const WORD: [&str; 14] = ["kab", "kahan", "kaha", "kidhar", "kyu", "kyun", "kaun", "kaise", "kitna", "kitne", "aoge", "aayega", "karoge", "chalega"];
    // Short words such as "ok" and "haha" never ask.
    w.len() > 1 && (FIRST.iter().any(|f| phrase(w, f) == Some(0) || phrase(w, f) == Some(1)) || has(w, &WANT) || w.iter().any(|x| WORD.contains(&x.as_str())))
}

/// Reads one message. `person`: it came from somebody who can be answered.
pub fn read(title: &str, text: &str, person: bool) -> Vec<Fact> {
    let both = format!("{title}. {text}");
    let (w, own) = (words(&both), words(text));
    if advert(&both, person) {
        return vec![Fact::Advert];
    }
    let mut l = Vec::new();
    // People write "I paid 500 to Ravi", too. Only banks and payment apps count.
    if !person {
        l.extend(money(text, &own).or_else(|| money(&both, &w)));
        if l.is_empty() {
            l.extend(due(&w, person));
        }
        if l.is_empty() {
            l.extend(parcel(&w, person));
        }
    } else if asks(text, &own) {
        l.push(Fact::Asks);
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(title: &str, text: &str, person: bool) -> String {
        let one = |f: &Fact| match f {
            Fact::Spent { money, to } => format!("spent {money} > {to}"),
            Fact::Got { money, from } => format!("got {money} < {from}"),
            Fact::Due { money, by } => format!("due {} by {by}", money.as_ref().map(|m| m.to_string()).unwrap_or_default()),
            Fact::Parcel { trip } => format!("parcel {}", trip.say()),
            Fact::Asks => "asks".into(),
            Fact::Advert => "advert".into(),
        };
        read(title, text, person).iter().map(one).collect::<Vec<_>>().join("; ")
    }

    #[test]
    fn banks_and_shops() {
        for (title, text, want) in [
            ("VM-HDFCBK", "Rs.450.00 debited from a/c XX1234 on 24-12-26 to VPA swiggy@icici (UPI Ref No 4353). Not you? Call 1800", "spent Rs 450 > Swiggy"),
            ("AX-ICICIB", "INR 1,299.50 spent on ICICI Bank Card XX9001 on 23-Dec-26 at AMAZON PAY. Avl Lmt: INR 45,000.00", "spent Rs 1,299.50 > Amazon Pay"),
            ("SBI", "Your A/C XXXXX5678 Debited INR 250.00 on 25/12/26 transferred to Ravi Kumar. Avl Balance INR 12,034.10", "spent Rs 250 > Ravi Kumar"),
            ("Google Pay", "You paid ₹80 to Chai Point", "spent Rs 80 > Chai Point"),
            ("Google Pay", "Asha Rao paid you ₹1,20,500.00", "got Rs 1,20,500 < Asha Rao"),
            ("SBI", "Rs 32000 credited to your a/c XX5678 on 01Dec from BRIGHTLINE PVT. Avl bal Rs 45,000", "got Rs 32,000 < Brightline Pvt"),
            ("Amazon", "Refund of Rs. 599 has been initiated to your card", "got Rs 599 < "),
            ("HDFC", "482913 is the OTP for your txn of Rs 5000 at FLIPKART. Do not share it", ""),
            ("PhonePe", "Ravi requested ₹500 from you", ""),
            ("HDFC", "Payment of Rs 700 at UBER declined", ""),
            ("Airtel", "Your bill of Rs 589 is due on 28 Dec. Pay now to avoid a late fee", "due Rs 589 by 28 Dec"),
            ("HDFC Card", "Total due Rs 12,400, due date 05-01-2027", "due Rs 12,400 by 05-01-2027"),
            ("Library", "Your books are due tomorrow", "due  by tomorrow"),
            ("News", "Trains late due to fog", ""),
            ("Amazon", "Out for delivery: your package with \"USB cable\" arrives today", "parcel comes today"),
            ("Flipkart", "Your order has been shipped and will be delivered by Monday", "parcel on its way"),
            ("Amazon", "Your parcel was delivered.", "parcel was delivered"),
            ("Myntra", "Flat 60% off on winter wear! Shop now", "advert"),
            ("Zomato", "50% off on your next order!", "advert"),
            ("Bajaj", "You are eligible for a pre-approved loan of Rs 5,00,000. Apply now", "advert"),
            ("YouTube", "New video: how trains work", ""),
        ] {
            assert_eq!(say(title, text, false), want, "{title}: {text}");
        }
    }

    #[test]
    fn people() {
        for (text, want) in [
            ("are you coming tomorrow", true),
            ("Haha nice", false),
            ("ok", false),
            ("bro kab aa raha hai", true),
            ("Please send me the report by 5", true),
            ("call me when free", true),
            ("papa ki dawai le aana aate time", true),
            ("reached home", false),
            ("the food was great", false),
            ("Tickets booked. Did you pay Ravi?", true),
            ("I paid 500 to Ravi", false),
            ("we saw what you did there", false),
        ] {
            assert_eq!(!say("Asha", text, true).is_empty(), want, "{text}");
        }
    }
}
