//! Reads sentences typed in a hurry: "plss tunr teh volme up", "hows my dowmalods", "spotfy opn", "musicpause".
//! Every word is put right towards the words that commands are made of, never ordinary words such as "look" or "clock".
//! What comes out still has to be a command as a whole, so a sentence about something else stays not understood.
use crate::intent::{self, Action, Intent};
use jiff::Zoned;
use std::collections::HashSet;
use std::sync::OnceLock;

/// What commands are made of.
const WORDS: &str = "shopping grocery automations messages parcel parcels package delivery spent spend spending expenses bills waiting reply missed summarize disturb notifications codes nudges automatic brightness screenshot clipboard reminders reminder remind downloads download downloading volume sound \
    battery restart reboot shutdown previous snooze finished finishes done complete laptop computer screen phone music song track \
    video next skip pause play playing resume continue stop cancel open launch start lock mute unmute louder quieter brighter \
    dimmer darker loud bright dark increase decrease raise lower reduce turn switch power sleep suspend undo find where show \
    what which running memory using check status progress going when after keep awake answer reject decline hang call alarm \
    listen listening microphone webcam camera send routines help forget copy maximum shut down off set make change file \
    how much long slow left on up me and take doing the please hotspot tethering automatic automatically \
    notification notifications notifs messages mails gmail email emails whatsapp instagram youtube alarm alarms timer cancel temperature temperatures temps \
    ringing reconnect connection connected connect latency uptime games model yourself monitor second build claude windows close folder documents pictures";

/// Only looked for in reminders, where names of people and things are not to be touched.
const TIMES: &str = "minutes minute hours hour seconds tomorrow tonight today morning evening afternoon noon midnight every \
    weekday weekdays monday tuesday wednesday thursday friday saturday sunday week half quarter";

/// Ordinary words that are close to one of the above, and meant as they are.
const PLAIN: &str = "a about above account add again age all alone along also always am an any app apple are area arm around art \
    as ask at away baby back bad bag ball band bank bar base bath be bear beat because bed been beer before being best bet better \
    big bike bill bird bit black block blow blue board boat body book boot born boss both bottle bottom bought box boy brain bread \
    break bring brother brought brown build burn bus business but butter button buy by cable cake came can candle car card care \
    case cash cast cat catch cause cell chair chance channel charge chart chat cheap cheese chess child choose church city class \
    clean clear click clock close clothes cloud club coat code coffee cold colour color come cook cool copper corn cost could count \
    course cover cow cream cross cry cup cut dad damn dance data date day dead deal dear deep desk did die dinner dirty dish do \
    doctor does dog doing dollar don't door doubt drama draw dream dress drink drive drop dry during each ear early earth east easy \
    eat edge egg eight else email end enough even ever evil exam eye face fact fall family far farm fast fat father fear feed feel \
    feet fell few field fight fill film final fine finger finish fire first fish fit five fix flat flight floor flower fly folder \
    follow food foot for force forest forgot form forward four free fresh friend from front fruit full fun funny game games garden \
    gate gave get gift girl give glad glass go goal god gold gone good got grass great green ground group grow guess gym had hair \
    half hall hand happy hard has hat hate have he head health hear heard heart heat heavy held hell hello her here hers hey hi hide \
    high hill him his hit hold hole holiday home hope horse hospital hot hotel house huge hundred hungry hurt i ice idea if in inch \
    into is it its job join joke juice jump just key keys kid kill kind king kiss kitchen knee knew know lady lake lamp land large \
    last late later laugh law lay lead learn least leave led leg less let letter level library lie life lift light lights like line \
    lion lip list little live local lone look looks lord lose lost lot love low luck lunch mad made magic mail main man many map mark \
    market match math matter may maybe meal mean meat meet men menu met metal mice might mile milk mind mine miss mom money monkey \
    month mood moon more most mother mouse mouth move movie much mum must my nail name near neck need never new news nice night nine \
    no noise none nor north nose not note nothing now number object ocean odd of offer office often oil old once one only or orange \
    order organise organize other our out over own pack page paid pain paint pair pan paper park part party pass past pasta path pay \
    pen people person pet photo pick picture piece pig pink pizza place plan plane plant plate player please plug poem point police \
    pool poor pop post pot pound pray present press pretty price print private problem project proud public pull push put queen \
    question quick quiet quit quite race radio rain ran rate reach read ready real reason red remain remote remove rent report rest \
    rice rich ride right ring rise river road rock role roll room rose round row rule run sad safe said sale salt same sand save saw \
    say scene school science scream sea seat second see seem seen self sell sense sent serve seven shade shake shall shape share \
    sharp she sheep sheet shelf shell shift shine ship shirt shoe shoes shop shore short shot should shoulder shout shower sick side \
    sight sign silent silver simple since sing sister sit six size skill skin sky sleeping sleepy slept small smart smell smile smoke \
    snake snow so soap soft some son soon sorry sort soul soup south space speak speed spell spend sphere spoon sport spot spring \
    staff stage stair stamp stand star state station stay steal steel steep stem step stick still stock stone stood store storm story \
    straight stream street strong stuck student study stuff such sugar suit summer sun sure swim swing table tail take talk tall task \
    taste tea teach team tear tell ten test text than thank that the their them then there these they thick thin thing think third \
    this those though three throw ticket tie tight till time tiny tip tired to together told ton too took tool top total touch tour \
    toward towel tower town toy trade train travel tree trick trip truck true trust truth try tub tube tune two type ugly uncle under \
    unit until us use usual valley value very view village visit voice vote wait wake walk wall want war warm was wash waste watch \
    water wave way we wear weather web wedding weight well went were west wet whale wheat wheel while white who whole why wide wife \
    wild will win wind window wine wing winter wire wise wish with woman wood word work world worry worse would write wrong yard year \
    yellow yes yet you young your zoo";

