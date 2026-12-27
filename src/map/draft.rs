use crate::map::code::Part;

// A piece of code that isn't on the map like this yet: you're writing in it, or you didn't save it. So the map can show what's there now

pub struct Row {
    pub parts: Vec<Part>,
    pub known: Option<usize>, // the line of the tile it still is
    pub lead: usize, // so many columns further to the right it is in the file
}
pub struct Draft { pub rows: Vec<Row>, pub wide: usize }

// How much room it needs, and which row each line of the tile is now. The same again? Then nothing has to move
#[derive(Clone, PartialEq, Debug)]
pub struct Fit { pub rows: usize, pub wide: usize, pub lines: Vec<(usize, Still)> }
// is that line still there? `Changed`: there's another one now, where it was
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Still { Same, Changed, Gone }

const STEP: usize = 4; // letters. Its box doesn't get wider with every single one

impl Draft {
    // `code`: how the map has it
    pub fn fit(&self, code: &[String]) -> Fit {
        let before = code.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let wide = if self.wide <= before && self.wide + STEP * 2 > before { before } else { self.wide.next_multiple_of(STEP) };
        let mut lines = vec![(usize::MAX, Still::Same); code.len()];
        for (at, row) in self.rows.iter().enumerate() { if let Some(line) = row.known.and_then(|n| lines.get_mut(n)) { line.0 = at; } }
        // You changed that one: then it's right below the one before it. There's nothing new there? Then you took it away
        let mut next = 0;
        for line in &mut lines {
            if line.0 == usize::MAX { *line = (next.min(self.rows.len().saturating_sub(1)), if self.rows.get(next).is_some_and(|r| r.known.is_none()) { Still::Changed } else { Still::Gone }); }
            next = if line.1 == Still::Gone { next } else { line.0 + 1 };
        }
        Fit { rows: self.rows.len().max(1), wide, lines }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_knows_where_it_went() {
        let code: Vec<String> = ["fn a() {", "    b();", "    c();", "}"].map(String::from).to_vec();
        let draft = |known: &[Option<usize>], wide| Draft { rows: known.iter().map(|&known| Row { parts: Vec::new(), known, lead: 0 }).collect(), wide };
        // two new lines, and the third one is another one now
        assert_eq!(draft(&[Some(0), None, None, Some(1), None, Some(3)], 9).fit(&code), Fit { rows: 6, wide: 12, lines: vec![(0, Still::Same), (3, Still::Same), (4, Still::Changed), (5, Still::Same)] });
        // one is gone, and what's around it stays
        assert_eq!(draft(&[Some(0), Some(1), Some(3)], 9).fit(&code).lines, [(0, Still::Same), (1, Still::Same), (2, Still::Gone), (2, Still::Same)]);
        // all of it is gone
        assert_eq!(draft(&[None], 0).fit(&code), Fit { rows: 1, wide: 0, lines: vec![(0, Still::Changed), (0, Still::Gone), (0, Still::Gone), (0, Still::Gone)] });
        assert_eq!(draft(&[None], 10).fit(&code).wide, 12);
    }
}
