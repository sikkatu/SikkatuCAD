// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A small reader of XML for files that a person brings (IDS): the whole document as a tree of elements. Names lose their
//! prefix, a prefix stands for its namespace only, and [`Node::space`] keeps the namespace itself. Text has its entities
//! resolved; comments and processing instructions are skipped. A document type is refused: the formats read here have none,
//! and entities of a file's own are a known way to make a reader hang.

/// One element: its local name, its attributes and children in their order, and the text that stands directly in it.
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    pub space: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
    /// The line of the file it begins on, from 1.
    pub line: usize,
}

/// Elements within elements: more than any real file has, less than the stack holds.
const DEEPEST: usize = 200;

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }

    /// The text of the child `name`, without the spaces round it; `None` for no such child and for an empty one.
    pub fn words(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// The bytes of a file as text: UTF-8, or UTF-16 by its first bytes or by the zeros of its first sign.
fn decode(bytes: &[u8]) -> Result<String, String> {
    let wide = |little: bool, b: &[u8]| {
        let units: Vec<u16> = b.chunks_exact(2).map(|p| if little { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) }).collect();
        String::from_utf16(&units).map_err(|_| "the file is not valid UTF-16".to_string())
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|_| "the file is not valid UTF-8".to_string()),
        [0xFF, 0xFE, rest @ ..] => wide(true, rest),
        [0xFE, 0xFF, rest @ ..] => wide(false, rest),
        [b'<', 0, ..] => wide(true, bytes),
        [0, b'<', ..] => wide(false, bytes),
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| "the file is not in UTF-8 or UTF-16".to_string()),
    }
}

struct Reader<'a> {
    s: &'a str,
    at: usize,
    /// Prefixes and their namespaces, the innermost last.
    spaces: Vec<(String, String)>,
    /// A place already passed and its line: lines are counted on from there.
    counted: std::cell::Cell<(usize, usize)>,
}

