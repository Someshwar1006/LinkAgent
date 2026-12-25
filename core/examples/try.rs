//! Shows what sentences from the standard input are understood as. For finding gaps.
use linkagent_core::intent::understand;
use std::io::BufRead;

fn main() {
    let now = jiff::Zoned::now();
    for l in std::io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
        println!("{l:<58} {:?}", understand(&l, &now));
    }
}