/// Written shorter or by ear, and what is meant.
const SHORT: &[(&str, &str)] = &[
    ("u", "you"), ("ur", "your"), ("r", "are"), ("teh", "the"), ("hte", "the"), ("taht", "that"), ("tht", "that"), ("dat", "that"),
    ("da", "the"), ("wat", "what"), ("wht", "what"), ("wut", "what"), ("whats", "what"), ("what's", "what"), ("wats", "what"),
    ("whts", "what"), ("wuts", "what"), ("hw", "how"), ("hows", "how"), ("how's", "how"), ("hws", "how"), ("wheres", "where"),
    ("where's", "where"), ("wer", "where"), ("n", "and"), ("&", "and"), ("vol", "volume"), ("bri", "brightness"), ("ss", "screenshot"),
    ("dl", "download"), ("dls", "downloads"), ("dwnld", "download"), ("dwnlds", "downloads"), ("lappy", "laptop"), ("lap", "laptop"),
    ("pc", "laptop"), ("fone", "phone"), ("fon", "phone"), ("ph", "phone"), ("mobile", "phone"), ("cellphone", "phone"),
    ("mob", "phone"), ("batt", "battery"), ("bat", "battery"), ("btry", "battery"), ("cam", "camera"), ("mic", "microphone"),
    ("snd", "sound"), ("audio", "sound"), ("max", "maximum"), ("pic", "picture"), ("wen", "when"), ("wn", "when"), ("aftr", "after"), ("trn", "turn"), ("dwn", "down"), ("vlm", "volume"), ("ply", "play"), ("proccesor", "processor"), ("cpu", "processor"),
    ("opn", "open"), ("nxt", "next"), ("prev", "previous"), ("plz", "please"), ("lod", "loud"), ("lower", "down"), ("reduce", "down"),
    ("decrease", "down"), ("increase", "up"), ("raise", "up"), ("higher", "up"), ("half", "50"), ("haf", "50"), ("full", "100"), ("ful", "100"), ("ram", "memory"),
    ("display", "screen"), ("monitor", "screen"), ("songs", "song"), ("dont", "don't"), ("y", "why"), ("lvl", "level"), ("sho", "show"), ("al", "all"), ("thats", "that"), ("that's", "that"),
];

const SHORT_TIMES: &[(&str, &str)] = &[
    ("tmrw", "tomorrow"), ("tmr", "tomorrow"), ("tmrow", "tomorrow"), ("tomo", "tomorrow"), ("2moro", "tomorrow"),
    ("2mrw", "tomorrow"), ("2morrow", "tomorrow"), ("tonite", "tonight"), ("2nite", "tonight"), ("tn", "tonight"), ("mrng", "morning"),
    ("evry", "every"), ("@", "at"), ("wkday", "weekday"), ("hrs", "hours"), ("mints", "minutes"), ("mnts", "minutes"),
];

/// Says nothing about what is wanted.
const FILLER: &str = "u ur sm sum please pls plz plis yo hey hi hello bro bruh dude man lol lmao haha hehe xd ok okay oh um uh so just like kindly \
    quickly quick fast asap rn now can could would will you i im i'm want wanna need gotta the my your a an to it its it's by percent \
    of is are for this that some bit little lil thx thanks thank actually here linkagent me got going doing still all";