/// Reads a document; the error says what is wrong and on which line.
pub fn read(bytes: &[u8]) -> Result<Node, String> {
    let text = decode(bytes)?;
    let mut r = Reader { s: &text, at: 0, spaces: vec![("xml".into(), "http://www.w3.org/XML/1998/namespace".into())], counted: std::cell::Cell::new((0, 1)) };
    r.beside()?;
    if !r.rest().starts_with('<') {
        return Err(r.wrong("the file does not begin as XML does"));
    }
    let root = r.element(0)?;
    r.beside()?;
    if !r.rest().is_empty() {
        return Err(r.wrong("something stands after the end of the document"));
    }
    Ok(root)
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn line(&self) -> usize {
        let (at, line) = self.counted.get();
        let here = line + self.s.as_bytes()[at..self.at].iter().filter(|b| **b == b'\n').count();
        self.counted.set((self.at, here));
        here
    }

    fn wrong(&self, what: &str) -> String {
        format!("line {}: {what}", self.line())
    }

    fn spaces_over(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len();
    }

    /// Jumps past `end`, which begins `skip` bytes from here at the earliest.
    fn past(&mut self, skip: usize, end: &str) -> Result<&'a str, String> {
        let from = self.at + skip;
        let n = self.s[from..].find(end).ok_or_else(|| self.wrong(&format!("\"{end}\" is missing")))?;
        self.at = from + n + end.len();
        Ok(&self.s[from..from + n])
    }

    /// What may stand round the root element.
    fn beside(&mut self) -> Result<(), String> {
        loop {
            self.spaces_over();
            let r = self.rest();
            if r.starts_with("<?") {
                self.past(2, "?>")?;
            } else if r.starts_with("<!--") {
                self.past(4, "-->")?;
            } else if r.starts_with("<!") {
                return Err(self.wrong("a document type is not read"));
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> Result<&'a str, String> {
        let r = self.rest();
        let n = r.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/' | '<' | '"' | '\'')).unwrap_or(r.len());
        if n == 0 {
            return Err(self.wrong("a name is missing"));
        }
        self.at += n;
        Ok(&r[..n])
    }

    /// The namespace of a prefix (empty: the default one).
    fn space_of(&self, prefix: &str) -> Result<String, String> {
        match self.spaces.iter().rev().find(|s| s.0 == prefix) {
            Some(s) => Ok(s.1.clone()),
            None if prefix.is_empty() => Ok(String::new()),
            None => Err(self.wrong(&format!("the prefix \"{prefix}\" stands for nothing"))),
        }
    }

    fn element(&mut self, deep: usize) -> Result<Node, String> {
        if deep > DEEPEST {
            return Err(self.wrong("too many elements within each other"));
        }
        let line = self.line();
        self.at += 1;
        let tag = self.name()?;
        let outside = self.spaces.len();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let empty = loop {
            let before = self.at;
            self.spaces_over();
            let r = self.rest();
            if r.starts_with("/>") {
                self.at += 2;
                break true;
            }
            if r.starts_with('>') {
                self.at += 1;
                break false;
            }
            if self.at == before {
                return Err(self.wrong(&format!("<{tag} is not closed")));
            }
            let key = self.name()?;
            self.spaces_over();
            if !self.rest().starts_with('=') {
                return Err(self.wrong(&format!("the attribute {key} has no value")));
            }
            self.at += 1;
            self.spaces_over();
            let quote = self.rest().chars().next().filter(|c| matches!(c, '"' | '\'')).ok_or_else(|| self.wrong(&format!("the value of {key} is not in quotes")))?;
            let raw = self.past(1, &quote.to_string())?;
            let value = self.resolved(raw)?;
            if key == "xmlns" {
                self.spaces.push((String::new(), value));
            } else if let Some(p) = key.strip_prefix("xmlns:") {
                self.spaces.push((p.to_string(), value));
            } else {
                attrs.push((key.rsplit(':').next().unwrap_or(key).to_string(), value));
            }
        };
        let (prefix, local) = tag.split_once(':').unwrap_or(("", tag));
        let mut node = Node { name: local.to_string(), space: self.space_of(prefix)?, attrs, line, ..Node::default() };
        let mut open = !empty;
        while open {
            let r = self.rest();
            let n = r.find('<').ok_or_else(|| self.wrong(&format!("<{tag}> of line {line} has no end")))?;
            let words = self.resolved(&r[..n])?;
            node.text.push_str(&words);
            self.at += n;
            let r = self.rest();
            if r.starts_with("<!--") {
                self.past(4, "-->")?;
            } else if r.starts_with("<![CDATA[") {
                node.text.push_str(self.past(9, "]]>")?);
            } else if r.starts_with("<?") {
                self.past(2, "?>")?;
            } else if r.starts_with("</") {
                self.at += 2;
                let end = self.name()?;
                if end != tag {
                    return Err(self.wrong(&format!("</{end}> closes <{tag}> of line {line}")));
                }
                self.spaces_over();
                if !self.rest().starts_with('>') {
                    return Err(self.wrong(&format!("</{end} is not closed")));
                }
                self.at += 1;
                open = false;
            } else {
                let child = self.element(deep + 1)?;
                node.children.push(child);
            }
        }
        self.spaces.truncate(outside);
        Ok(node)
    }

    /// Text with its entities put in.
    fn resolved(&self, raw: &str) -> Result<String, String> {
        if !raw.contains('&') {
            return Ok(raw.replace("\r\n", "\n"));
        }
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(i) = rest.find('&') {
            out.push_str(&rest[..i]);
            let end = rest[i..].find(';').ok_or_else(|| self.wrong("\"&\" is not written as &amp;"))?;
            let name = &rest[i + 1..i + end];
            let number = name.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or_else(|| name.strip_prefix('#').map(str::parse));
            out.push(match (name, number) {
                ("amp", _) => '&',
                ("lt", _) => '<',
                ("gt", _) => '>',
                ("quot", _) => '"',
                ("apos", _) => '\'',
                (_, Some(Ok(n))) => char::from_u32(n).ok_or_else(|| self.wrong(&format!("&{name}; is no sign")))?,
                _ => return Err(self.wrong(&format!("&{name}; is not known"))),
            });
            rest = &rest[i + end + 1..];
        }
        out.push_str(rest);
        Ok(out.replace("\r\n", "\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_read_with_its_prefixes_and_entities() {
        let d = read(
            "\u{feff}<?xml version=\"1.0\"?>\n<!-- first -->\n<a:ids xmlns:a='http://x' xmlns=\"http://y\">\n  <a:t k=\"1 &lt; 2\">Ж&amp;&#233;<![CDATA[<b>]]></a:t><p a:q='r'/>\n</a:ids>\n<!-- last -->"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!((d.name.as_str(), d.space.as_str(), d.line), ("ids", "http://x", 3));
        assert_eq!(d.words("t").unwrap(), "Ж&é<b>");
        assert_eq!(d.child("t").unwrap().attr("k"), Some("1 < 2"));
        let p = d.child("p").unwrap();
        assert_eq!((p.space.as_str(), p.attr("q"), p.line), ("http://y", Some("r"), 4));
    }

    #[test]
    fn a_file_of_another_encoding_is_read() {
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain("<a>Стена</a>".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(read(&wide).unwrap().text, "Стена");
        assert!(read(&[b'<', b'a', b'>', 0xD1, b'<']).is_err());
    }

    #[test]
    fn what_is_wrong_is_told_with_its_line() {
        for (text, words) in [
            ("<a>\n<b>\n</a>", "line 3: </a> closes <b> of line 2"),
            ("<a>", "line 1: <a> of line 1 has no end"),
            ("<a b=1/>", "line 1: the value of b is not in quotes"),
            ("<!DOCTYPE a [<!ENTITY x \"y\">]><a/>", "line 1: a document type is not read"),
            ("<a>&x;</a>", "line 1: &x; is not known"),
            ("<p:a/>", "line 1: the prefix \"p\" stands for nothing"),
            ("ISO-10303-21;", "line 1: the file does not begin as XML does"),
            ("<a/><b/>", "line 1: something stands after the end of the document"),
            ("<a", "line 1: <a is not closed"),
        ] {
            assert_eq!(read(text.as_bytes()).unwrap_err(), words, "{text}");
        }
        let deep = "<a>".repeat(300);
        assert!(read(deep.as_bytes()).unwrap_err().contains("too many"));
    }
}
