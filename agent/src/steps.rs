//! Carries out a request with several steps, one after the other, and says at each one how it went:
//! "find the latest PDF on my phone, send it to the laptop and open it".
use crate::agent::{Agent, Next, Outcome};
use crate::hunt::{self, Place, Thing};
use jiff::Zoned;
use linkagent_core::chat::{self, Card, State};
use linkagent_core::intent::Action;
use linkagent_core::plan::Step;
use std::path::PathBuf;

/// How many files somebody can choose from.
const CHOICES: usize = 6;

#[derive(Debug, Clone)]
pub struct Run {
    pub steps: Vec<Step>,
    /// The step that is next.
    pub at: usize,
    /// What the finished ones say.
    notes: Vec<String>,
    /// The file all of this is about.
    pub it: Option<Thing>,
    /// The user said yes to the step that is next.
    pub agreed: bool,
    /// The user said yes to all of them.
    sure: bool,
    /// They have nothing to do with each other, so one that fails does not keep the others from running.
    apart: bool,
    failed: bool,
    /// Those that failed on the way.
    bad: Vec<usize>,
}

/// How a step went.
pub enum Did {
    /// It is over, with a word about it, and maybe with another "it".
    Over(String, Option<Thing>),
    /// The user has to choose.
    Choose(Vec<Thing>),
    /// The user has to agree first.
    Agree(String),
    /// The daemon does this one, and the word about it.
    Next(Next, String),
}

impl Run {
    pub fn new(steps: Vec<Step>, it: Option<Thing>) -> Run {
        Run { steps, at: 0, notes: Vec::new(), it, agreed: false, sure: false, apart: false, failed: false, bad: Vec::new() }
    }

    /// Requests that follow each other. `sure` if the user already said yes to them, `apart` if none needs another.
    pub fn list(steps: Vec<Action>, sure: bool, apart: bool) -> Run {
        Run { apart, sure, agreed: sure, ..Run::new(steps.into_iter().map(Step::Do).collect(), None) }
    }

    /// After an answer: with the chosen file, or with a yes to what is next.
    pub fn go_on(&mut self, chosen: Option<Thing>) {
        match chosen {
            Some(t) => {
                let note = t.name.clone();
                self.it = Some(t);
                self.over(note);
            }
            None => self.agreed = true,
        }
    }

    pub fn over(&mut self, note: String) {
        self.notes.push(note);
        self.at += 1;
        self.agreed = self.sure;
    }

    pub fn fail(&mut self, why: String) {
        if self.apart {
            self.bad.push(self.at);
            return self.over(why);
        }
        self.notes.push(why);
        self.failed = true;
    }

    pub fn step(&self) -> Option<&Step> {
        self.steps.get(self.at).filter(|_| !self.failed)
    }

    pub fn ok(&self) -> bool {
        !self.failed && (self.bad.is_empty() || self.bad.len() < self.steps.len())
    }

    /// For the conversation: every step, with a mark at those that are over.
    pub fn card(&self, waits: bool) -> Card {
        let one = |(i, s): (usize, &Step)| {
            let state = match i.cmp(&self.at) {
                std::cmp::Ordering::Less if self.bad.contains(&i) => Some(State::Failed),
                std::cmp::Ordering::Less => Some(State::Done),
                std::cmp::Ordering::Equal if self.failed => Some(State::Failed),
                std::cmp::Ordering::Equal if !waits => Some(State::Working),
                _ => None,
            };
            chat::Step { text: s.describe(), state, note: self.notes.get(i).cloned().unwrap_or_default() }
        };
        Card::Steps { list: self.steps.iter().enumerate().map(one).collect() }
    }

    /// For a terminal, and for the headline of the card.
    pub fn say(&self, long: bool) -> String {
        if long {
            let mark = |i: usize| if self.bad.contains(&i) { "\u{2717}" } else if i < self.at { "\u{2713}" } else if i == self.at && self.failed { "\u{2717}" } else { "\u{2022}" };
            let l = self.steps.iter().enumerate().map(|(i, s)| {
                let note = self.notes.get(i).filter(|n| !n.is_empty()).map(|n| format!(": {n}")).unwrap_or_default();
                format!("{} {}{note}", mark(i), s.describe())
            });
            return l.collect::<Vec<_>>().join("\n");
        }
        match (self.failed, self.notes.last()) {
            (true, Some(why)) if self.at == 0 => why.clone(),
            (true, Some(why)) => format!("I got as far as step {} of {}. {why}", self.at + 1, self.steps.len()),
            (_, Some(last)) if self.steps.len() == 1 => last.clone(),
            _ if self.bad.len() == self.steps.len() => "None of that worked.".into(),
            _ if !self.bad.is_empty() => format!("{} of {} are done.", self.steps.len() - self.bad.len(), self.steps.len()),
            _ if self.steps.len() == 2 => "Both are done.".into(),
            _ => format!("All {} steps are done.", self.steps.len()),
        }
    }
}

