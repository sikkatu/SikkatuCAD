// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The regular expressions of XML Schema (XSD 1.0, Part 2, appendix F), which IDS uses for its patterns. They differ from
//! those of programming languages: a pattern always means the whole text, `^` and `$` are ordinary signs, `[a-z-[aeiou]]`
//! takes signs away, `\i` and `\c` are the signs of XML names, `\d` and `\w` know every script.
//!
//! The text is read once, with all places of the pattern that it may be at kept together, so no pattern can make it slow.
use unicode_properties::{GeneralCategory as G, GeneralCategoryGroup as Group, UnicodeGeneralCategory};

#[derive(Debug, Clone)]
enum Item {
    Range(char, char),
    /// A category (`Lu`), a group (`L`) or a block (`IsCyrillic`), and whether it is meant without them.
    Property(Property, bool),
    /// One of `\d \w \s \i \c`, or its opposite.
    Kind(char, bool),
}

#[derive(Debug, Clone)]
enum Property {
    Category(G),
    Group(Group),
    /// A block is a range of signs.
    Block(char, char),
}

#[derive(Debug, Clone, Default)]
struct Set {
    items: Vec<Item>,
    not: bool,
    less: Option<Box<Set>>,
}

#[derive(Debug, Clone)]
enum Tree {
    One(Set),
    Row(Vec<Tree>),
    Any(Vec<Tree>),
    Times(Box<Tree>, u32, Option<u32>),
}

#[derive(Debug)]
enum Step {
    Take(usize),
    Fork(usize, usize),
    Go(usize),
    End,
}

/// A pattern ready to be tried on texts.
#[derive(Debug)]
pub struct Pattern {
    pub source: String,
    steps: Vec<Step>,
    sets: Vec<Set>,
}

/// `x{1000}{1000}` is a program too long to keep.
const LONGEST: usize = 20_000;

/// The blocks of Unicode that a naming rule may mean; XSD names them without spaces.
const BLOCKS: &[(&str, u32, u32)] = &[
    ("BasicLatin", 0, 0x7F),
    ("Latin-1Supplement", 0x80, 0xFF),
    ("LatinExtended-A", 0x100, 0x17F),
    ("LatinExtended-B", 0x180, 0x24F),
    ("Greek", 0x370, 0x3FF),
    ("GreekandCoptic", 0x370, 0x3FF),
    ("Cyrillic", 0x400, 0x4FF),
    ("Armenian", 0x530, 0x58F),
    ("Hebrew", 0x590, 0x5FF),
    ("Arabic", 0x600, 0x6FF),
    ("Devanagari", 0x900, 0x97F),
    ("Thai", 0xE00, 0xE7F),
    ("Georgian", 0x10A0, 0x10FF),
    ("GeneralPunctuation", 0x2000, 0x206F),
    ("Hiragana", 0x3040, 0x309F),
    ("Katakana", 0x30A0, 0x30FF),
    ("CJKUnifiedIdeographs", 0x4E00, 0x9FFF),
    ("HangulSyllables", 0xAC00, 0xD7A3),
];

