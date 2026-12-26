use crate::map::graph::Step;

// what you can ask about the code. The answers are in ask.rs

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Down,   // everything the selected function can set off
    Up,     // everything that can lead to it
    Holds,  // what a type is made of, all the way down, and who has it
    Way,    // from one thing to another
    Impact, // what your change can affect
    Read,   // your change, one piece after the other
    Text,   // the code with these words
    Crash, Unused, OnlyTests, Both,
    Arrow,  // the lines behind an arrow
    Problem, // one thing the compiler says. `text`: which one
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mode {
    pub ask: Ask,
    pub changing: bool, // only what can change it
    pub from: String, pub to: String, // see Plan::key
    pub all: Option<bool>, // light up every way, or only the shortest
    pub text: String,
    pub opened: Vec<Key>, // the cards that show more
    pub not: Vec<(String, String)>, // "not this way": which function, and which condition in it
    pub turned: bool, // what's used comes before who uses it
}

impl Mode {
    pub fn new(ask: Ask) -> Self { Self { ask, changing: false, from: String::new(), to: String::new(), all: None, text: String::new(), opened: Vec::new(), not: Vec::new(), turned: false } }
    pub fn between(ask: Ask, from: &str, to: &str) -> Self { Self { from: from.into(), to: to.into(), ..Self::new(ask) } }
    pub fn changing(self, changing: bool) -> Self { Self { changing, ..self } }
}

// a card of the strip
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key { Step(Step), Type(usize), Start, End, Between(Step, Step) } // the last one: what's written between two
