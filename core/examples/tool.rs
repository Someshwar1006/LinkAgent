//! Reads tool calls of the small AI from the standard input, one line each, and shows what LinkAgent would do.
//! For checking the training examples in tools/train and what the model says.
use linkagent_core::intent::understand;
use std::io::BufRead;

fn main() {
    let now = jiff::Zoned::now();
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        let one = |(name, args): (String, linkagent_core::tools::Args)| match linkagent_core::tools::sentence(&name, &args) {
            Some(s) => format!("{s} => {:?}", understand(&s, &now)),
            None => format!("{name} => nothing"),
        };
        println!("{}", linkagent_core::tools::calls(&l).into_iter().map(one).collect::<Vec<_>>().join(" ;; "));
    }
}