fn property(name: &str) -> Option<Property> {
    let category = match name {
        "Lu" => G::UppercaseLetter,
        "Ll" => G::LowercaseLetter,
        "Lt" => G::TitlecaseLetter,
        "Lm" => G::ModifierLetter,
        "Lo" => G::OtherLetter,
        "Mn" => G::NonspacingMark,
        "Mc" => G::SpacingMark,
        "Me" => G::EnclosingMark,
        "Nd" => G::DecimalNumber,
        "Nl" => G::LetterNumber,
        "No" => G::OtherNumber,
        "Pc" => G::ConnectorPunctuation,
        "Pd" => G::DashPunctuation,
        "Ps" => G::OpenPunctuation,
        "Pe" => G::ClosePunctuation,
        "Pi" => G::InitialPunctuation,
        "Pf" => G::FinalPunctuation,
        "Po" => G::OtherPunctuation,
        "Zs" => G::SpaceSeparator,
        "Zl" => G::LineSeparator,
        "Zp" => G::ParagraphSeparator,
        "Sm" => G::MathSymbol,
        "Sc" => G::CurrencySymbol,
        "Sk" => G::ModifierSymbol,
        "So" => G::OtherSymbol,
        "Cc" => G::Control,
        "Cf" => G::Format,
        "Co" => G::PrivateUse,
        "Cn" => G::Unassigned,
        _ => {
            let group = match name {
                "L" => Group::Letter,
                "M" => Group::Mark,
                "N" => Group::Number,
                "P" => Group::Punctuation,
                "Z" => Group::Separator,
                "S" => Group::Symbol,
                "C" => Group::Other,
                _ => {
                    let block = name.strip_prefix("Is")?;
                    let b = BLOCKS.iter().find(|b| b.0 == block)?;
                    return Some(Property::Block(char::from_u32(b.1)?, char::from_u32(b.2)?));
                }
            };
            return Some(Property::Group(group));
        }
    };
    Some(Property::Category(category))
}

fn is_kind(kind: char, c: char) -> bool {
    match kind {
        'd' => c.general_category() == G::DecimalNumber,
        's' => matches!(c, ' ' | '\t' | '\n' | '\r'),
        'w' => !matches!(c.general_category_group(), Group::Punctuation | Group::Separator | Group::Other),
        // the first sign of a name of XML, and any sign of it
        'i' => c == '_' || c == ':' || c.is_alphabetic(),
        _ => c == '_' || c == ':' || c == '-' || c == '.' || c == '\u{B7}' || c.is_alphanumeric() || c.general_category_group() == Group::Mark,
    }
}

impl Set {
    fn has(&self, c: char) -> bool {
        let one = |i: &Item| match i {
            Item::Range(a, b) => (*a..=*b).contains(&c),
            Item::Kind(k, not) => is_kind(*k, c) != *not,
            Item::Property(p, not) => {
                *not != match p {
                    Property::Category(g) => c.general_category() == *g,
                    Property::Group(g) => c.general_category_group() == *g,
                    Property::Block(a, b) => (*a..=*b).contains(&c),
                }
            }
        };
        self.items.iter().any(one) != self.not && !self.less.as_ref().is_some_and(|l| l.has(c))
    }

    fn of(item: Item) -> Set {
        Set { items: vec![item], ..Set::default() }
    }
}