/// The words of a command in any order, and how it is written properly.
const PHRASES: &[(&str, &str)] = &[
    ("lock screen", "lock"),
    ("find phone", "find my phone"), ("where phone", "find my phone"), ("ring phone", "find my phone"), ("lost phone", "find my phone"),
    ("phone where find", "find my phone"),
    ("mute phone", "mute my phone"), ("silence phone", "mute my phone"), ("phone silent", "mute my phone"), ("unmute phone", "unmute my phone"),
    ("stop alarm", "stop the alarm"), ("turn off alarm", "stop the alarm"), ("alarm off", "stop the alarm"), ("snooze alarm", "snooze"),
    ("answer call", "answer the call"), ("answer phone", "answer the call"), ("pick up phone", "answer the call"), ("pick up call", "answer the call"),
    ("reject call", "reject the call"), ("decline call", "reject the call"), ("cut call", "reject the call"), ("hang up", "reject the call"),
    ("listen phone", "listen to my phone"), ("stop listening", "stop listening"), ("stop listen", "stop listening"),
    ("play music", "play"), ("start music", "play"), ("music on", "play"), ("turn on music", "play"), ("play song", "play"), ("start song", "play"),
    ("resume music", "play"), ("resume song", "play"), ("continue music", "play"), ("continue playing", "play"), ("music", "play"),
    ("pause music", "pause"), ("stop music", "pause"), ("music off", "pause"), ("turn off music", "pause"), ("stop playing", "pause"),
    ("pause song", "pause"), ("stop song", "pause"), ("pause video", "pause"), ("stop video", "pause"), ("play video", "play"),
    ("next song", "next song"), ("skip song", "next song"), ("change song", "next song"), ("next music", "next song"), ("next track", "next song"),
    ("play next", "next song"), ("play next song", "next song"), ("skip track", "next song"), ("skip video", "next song"), ("next video", "next song"),
    ("previous song", "previous song"), ("last song", "previous song"), ("play previous", "previous song"), ("play previous song", "previous song"),
    ("previous track", "previous song"), ("previous video", "previous song"),
    ("what playing", "what's playing"), ("what song", "what's playing"), ("which song", "what's playing"), ("song name", "what's playing"),
    ("what song playing", "what's playing"), ("which song playing", "what's playing"),
    ("loud too", "quieter"), ("too loud", "quieter"), ("make quieter", "quieter"), ("less loud", "quieter"), ("sound down", "quieter"),
    ("turn sound down", "quieter"), ("make louder", "louder"), ("more loud", "louder"), ("make loud", "louder"), ("sound up", "louder"),
    ("turn sound up", "louder"), ("too quiet", "louder"), ("can't hear", "louder"), ("cant hear", "louder"), ("cannot hear", "louder"),
    ("volume make up", "louder"), ("volume make down", "quieter"), ("volume make louder", "louder"),
    ("too bright", "dimmer"), ("screen too bright", "dimmer"), ("dim screen", "dimmer"), ("make dimmer", "dimmer"), ("make darker", "dimmer"),
    ("screen dimmer", "dimmer"), ("screen darker", "dimmer"), ("make screen dimmer", "dimmer"), ("make screen darker", "dimmer"),
    ("less bright", "dimmer"), ("too dark", "brighter"), ("screen too dark", "brighter"), ("make brighter", "brighter"), ("make bright", "brighter"),
    ("screen brighter", "brighter"), ("make screen brighter", "brighter"), ("make screen bright", "brighter"), ("more bright", "brighter"),
    ("sound off", "mute"), ("turn off sound", "mute"), ("mute sound", "mute"), ("sound on", "unmute"), ("turn on sound", "unmute"), ("unmute sound", "unmute"),
    ("charging", "battery"), ("battery left", "battery"), ("how much battery", "battery"), ("how much battery left", "battery"), ("battery how", "battery"),
    ("battery percentage", "battery"), ("what battery", "battery"), ("show battery", "battery"), ("check battery", "battery"), ("charge left", "battery"),
    ("show screen", "show my screen"), ("see screen", "show my screen"), ("what on screen", "show my screen"), ("screen picture", "show my screen"),
    ("send screen", "show my screen"), ("show what on screen", "show my screen"), ("check screen", "show my screen"),
    ("take screenshot", "take a screenshot"), ("take screen shot", "take a screenshot"), ("screen shot", "take a screenshot"),
    ("show reminders", "reminders"), ("what reminders", "reminders"), ("list reminders", "reminders"), ("check reminders", "reminders"),
    ("have reminders what", "reminders"),
    ("how download", "downloads"), ("show download", "downloads"), ("check download", "downloads"), ("download status", "downloads"),
    ("download progress", "downloads"), ("download done", "downloads"), ("download finished", "downloads"), ("download complete", "downloads"),
    ("how long download", "downloads"), ("how much download", "downloads"), ("how much download left", "downloads"), ("how long download left", "downloads"),
    ("what download", "downloads"), ("download left", "downloads"), ("how much download done", "downloads"), ("how far download", "downloads"),
    ("when download done", "downloads"), ("when download finished", "downloads"), ("download over", "downloads"), ("download yet done", "downloads"),
    ("pause download", "pause the download"), ("hold download", "pause the download"), ("resume download", "resume the download"),
    ("continue download", "resume the download"), ("cancel download", "cancel the download"), ("stop download", "cancel the download"),
    ("shut down", "shut down"), ("turn off", "shut down"), ("switch off", "shut down"), ("power off", "shut down"), ("off", "shut down"),
    ("go sleep", "sleep"), ("put sleep", "sleep"), ("turn on again off", "restart"), ("restart", "restart"),
    ("shut down when download done", "shut down when the download is done"), ("shut down after download", "shut down when the download is done"),
    ("shut down when done", "shut down when the download is done"), ("shut down when download finished", "shut down when the download is done"),
    ("turn off when download done", "shut down when the download is done"), ("turn off after download", "shut down when the download is done"),
    ("turn off when done", "shut down when the download is done"), ("switch off when download done", "shut down when the download is done"),
    ("shut down when download complete", "shut down when the download is done"), ("shut down after download done", "shut down when the download is done"),
    ("sleep when download done", "sleep when the download is done"), ("sleep after download", "sleep when the download is done"),
    ("sleep when done", "sleep when the download is done"), ("sleep when download finished", "sleep when the download is done"),
    ("keep on", "keep it on"), ("stay on", "keep it on"), ("stay awake", "keep it on"), ("keep awake", "keep it on"), ("don't shut down", "keep it on"),
    ("don't turn off", "keep it on"), ("don't sleep", "keep it on"),
    ("show clipboard", "clipboard"), ("copy clipboard", "clipboard"), ("send clipboard phone", "clipboard"), ("what clipboard", "clipboard"),
    ("what running", "what's running"), ("show running", "what's running"), ("what open", "what's running"), ("what using memory", "why is my laptop slow"),
    ("why slow", "why is my laptop slow"), ("slow why", "why is my laptop slow"), ("so slow why", "why is my laptop slow"), ("memory", "how much memory is free"),
    ("webcam", "webcam"), ("use phone camera", "webcam"), ("phone camera", "webcam"), ("phone webcam", "webcam"), ("use phone webcam", "webcam"),
    ("open phone camera", "webcam"), ("open webcam", "webcam"), ("start webcam", "webcam"),
    ("can't hear anything", "louder"), ("cant hear anything", "louder"), ("cannot hear anything", "louder"), ("play last song again", "previous song"), ("play last song", "previous song"),
    ("cancel shut down", "keep it on"), ("stop shut down", "keep it on"), ("abort shut down", "keep it on"), ("cancel shutdown", "keep it on"), ("stop shutdown", "keep it on"), ("don't restart", "keep it on"),
    ("stop notifications", "do not disturb"), ("what copy", "clipboard"), ("send clipboard", "clipboard"), ("copy clipboard phone", "clipboard"), ("what play", "what's playing"),
    ("how long till done", "downloads"), ("how long until done", "downloads"), ("disk", "disk space"), ("disk 100", "disk space"),
    ("what do", "help"), ("what help", "help"), ("undo", "undo"),
    ("turn up", "louder"), ("turn down", "quieter"), ("how loud", "volume"), ("silence", "mute"), ("silence laptop", "mute"), ("silent", "mute"),
    ("turn sound back on", "unmute"), ("sound back on", "unmute"), ("next one", "next song"), ("play next one", "next song"), ("keep playing", "play"),
    ("make laptop ring", "ring my laptop"), ("ring laptop", "ring my laptop"), ("dismiss", "stop ringing"), ("dismiss alarm", "stop ringing"),
    ("request screen", "show my screen"), ("let see screen", "show my screen"), ("get screen", "show my screen"), ("what in clipboard", "clipboard"),
    ("what slowing", "why is my laptop slow"), ("what slowing down", "why is my laptop slow"), ("play phone on laptop speakers", "play my phone's sound here"),
    ("play phone on speakers", "play my phone's sound here"), ("phone on laptop speakers", "play my phone's sound here"),
];