/// Does the step that is next.
pub async fn act(agent: &Agent, step: &Step, it: Option<Thing>, agreed: bool, source: &str, now: &Zoned) -> Result<Did, String> {
    let which = || it.clone().ok_or("I do not know which file you mean.".to_string());
    let dry = agent.exec.dry;
    match step {
        Step::Find(q) => {
            let mut l = agent.hunt(q).await?;
            if q.newest {
                l.truncate(1);
            }
            l.truncate(CHOICES);
            match l.len() {
                0 => Err(format!("I find no {} on the {}.", q.describe(), if q.phone { "phone" } else { "laptop" })),
                1 => {
                    let t = l.remove(0);
                    Ok(Did::Over(t.label(now), Some(t)))
                }
                _ => Ok(Did::Choose(l)),
            }
        }
        Step::Shot => {
            let name = now.strftime("%Y-%m-%d_%H-%M-%S").to_string();
            let said = agent.exec.screenshot(&agent.paths.root, &name).await?;
            let p = agent.paths.root.join("data/screenshots").join(format!("{name}.png"));
            Ok(Did::Over(if dry { said } else { "Taken".into() }, Some(Thing::here(&p).unwrap_or(Thing { name: format!("{name}.png"), size: 0, at: 0, place: Place::Laptop(p) }))))
        }
        Step::Bring => {
            let t = which()?;
            if !t.on_phone() {
                return Ok(Did::Over("It is here already".into(), None));
            }
            let t = bring(agent, t).await?;
            Ok(Did::Over(format!("It is in {} now", t.folder()), Some(t)))
        }
        Step::Open => {
            let mut t = which()?;
            if t.on_phone() {
                t = bring(agent, t).await?;
            }
            let Place::Laptop(p) = &t.place else { return Err("The file is not here.".into()) };
            if !crate::files::only_shows(p) {
                return Err(format!("I do not open {} from here, because it could run something. It is in {}.", t.name, t.folder()));
            }
            agent.exec.visit(&t.name, &p.display().to_string())?;
            Ok(Did::Over("It is on the laptop's screen".into(), Some(t)))
        }
        Step::Phone => {
            let t = which()?;
            match &t.place {
                Place::Phone(_) => Ok(Did::Over("It is on your phone already".into(), None)),
                Place::Laptop(p) => {
                    crate::transfer::open(p)?;
                    Ok(Did::Next(Next::Send(p.clone()), String::new()))
                }
            }
        }
        Step::To(who) => {
            let mut t = which()?;
            let names = agent.whom(who)?;
            let [name] = names.as_slice() else {
                return Err(format!("There are several: {}. Say it again with the full name.", names.join(", ")));
            };
            if !agreed {
                return Ok(Did::Agree(format!("Send {} to {name} in WhatsApp?", t.name)));
            }
            // The phone gets its own file back from here: Android lets no app take it from another one's folder.
            if t.on_phone() {
                t = bring(agent, t).await?;
            }
            let Place::Laptop(p) = t.place else { return Err("The file is not here.".into()) };
            crate::transfer::open(&p)?;
            Ok(Did::Next(Next::Give(p, name.clone()), String::new()))
        }
        Step::Do(a) => {
            if let (Some(q), false) = (a.confirm(), agreed) {
                return Ok(Did::Agree(q.into()));
            }
            match agent.run(a.clone(), source, now).await? {
                Outcome::Done(s) | Outcome::Offer(s, _) | Outcome::Show(s, _) => Ok(Did::Over(s, None)),
                Outcome::Next(n, s) => Ok(Did::Next(n, s)),
                Outcome::Ask(..) => Err(format!("That part has a question. Say it on its own: {}.", a.doing())),
            }
        }
    }
}

async fn bring(agent: &Agent, t: Thing) -> Result<Thing, String> {
    if agent.exec.dry {
        return Ok(Thing { place: Place::Laptop(PathBuf::from("/nowhere").join(&t.name)), ..t });
    }
    let (root, dir) = (agent.paths.root.clone(), agent.paths.root.join("data/received"));
    tokio::task::spawn_blocking(move || hunt::bring(&root, &t, &dir)).await.map_err(|e| e.to_string())?
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_told() {
        let q = linkagent_core::seek::Query { newest: true, phone: true, ..Default::default() };
        let mut r = Run::new(vec![Step::Find(q), Step::Bring, Step::Open], None);
        let states = |r: &Run, waits| match r.card(waits) {
            Card::Steps { list } => list.into_iter().map(|s| s.state).collect::<Vec<_>>(),
            _ => unreachable!(),
        };
        assert_eq!(states(&r, false), [Some(State::Working), None, None]);
        r.go_on(Some(Thing { name: "a.pdf".into(), size: 1, at: 1, place: Place::Phone("Download/a.pdf".into()) }));
        assert_eq!(states(&r, true), [Some(State::Done), None, None]);
        r.over("It is in received now".into());
        r.fail("No.".into());
        assert_eq!(states(&r, false), [Some(State::Done), Some(State::Done), Some(State::Failed)]);
        assert!(r.step().is_none() && !r.ok());
        assert_eq!(r.say(false), "I got as far as step 3 of 3. No.");
        // Those that stand by themselves all get their turn.
        let mut r2 = Run::list(vec![Action::Lock, Action::Battery], true, true);
        r2.fail("No.".into());
        assert!(r2.agreed && r2.step().is_some());
        r2.over("Full".into());
        assert_eq!((states(&r2, false), r2.ok(), r2.say(false).as_str()), (vec![Some(State::Failed), Some(State::Done)], true, "1 of 2 are done."));
        assert!(r.say(true).starts_with("\u{2713} Find the ") && r.say(true).contains(": a.pdf\n"), "{}", r.say(true));
    }
}