struct Parser {
    signs: Vec<char>,
    at: usize,
    deep: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.signs.get(self.at).copied()
    }

    fn take(&mut self, c: char) -> bool {
        let here = self.peek() == Some(c);
        self.at += usize::from(here);
        here
    }

    fn any(&mut self) -> Result<Tree, String> {
        self.deep += 1;
        if self.deep > 100 {
            return Err("too many brackets within each other".into());
        }
        let mut ways = vec![self.row()?];
        while self.take('|') {
            ways.push(self.row()?);
        }
        self.deep -= 1;
        Ok(if ways.len() == 1 { ways.remove(0) } else { Tree::Any(ways) })
    }

    fn row(&mut self) -> Result<Tree, String> {
        let mut row = Vec::new();
        while let Some(c) = self.peek().filter(|c| !matches!(c, '|' | ')')) {
            self.at += 1;
            let one = match c {
                '(' => {
                    if self.peek() == Some('?') {
                        return Err("\"(?\" is not a part of these patterns".into());
                    }
                    let inner = self.any()?;
                    if !self.take(')') {
                        return Err("\")\" is missing".into());
                    }
                    inner
                }
                '[' => Tree::One(self.set()?),
                '.' => Tree::One(Set { items: vec![Item::Range('\n', '\n'), Item::Range('\r', '\r')], not: true, less: None }),
                '\\' => Tree::One(Set::of(self.escape()?)),
                '?' | '*' | '+' | '{' => return Err(format!("nothing stands before \"{c}\"")),
                ']' | '}' => return Err(format!("\"{c}\" is not written as \"\\{c}\"")),
                _ => Tree::One(Set::of(Item::Range(c, c))),
            };
            row.push(self.times(one)?);
        }
        Ok(if row.len() == 1 { row.remove(0) } else { Tree::Row(row) })
    }

    fn times(&mut self, one: Tree) -> Result<Tree, String> {
        let (least, most) = match self.peek() {
            Some('?') => (0, Some(1)),
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('{') => {
                let end = self.signs[self.at..].iter().position(|c| *c == '}').ok_or("\"}\" is missing")?;
                let inner: String = self.signs[self.at + 1..self.at + end].iter().collect();
                self.at += end;
                let number = |s: &str| s.parse::<u32>().map_err(|_| format!("{{{inner}}} is no number of times"));
                match inner.split_once(',') {
                    None => (number(&inner)?, Some(number(&inner)?)),
                    Some((a, "")) => (number(a)?, None),
                    Some((a, b)) => (number(a)?, Some(number(b)?)),
                }
            }
            _ => return Ok(one),
        };
        self.at += 1;
        if most.is_some_and(|m| m < least) {
            return Err(format!("{{{least},{}}} is no number of times", most.unwrap_or(0)));
        }
        if matches!(self.peek(), Some('?' | '*' | '+')) {
            return Err("two signs for \"how many times\" stand together".into());
        }
        Ok(Tree::Times(Box::new(one), least, most))
    }

    /// What follows a backslash.
    fn escape(&mut self) -> Result<Item, String> {
        let c = self.peek().ok_or("a \"\\\" stands at the end")?;
        self.at += 1;
        Ok(match c {
            'n' => Item::Range('\n', '\n'),
            'r' => Item::Range('\r', '\r'),
            't' => Item::Range('\t', '\t'),
            'd' | 'w' | 's' | 'i' | 'c' => Item::Kind(c, false),
            'D' | 'W' | 'S' | 'I' | 'C' => Item::Kind(c.to_ascii_lowercase(), true),
            'p' | 'P' => {
                let end = self.signs[self.at..].iter().position(|c| *c == '}').filter(|_| self.peek() == Some('{')).ok_or("\\p needs a name in {}")?;
                let name: String = self.signs[self.at + 1..self.at + end].iter().collect();
                self.at += end + 1;
                Item::Property(property(&name).ok_or_else(|| format!("\\p{{{name}}} is not known"))?, c == 'P')
            }
            c if c.is_ascii_alphanumeric() => return Err(format!("\"\\{c}\" is not a part of these patterns")),
            // any other sign stands for itself: strict XSD allows it for its own signs only, files write it before "/" too
            c => Item::Range(c, c),
        })
    }

    /// The inside of `[...]`.
    fn set(&mut self) -> Result<Set, String> {
        let mut set = Set { not: self.take('^'), ..Set::default() };
        loop {
            let c = self.peek().ok_or("\"]\" is missing")?;
            self.at += 1;
            match c {
                ']' if set.items.is_empty() => return Err("\"[]\" holds no sign".into()),
                ']' => return Ok(set),
                '-' if self.peek() == Some('[') && !set.items.is_empty() => {
                    self.at += 1;
                    set.less = Some(Box::new(self.set()?));
                    if !self.take(']') {
                        return Err("\"]\" is missing".into());
                    }
                    return Ok(set);
                }
                '[' => return Err("\"[\" within [] is not written as \"\\[\"".into()),
                _ => {
                    let from = if c == '\\' { self.escape()? } else { Item::Range(c, c) };
                    let next = self.signs.get(self.at + 1).copied();
                    let is_range = self.peek() == Some('-') && next.is_some_and(|n| n != ']' && n != '[');
                    let (Item::Range(a, _), true) = (&from, is_range) else {
                        set.items.push(from);
                        continue;
                    };
                    self.at += 2;
                    let to = match next {
                        Some('\\') => self.escape()?,
                        Some(n) => Item::Range(n, n),
                        None => return Err("\"]\" is missing".into()),
                    };
                    let Item::Range(b, _) = to else { return Err(format!("the range from \"{a}\" has no end")) };
                    if b < *a {
                        return Err(format!("the range {a}-{b} is empty"));
                    }
                    set.items.push(Item::Range(*a, b));
                }
            }
        }
    }
}