/// Looser: one word of each group has to be there, and besides them only the words that follow. The first one that fits counts.
const RULES: &[(&str, &str, &str)] = &[
    ("shut|turn|switch|power when|after|once download|downloads|downloading|done|finished|complete", "down off done finished finish finishes complete download downloads downloading over laptop", "shut down when the download is done"),
    ("sleep when|after|once download|downloads|downloading|done|finished|complete", "go put done finished finish finishes complete download downloads downloading over laptop", "sleep when the download is done"),
    ("download", "how what which show check see status progress done finished complete yet when left long much far over at time remaining percentage any have do running", "downloads"),
    ("space|disk|storage|ssd|hdd", "how much left free full 100 on do have what show check space disk is my the drive hard ssd laptop pc here still any", "disk space"),
    ("drive full|100|space|left|free", "how much is my the on do have what show check hard disk laptop pc here still any", "disk space"),
    ("quieter make|more", "everything sound volume bit", "quieter"),
    ("louder make|more", "everything sound volume bit", "louder"),
    ("battery|charge|charging", "how what show check see much left percentage level status at remaining life do have", "battery"),
    ("reminders", "what which show list check see any do have when next left", "reminders"),
    ("screenshot|picture send|show|give|get", "screen take", "show my screen"),
    ("screenshot|capture", "take get new screen shoot", "take a screenshot"),
    ("screen show|see|send|what|check|give|picture", "on picture photo happening at view", "show my screen"),
    ("running|open what|which|show|list|check", "app program things window do have on at", "what's running"),
    ("memory what|who|which|why|show|check|how", "using use eating eat taking take hogging much full app program up", "why is my laptop slow"),
    ("processor what|who|which|why|show|check|how", "using use eating eat taking take hogging much 100 app program busy high", "why is my laptop slow"),
    ("slow why", "too very being running", "why is my laptop slow"),
    ("phone find|where|ring|lost|locate|lose", "at gone see can't cant make sound did put leave left last", "find my phone"),
    ("phone mute|silence|silent", "make put on set mode", "mute my phone"),
    ("call hang|reject|decline|cut|end", "up off phone", "reject the call"),
    ("call|phone answer|pick|accept", "up call phone take", "answer the call"),
    ("alarm stop|off|silence|dismiss|shut", "turn switch up phone ringing", "stop the alarm"),
    ("song|music|video|playing next|skip|change", "play switch go", "next song"),
    ("song|music|video previous|last|back", "play go one", "previous song"),
    ("song|playing what|which|name", "title music called on", "what's playing"),
    ("song|music|playing|video pause|stop|off", "turn switch shut", "pause"),
    ("song|music|video play|start|on|resume|continue", "turn put again", "play"),
    ("bright too", "screen", "dimmer"),
    ("dark too", "screen", "brighter"),
    ("dimmer|darker|dim screen|make|more", "make more screen", "dimmer"),
    ("brighter screen|make|more", "make more screen", "brighter"),
    ("keep|stay on|awake", "", "keep it on"),
    ("camera|webcam phone|use|open|start", "as show on turn phone open", "webcam"),
];

/// Meant only for the laptop itself, not for something on it.
const DEVICE: [&str; 2] = ["laptop", "computer"];
const OPEN: [&str; 3] = ["open", "launch", "start"];

/// The lists above, to look words up quickly.
struct Known {
    words: HashSet<&'static str>,
    times: HashSet<&'static str>,
    plain: HashSet<&'static str>,
    filler: HashSet<&'static str>,
    /// "pls" for "plss" and "plsss".
    drawn_out: HashSet<String>,
    /// The words of each phrase, in the order of the alphabet.
    bags: Vec<Vec<&'static str>>,
}

fn known() -> &'static Known {
    static K: OnceLock<Known> = OnceLock::new();
    K.get_or_init(|| {
        let set = |l: &'static str| l.split_ascii_whitespace().collect::<HashSet<_>>();
        Known {
            words: {
                let phrases = PHRASES.iter().flat_map(|p| p.0.split(' '));
                let rules = RULES.iter().flat_map(|r| r.0.split([' ', '|']).chain(r.1.split_ascii_whitespace()));
                set(WORDS).into_iter().chain(phrases).chain(rules).filter(|w| w.len() > 1).collect()
            },
            times: set(TIMES),
            plain: set(PLAIN),
            filler: set(FILLER),
            drawn_out: FILLER.split_ascii_whitespace().filter(|f| f.len() > 1).map(squash).collect(),
            bags: PHRASES.iter().map(|(b, _)| bag(b.split(' '))).collect(),
        }
    })
}