impl Pattern {
    pub fn new(source: &str) -> Result<Pattern, String> {
        let mut p = Parser { signs: source.chars().collect(), at: 0, deep: 0 };
        let tree = p.any()?;
        if p.at < p.signs.len() {
            return Err("\"(\" is missing".into());
        }
        let mut out = Pattern { source: source.to_string(), steps: Vec::new(), sets: Vec::new() };
        out.lay(&tree)?;
        out.steps.push(Step::End);
        Ok(out)
    }

    fn lay(&mut self, t: &Tree) -> Result<(), String> {
        if self.steps.len() > LONGEST {
            return Err("the pattern is too long".into());
        }
        match t {
            Tree::One(s) => {
                self.sets.push(s.clone());
                self.steps.push(Step::Take(self.sets.len() - 1));
            }
            Tree::Row(row) => row.iter().try_for_each(|x| self.lay(x))?,
            Tree::Any(ways) => {
                let mut ends = Vec::new();
                for (i, w) in ways.iter().enumerate() {
                    if i + 1 == ways.len() {
                        self.lay(w)?;
                        break;
                    }
                    let fork = self.steps.len();
                    self.steps.push(Step::Fork(fork + 1, 0));
                    self.lay(w)?;
                    ends.push(self.steps.len());
                    self.steps.push(Step::Go(0));
                    self.steps[fork] = Step::Fork(fork + 1, self.steps.len());
                }
                let end = self.steps.len();
                ends.into_iter().for_each(|e| self.steps[e] = Step::Go(end));
            }
            Tree::Times(one, least, most) => {
                for _ in 0..*least {
                    self.lay(one)?;
                }
                match most {
                    None => {
                        let fork = self.steps.len();
                        self.steps.push(Step::Fork(fork + 1, 0));
                        self.lay(one)?;
                        self.steps.push(Step::Go(fork));
                        self.steps[fork] = Step::Fork(fork + 1, self.steps.len());
                    }
                    Some(most) => {
                        let mut forks = Vec::new();
                        for _ in *least..*most {
                            forks.push(self.steps.len());
                            self.steps.push(Step::Fork(0, 0));
                            self.lay(one)?;
                        }
                        let end = self.steps.len();
                        forks.into_iter().for_each(|f| self.steps[f] = Step::Fork(f + 1, end));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the whole text is as the pattern says.
    pub fn fits(&self, text: &str) -> bool {
        let mut here = Places::new(self.steps.len());
        let mut next = Places::new(self.steps.len());
        here.enter(&self.steps, 0);
        for c in text.chars() {
            for i in 0..here.list.len() {
                let at = here.list[i];
                if let Step::Take(s) = self.steps[at] {
                    if self.sets[s].has(c) {
                        next.enter(&self.steps, at + 1);
                    }
                }
            }
            std::mem::swap(&mut here, &mut next);
            next.clear();
            if here.list.is_empty() {
                return false;
            }
        }
        here.list.iter().any(|at| matches!(self.steps[*at], Step::End))
    }
}

/// The places of the pattern that the text may be at, each once.
struct Places {
    list: Vec<usize>,
    on: Vec<bool>,
}

impl Places {
    fn new(n: usize) -> Places {
        Places { list: Vec::new(), on: vec![false; n] }
    }

    fn clear(&mut self) {
        self.list.clear();
        self.on.fill(false);
    }

    fn enter(&mut self, steps: &[Step], at: usize) {
        let mut todo = vec![at];
        while let Some(at) = todo.pop() {
            if std::mem::replace(&mut self.on[at], true) {
                continue;
            }
            match steps[at] {
                Step::Go(to) => todo.push(to),
                Step::Fork(a, b) => todo.extend([b, a]),
                Step::Take(_) | Step::End => self.list.push(at),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_means_the_whole_text() {
        for (pattern, yes, no) in [
            ("[A-Z]{2}[0-9]{2}", vec!["AB12"], vec!["AB123", "xAB12", "ab12", ""]),
            ("DT.*", vec!["DT", "DT01", "DTЖ"], vec!["XDT", "DT\n"]),
            ("(-|[0-9]{2,3})\\/(-|[0-9]{2,3})\\/(-|[0-9]{2,3})", vec!["-/60/120", "90/90/90"], vec!["90/90", "9/90/90", "1200/90/90"]),
            ("(A\\s?)?(B\\s?)?(C\\s?)?", vec!["", "A B C", "AC"], vec!["CA"]),
            ("IFCWALL|IFCWALLSTANDARDCASE", vec!["IFCWALL", "IFCWALLSTANDARDCASE"], vec!["IFCWALLS"]),
            ("[\\S\\s]+[\\S]+", vec!["ab", "a b"], vec!["a", "ab "]),
            ("\\w+", vec!["Стена", "a1"], vec!["a b", "a-b", ""]),
            ("NumberOfRiser(s)?", vec!["NumberOfRiser", "NumberOfRisers"], vec!["NumberOfRise"]),
            ("a{0,2}b{2,}", vec!["bb", "aabbb"], vec!["b", "aaabb"]),
            ("[a-z-[aeiou]]+", vec!["xyz"], vec!["xayz", "-"]),
            ("[^0-9]+", vec!["abc"], vec!["a1"]),
            ("[a\\-z]+|[x-]", vec!["a-z", "-", "x"], vec!["b", "x-x"]),
            ("\\p{Lu}\\p{Ll}*", vec!["Дом", "A"], vec!["дом", "DA"]),
            ("\\p{IsCyrillic}+\\P{L}", vec!["Дом1"], vec!["Dom1", "ДомA"]),
            ("^A$", vec!["^A$"], vec!["A"]),
            ("\\i\\c*", vec!["_a-1", "Имя"], vec!["1a"]),
            ("\\d+", vec!["12", "๑๒"], vec!["½"]),
            ("(a|b)*c|", vec!["", "abac"], vec!["ab"]),
        ] {
            let p = Pattern::new(pattern).unwrap_or_else(|e| panic!("{pattern}: {e}"));
            yes.iter().for_each(|t| assert!(p.fits(t), "{pattern} on {t:?}"));
            no.iter().for_each(|t| assert!(!p.fits(t), "{pattern} not on {t:?}"));
        }
    }

    #[test]
    fn what_is_no_pattern_is_said() {
        for (pattern, words) in [
            ("(a", "\")\" is missing"),
            ("a)", "\"(\" is missing"),
            ("[a", "\"]\" is missing"),
            ("*a", "nothing stands before \"*\""),
            ("a{2", "\"}\" is missing"),
            ("a{3,2}", "{3,2} is no number of times"),
            ("(?:a)", "\"(?\" is not a part of these patterns"),
            ("a*?", "two signs for \"how many times\" stand together"),
            ("\\bA", "\"\\b\" is not a part of these patterns"),
            ("\\p{Foo}", "\\p{Foo} is not known"),
            ("[z-a]", "the range z-a is empty"),
            ("((a{999}){999}){999}", "the pattern is too long"),
        ] {
            assert_eq!(Pattern::new(pattern).unwrap_err(), words, "{pattern}");
        }
    }

    /// The classic trap for readers that try one way after the other.
    #[test]
    fn no_pattern_makes_it_slow() {
        let p = Pattern::new("(a*)*(a*)*(a|a)*b").unwrap();
        let begun = std::time::Instant::now();
        assert!(!p.fits(&"a".repeat(5000)));
        assert!(begun.elapsed().as_secs() < 5);
    }
}