/// Whether two letters are next to each other on the keyboard.
fn neighbours(a: char, b: char) -> bool {
    const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
    let at = |c: char| ROWS.iter().enumerate().find_map(|(y, r)| r.find(c).map(|x| (x as f32 + y as f32 * 0.4, y as f32)));
    let (Some(a), Some(b)) = (at(a), at(b)) else { return false };
    (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0
}

/// How badly `typed` misses `want`. Swapped letters, a slip to the next key, double letters and left out vowels count
/// less than a wrong letter.
pub fn slip(typed: &str, want: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), want.chars().collect());
    let vowel = |c: char| "aeiouy".contains(c);
    let extra = |i: usize| if i > 0 && a[i] == a[i - 1] { 0.3 } else { 0.8 };
    let missing = |j: usize| if j > 0 && b[j] == b[j - 1] { 0.3 } else if vowel(b[j]) { 0.6 } else { 0.9 };
    // Row by row, in one piece: this runs for every word against every command word.
    let row = b.len() + 1;
    let mut d = vec![0f32; row * (a.len() + 1)];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            if i + j == 0 {
                continue;
            }
            let mut best = f32::MAX;
            if i > 0 {
                best = best.min(d[(i - 1) * row + j] + extra(i - 1));
            }
            if j > 0 {
                best = best.min(d[i * row + j - 1] + missing(j - 1));
            }
            if i > 0 && j > 0 {
                let (x, y) = (a[i - 1], b[j - 1]);
                let swap = if x == y { 0.0 } else if neighbours(x, y) || vowel(x) && vowel(y) { 0.6 } else { 1.0 };
                best = best.min(d[(i - 1) * row + j - 1] + swap);
            }
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] && a[i - 1] != a[i - 2] {
                best = best.min(d[(i - 2) * row + j - 2] + 0.6);
            }
            d[i * row + j] = best;
        }
    }
    // People rarely miss the first letter.
    let first = a.first() != b.first() && !(a.len() > 1 && b.len() > 1 && a[0] == b[1] && a[1] == b[0]);
    d[a.len() * row + b.len()] + if first { 0.4 } else { 0.0 }
}

/// How much a word of this length may be off.
fn allowed(want: &str) -> f32 {
    match want.len() {
        0..=2 => 0.35,
        3 => 0.6,
        4 => 0.95,
        5 => 1.3,
        6 => 1.8,
        7 => 2.0,
        _ => 2.7,
    }
}

/// Whether a whole name of the user's, such as "movie mode", was meant.
pub fn close(typed: &str, want: &str) -> bool {
    typed == want || want.len() >= 5 && slip(typed, want) <= (0.17 * want.len() as f32).min(2.5)
}

/// "plsss" as "pls".
pub fn squash(w: &str) -> String {
    let mut out = String::new();
    for c in w.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

pub(crate) fn filler(w: &str) -> bool {
    let k = known();
    k.filler.contains(w) || w.len() > 2 && !k.plain.contains(w) && !k.words.contains(w) && k.drawn_out.contains(&squash(w))
}

fn short(w: &str, list: &[(&'static str, &'static str)]) -> Option<&'static str> {
    list.iter().find(|s| s.0 == w).map(|s| s.1)
}

/// What a word may have been meant to be, the likeliest first.
fn meant(w: &str, list: &HashSet<&'static str>) -> Vec<(String, f32)> {
    if list.contains(w) || known().plain.contains(w) || filler(w) || w.parse::<f32>().is_ok() {
        return vec![(w.into(), 0.0)];
    }
    let mut out: Vec<(String, f32)> = list
        .iter()
        .filter(|x| x.len().abs_diff(w.len()) <= 3)
        .map(|x| (x.to_string(), slip(w, x)))
        .filter(|(x, s)| *s <= allowed(x))
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(3);
    // Perhaps it is a name after all.
    out.push((w.into(), if out.is_empty() { 0.0 } else { 1.5 }));
    out
}

/// "volumeup" as "volume up", and "down load" as one word.
fn cut_and_join(words: Vec<String>) -> Vec<String> {
    let k = known();
    let word = |w: &str| k.words.contains(w);
    let mut out: Vec<String> = Vec::new();
    for w in words {
        if let Some(l) = out.last() {
            let one = format!("{l}{w}");
            if one.len() >= 6 && word(&one) && !(word(l) && word(&w)) {
                *out.last_mut().unwrap() = one;
                continue;
            }
        }
        if word(&w) || k.plain.contains(w.as_str()) || filler(&w) || short(&w, SHORT).is_some() {
            out.push(w);
            continue;
        }
        let near = meant(&w, &k.words).len() > 1;
        let cut = (2..w.len().saturating_sub(1)).filter(|i| w.is_char_boundary(*i)).map(|i| w.split_at(i)).find(|(a, b)| {
            word(a) && (word(b) || b.parse::<u32>().is_ok() || b.len() > 1 && filler(b)) || a.len() > 2 && filler(a) && word(b)
        });
        let glued = OPEN.iter().find_map(|o| w.strip_prefix(o)).filter(|r| r.len() >= 3);
        match (cut, glued) {
            (Some((a, b)), _) => out.extend([a.to_string(), b.to_string()]),
            (_, Some(rest)) if !near => out.extend([w[..w.len() - rest.len()].to_string(), rest.to_string()]),
            _ => out.push(w),
        }
    }
    out
}

/// "trun of" is off, and "volum 2 60" means to 60.
fn small_words(words: Vec<String>) -> Vec<String> {
    let number = |w: Option<&String>| w.is_some_and(|w| w.parse::<u32>().is_ok());
    let turns = |w: &String| ["turn", "switch", "power"].iter().any(|x| slip(w, x) <= 0.9);
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        match w.as_str() {
            "2" | "two" | "too" | "4" if i > 0 && number(words.get(i + 1)) => {}
            "of" if out.last().is_some_and(turns) => out.push("off".into()),
            _ => out.push(w.clone()),
        }
    }
    out
}

/// Whether a reminder's text begins with a mistyped time, as in "tomorrow mornig to call".
pub(crate) fn late_time(text: &str) -> bool {
    let w = intent::clean(text.split_whitespace().next().unwrap_or_default());
    let k = known();
    !k.words.contains(w.as_str()) && !k.times.contains(w.as_str()) && w.len() > 3 && meant(&w, &k.times).len() > 1
}

/// One word for things that mean the same here.
fn same(w: &str) -> &str {
    match w {
        "downloads" | "downloading" => "download",
        "finishes" => "finished",
        "reboot" => "restart",
        "suspend" => "sleep",
        "launch" => "open",
        "reminder" => "reminders",
        "track" => "song",
        "apps" | "application" | "applications" => "app",
        "programs" | "programmes" => "program",
        "windows" => "window",
        "photo" | "image" | "pic" => "picture",
        "percent" => "percentage",
        "accept" => "answer",
        w => w,
    }
}

fn bag<'a>(words: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut b: Vec<&str> = words.flat_map(|w| if w == "shutdown" { vec!["shut", "down"] } else { vec![same(w)] }).collect();
    b.sort_unstable();
    b
}

fn proper(say: &str, now: &Zoned) -> Option<Action> {
    match intent::strict(say, now) {
        Intent::Do(a) => Some(a),
        _ => None,
    }
}

/// What the words of a sentence say, whatever their order.
fn phrase(words: &[&str], now: &Zoned) -> Option<(String, Action)> {
    let key: Vec<&str> = words.iter().copied().filter(|w| !DEVICE.contains(w)).collect();
    let named = key.len() < words.len();
    if key.contains(&"clipboard") && named || key.is_empty() {
        return None;
    }
    let mine = bag(key.iter().copied());
    // "off" and "music" alone are too little to go by.
    let alone = |b: &str| matches!(b, "off" | "turn off" | "switch off" | "memory" | "music");
    let exact = PHRASES.iter().zip(&known().bags).find(|((b, _), bag)| **bag == mine && (named || !alone(b))).map(|(p, _)| p.1);
    let fits = |(groups, more, _): &&(&str, &str, &str)| {
        let hits = |g: &str| mine.iter().any(|w| g.split('|').any(|x| x == *w));
        let part = |w: &str| groups.split([' ', '|']).chain(more.split_ascii_whitespace()).any(|x| x == w);
        groups.split(' ').all(hits) && mine.iter().all(|w| part(w))
    };
    // One word alone is a phrase or nothing.
    let say = exact.or_else(|| RULES.iter().filter(|_| mine.len() > 1).find(fits).map(|r| r.2))?;
    Some((say.to_string(), proper(say, now)?))
}

/// "opn spotfy pls", "spotfy opn"
fn open(raw: &[&str]) -> Option<(String, Action)> {
    let tidy = |w: &str| intent::clean(w);
    let words: Vec<String> = raw.iter().map(|w| tidy(w)).filter(|w| !w.is_empty()).collect();
    let is = |w: &String| OPEN.contains(&w.as_str()) || short(w, SHORT) == Some("open") || !known().plain.contains(w.as_str()) && slip(w, "open") <= 0.95;
    let start = words.iter().position(|w| !filler(w))?;
    let end = words.iter().rposition(|w| !filler(w))? + 1;
    let words = &words[start..end];
    let name = match (words.first().is_some_and(is), words.last().is_some_and(is)) {
        (true, _) => &words[1..],
        (_, true) => &words[..words.len() - 1],
        _ => return None,
    };
    let name: Vec<&str> = name.iter().map(String::as_str).filter(|w| !matches!(*w, "the" | "my" | "up" | "app") && !filler(w)).collect();
    if name.is_empty() || name.len() > 5 {
        return None;
    }
    let name = name.join(" ");
    Some((format!("open {name}"), Action::Open(name)))
}

/// "rmeind me tmrw 9am 2 pay rent". Only the word itself and the times are put right; the text stays as it was typed.
fn remind(raw: &[&str], now: &Zoned) -> Option<(String, Action)> {
    let low: Vec<String> = raw.iter().map(|w| intent::clean(w)).collect();
    let is = |w: &String| matches!(w.as_str(), "rmnd" | "rmd" | "remnd" | "rmind") || ["remind", "reminder", "remindme"].iter().any(|x| !known().plain.contains(w.as_str()) && slip(w, x) <= 1.8);
    let at = low.iter().take(5).position(is)?;
    if !low[..at].iter().all(|w| filler(w) || matches!(w.as_str(), "set" | "add" | "create" | "make" | "new")) {
        return None;
    }
    let mut from = at + 1;
    from += usize::from(low.get(from).is_some_and(|w| matches!(squash(w).as_str(), "me" | "em" | "m")));
    // "remind me 2 call mum", but not "remind me 2 minutes before".
    let unit = |w: &String| ["min", "hour", "hr", "h", "day", "week", "sec", "pm", "am"].iter().any(|u| w.starts_with(u));
    from += usize::from(low.get(from).is_some_and(|w| w == "2") && low.get(from + 1).is_some_and(|w| !unit(w)));
    let (raw, low) = (&raw[from..], &low[from..]);
    let first: Vec<&str> = low.iter().map(|w| short(w, SHORT_TIMES).unwrap_or(w)).collect();
    let best: Vec<String> = first
        .iter()
        .map(|w| if known().words.contains(w) { w.to_string() } else { meant(w, &known().times).swap_remove(0).0 })
        .collect();
    let second: Vec<&str> = best.iter().map(String::as_str).collect();
    let read = |t: &[&str]| match intent::remind(raw, t, now) {
        Intent::Do(Action::Remind { when, text }) => Some((when, text)),
        _ => None,
    };
    let found = match read(&first) {
        Some((when, text)) if late_time(&text) => read(&second).or(Some((when, text))),
        None => read(&second),
        found => found,
    };
    found.map(|(when, text)| (String::new(), Action::Remind { when, text }))
}

/// An ordinary word, which is no name of a program.
/// "strt" is "start".
pub(crate) fn whole(w: &str) -> Option<&'static str> {
    short(w, SHORT)
}

pub(crate) fn plain(w: &str) -> bool {
    known().plain.contains(w) || known().words.contains(w)
}

/// Means something here or anywhere, so it is not a name with a typo.
pub(crate) fn known_word(w: &str) -> bool {
    plain(w) || filler(w) || short(w, SHORT).is_some()
}

/// What a sentence that is no proper command was probably meant to be: how it is written, and what it does.
/// The number says how much had to be put right.
pub fn guess(input: &str, now: &Zoned) -> Option<(String, Action, f32)> {
    if input.len() < 300 {
        let words: Vec<String> = input.split_whitespace().map(intent::clean).filter(|w| !w.is_empty()).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).filter(|w| !matches!(*w, "pls" | "plz" | "bro" | "lol" | "hey")).collect();
        if let Some(found) = crate::programs::read(&words, now, false) {
            return Some(found);
        }
    }
    guess_general(input, now)
}

/// The same, without looking for the name of a program.
pub(crate) fn guess_general(input: &str, now: &Zoned) -> Option<(String, Action, f32)> {
    let raw: Vec<&str> = input.split_whitespace().collect();
    if input.len() > 300 || raw.is_empty() || raw.len() > 24 {
        return None;
    }
    if let Some((say, a)) = remind(&raw, now) {
        return Some((say, a, 0.0));
    }
    let words: Vec<String> = raw.iter().map(|w| intent::clean(w)).filter(|w| !w.is_empty()).collect();
    let mut all: Vec<(Vec<String>, f32)> = vec![(Vec::new(), 0.0)];
    let words = small_words(cut_and_join(words));
    // "rewind half a minute" is about time, "volume half" is not.
    let time = |w: &String| matches!(w.as_str(), "min" | "mins" | "minute" | "minutes" | "hour" | "hr" | "hours" | "sec" | "second");
    let timed = words.iter().any(time);
    for w in words {
        let options = match short(&w, SHORT).filter(|_| !(timed && w == "half")) {
            Some(s) => vec![(s.to_string(), 0.1)],
            None => meant(&w, &known().words),
        };
        let mut next: Vec<_> = Vec::with_capacity(all.len() * options.len());
        for (l, c) in &all {
            next.extend(options.iter().map(|(o, x)| ([l.as_slice(), std::slice::from_ref(o)].concat(), c + x)));
        }
        next.sort_by(|a, b| a.1.total_cmp(&b.1));
        next.truncate(12);
        all = next;
    }
    let found = all.iter().find_map(|(l, cost)| {
        let words: Vec<&str> = l.iter().map(String::as_str).filter(|w| !filler(w)).collect();
        if words.is_empty() {
            return None;
        }
        let whole: Vec<&str> = l.iter().map(String::as_str).collect();
        let bare: Vec<&str> = words.iter().copied().filter(|w| !DEVICE.contains(w) && *w != "screen").collect();
        let set = bare.iter().any(|w| matches!(*w, "volume" | "brightness"));
        phrase(&words, now)
            .or_else(|| {
                [Some(&whole), Some(&words), set.then_some(&bare)].into_iter().flatten().find_map(|t| match intent::simple(t) {
                    Intent::Do(a) => Some((t.join(" "), a)),
                    _ => None,
                })
                .or_else(|| match crate::asks::read(&whole, &whole, now) {
                    Some(Intent::Do(a)) if !crate::asks::wordy(&a) => Some((whole.join(" "), a)),
                    _ => None,
                })
            })
            .map(|(say, a)| (say, a, *cost))
    });
    found.or_else(|| {
        let cut = cut_and_join(raw.iter().map(|w| intent::clean(w)).collect());
        open(&cut.iter().map(String::as_str).collect::<Vec<_>>()).map(|(say, a)| (say, a, 0.5))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeparse::When;

    fn p(s: &str) -> String {
        let now: Zoned = "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap();
        match intent::understand(s, &now) {
            Intent::Do(Action::Remind { when: When::At(z), text }) => format!("{} | {text}", z.strftime("%d %H:%M")),
            Intent::Do(a) => format!("{a:?}"),
            Intent::Maybe(say, _) => format!("maybe {say}"),
            Intent::Ask(q) => format!("ask: {q}"),
            Intent::Unknown => "unknown".into(),
        }
    }

    #[test]
    fn typed_in_a_hurry() {
        let all = [
            ("plss tunr teh volme up lol", "VolumeStep(10)"),
            ("vol 40", "VolumeSet(40)"),
            ("40 volum", "VolumeSet(40)"),
            ("volumeup", "VolumeStep(10)"),
            ("tunr dwon the vloume by 20", "VolumeStep(-20)"),
            ("volume ful", "VolumeSet(100)"),
            ("its too loud bro", "VolumeStep(-10)"),
            ("i cant hear", "VolumeStep(10)"),
            ("make it loudr", "VolumeStep(10)"),
            ("brigtnes haf", "BrightnessSet(50)"),
            ("briteness 30", "BrightnessSet(30)"),
            ("sreen is too brigt", "BrightnessStep(-10)"),
            ("puase teh musci", "Media(Pause)"),
            ("musicpause", "Media(Pause)"),
            ("stpo the msuic", "Media(Pause)"),
            ("nxt sogn plz", "Media(Next)"),
            ("skp this song", "Media(Next)"),
            ("wats plyaing", "Media(Now)"),
            ("wich song is this", "Media(Now)"),
            ("hows my dowmalods", "Jobs"),
            ("hows my dowmalod going", "Jobs"),
            ("is my donwload doen yet", "Jobs"),
            ("down load status", "Jobs"),
            ("puase my downlaod", r#"Job(Pause, "")"#),
            ("shwo my lapto scren", "Screen"),
            ("whats on teh screeen", "Screen"),
            ("tkae a screnshoot", "Screenshot"),
            ("wher is my phoen", "Phone(Find)"),
            ("fnd my fone", "Phone(Find)"),
            ("mtue my phone", "Phone(Mute)"),
            ("lokc teh laptop", "Lock"),
            ("lcok", "Lock"),
            ("batery lvl", "Battery"),
            ("how much battry left", "Battery"),
            ("y is my laptop so slow", "Vital(Busy)"),
            ("why is my lapto so slwo", "Vital(Busy)"),
            ("opn spotfy", r#"Open("spotfy")"#),
            ("spotfy opn pls", r#"Open("spotfy")"#),
            ("can u opne up chorme for me", r#"Open("chorme")"#),
            ("openspotify", r#"Open("spotify")"#),
            ("open spotify for me lol", r#"Open("spotify")"#),
            ("shutdwon", "Power(Shutdown)"),
            ("tunr off teh lapto", "Power(Shutdown)"),
            ("resatrt pc", "Power(Restart)"),
            ("remnd me in 10 mints to cal mom", "20 15:40 | cal mom"),
            ("rmeind me tmrw 9am to pay rent", "21 09:00 | pay rent"),
            ("pls remindme in 1 huor to eat", "20 16:30 | eat"),
            ("remind me to call Sundar tomorow at 5pm", "21 17:00 | call Sundar"),
            ("hwo is my downlaod doign", "Jobs"),
            ("is teh dowmload finised", "Jobs"),
            ("wat is the batery at", "Battery"),
            ("batery percntage", "Battery"),
            ("how mcuh charge lft", "Battery"),
            ("send me a pic of my screen", "Screen"),
            ("send me a screnshot", "Screen"),
            ("ply sm music", "Media(Play)"),
            ("scren brightnes ful", "BrightnessSet(100)"),
            ("volum 2 60", "VolumeSet(60)"),
            ("set volum too 70", "VolumeSet(70)"),
            ("remind me tomorow mornig to cal the bnk", "21 09:00 | cal the bnk"),
            ("remnd me to cal tom at 5", "20 17:00 | cal tom"),
            ("wat remindrs do i hav", "ListReminders"),
            ("cancl al remindrs", r#"CancelReminder("all")"#),
            ("rign my phoen", "Phone(Find)"),
            ("cant find my phne", "Phone(Find)"),
            ("hang teh cal up", "Phone(Reject)"),
            ("wats eating my ram", "Vital(Busy)"),
            ("wich apps r runing", "Running"),
            ("stop the alrm", "Phone(Stop)"),
            ("chnage the song", "Media(Next)"),
            ("trun teh brigtness al the way up", "BrightnessSet(100)"),
            ("make evrything quiter", "VolumeStep(-10)"),
            ("is it chargng", "Battery"),
            ("hw much space left on disk", "Disk"),
            // Nothing of this kind happens on a guess alone.
            ("trun of the lapto wen dowmload is fnished", "maybe shut down when the download is done"),
            ("cancle teh donwload", r#"Job(Cancel, "")"#),
            ("cancle my dowmalods", "maybe cancel the download"),
            ("shtu down wen downlod is doen", "maybe shut down when the download is done"),
        ];
        let bad: Vec<_> = all.iter().map(|(s, want)| (s, want, p(s))).filter(|(_, want, got)| *want != got).collect();
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn other_sentences_stay_unknown() {
        let all = [
            "look", "clock", "stop the car", "lock the front door", "clean my screen", "turn off", "turn off the lights",
            "shut down the project", "restart firefox", "play it cool", "send my clipboard to the laptop", "cancel", "keep", "off",
            "the space station", "how much is a car", "who won the match", "tell me a joke", "i love this song", "the phone is on the table",
            "call me when dinner is done", "shut down when I say so", "how are you", "asdfghjkl", "lol", "?!", "",
            "is the sound of music a good movie", "buy a new battery for the car", "my laptop is old", "next week", "music theory",
            "mute the lights volume", "mute the volume of the tv", "the battery of my car is dead", "don't pause the music", "what is running late", "how long is the song",
            "who is calling", "picture of a cat", "turn on the lights", "she keeps on talking", "change my password",
        ];
        let bad: Vec<_> = all.iter().map(|s| (s, p(s))).filter(|(_, got)| got != "unknown").collect();
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn any_letters_at_all() {
        let mut x = 7u64;
        for n in 0..400 {
            let s: String = (0..n % 40)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ['a', 'e', 'o', 'p', 'n', ' ', 'l', 'd', 'w', '4', 'é', '’', '%', 'm', 'u'][(x >> 33) as usize % 15]
                })
                .collect();
            p(&s);
        }
    }
}
