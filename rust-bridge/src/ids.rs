// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Information Delivery Specification (IDS 1.0 of buildingSMART): a file with what a client asks of a model. This module
//! reads the file; `ifc_doc::ifc_ids` checks a model by it.
//!
//! A specification has two halves of the same facets: `applicability` says which objects it is about, `requirements` what
//! they must have. A value is one text (`simpleValue`) or a restriction of XML Schema: a list, patterns, bounds, a length.
//!
//! Files of the drafts 0.9.6 and 0.9.7 are read as well, with a [`Problem`] that says so: they count with `minOccurs` and
//! `maxOccurs` where 1.0 has `cardinality`, and call a property `name` and its type `datatype` or `measure`.
use crate::xml::{self, Node};
use crate::xsd_regex::Pattern;

pub const SPACE: &str = "http://standards.buildingsmart.org/IDS";

/// Something in the file that is not as the standard has it. The app words it by `code` and `args`, `msg` is for a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub code: &'static str,
    pub args: Vec<String>,
    pub line: usize,
    pub msg: String,
    /// The specification cannot be met as it is written; without it the file was understood in spite of the problem.
    pub fatal: bool,
}

#[derive(Debug, Default)]
pub struct Ids {
    pub title: String,
    pub copyright: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub date: Option<String>,
    pub purpose: Option<String>,
    pub milestone: Option<String>,
    pub specs: Vec<Spec>,
    pub problems: Vec<Problem>,
}

/// How often the objects of a specification occur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occurs {
    /// At least one.
    Required,
    Optional,
    /// None at all.
    Prohibited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    Required,
    Optional,
    Prohibited,
}

#[derive(Debug)]
pub struct Spec {
    pub name: String,
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub instructions: Option<String>,
    /// `IFC2X3`, `IFC4`, `IFC4X3_ADD2`.
    pub versions: Vec<String>,
    pub occurs: Occurs,
    pub applies: Vec<Facet>,
    pub requires: Vec<Requirement>,
    pub requires_description: Option<String>,
    pub problems: Vec<Problem>,
    pub line: usize,
}

#[derive(Debug)]
pub struct Requirement {
    pub facet: Facet,
    pub cardinality: Cardinality,
    pub instructions: Option<String>,
    pub line: usize,
}

#[derive(Debug)]
pub struct EntityFacet {
    pub name: Wanted,
    pub predefined: Option<Wanted>,
}

/// How a part hangs on its whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Aggregates,
    Group,
    Contained,
    Nests,
    /// A window through its opening to the wall.
    Opening,
}

#[derive(Debug)]
pub enum Facet {
    Entity(EntityFacet),
    Attribute { name: Wanted, value: Option<Wanted> },
    Classification { system: Wanted, value: Option<Wanted> },
    Property { set: Wanted, name: Wanted, value: Option<Wanted>, data_type: Option<String> },
    Material { value: Option<Wanted> },
    PartOf { relation: Option<Relation>, whole: EntityFacet },
}

/// What a value has to be.
#[derive(Debug)]
pub enum Wanted {
    One(String),
    Limits(Limits),
}

/// A restriction of XML Schema: every kind that is given has to hold, of the patterns and of the list any one.
#[derive(Debug, Default)]
pub struct Limits {
    pub list: Vec<String>,
    pub patterns: Vec<Pattern>,
    /// A bound, and whether it belongs to the range.
    pub least: Option<(String, bool)>,
    pub most: Option<(String, bool)>,
    pub length: Option<usize>,
    pub shortest: Option<usize>,
    pub longest: Option<usize>,
}

/// A value of the model on its way to be compared. Measures are in the units of IDS (SI).
#[derive(Debug, Clone, PartialEq)]
pub enum Got {
    Text(String),
    Real(f64),
    Integer(i64),
    Bool(bool),
}

/// `x == v` of the standard: a relative and a fixed part of one millionth each. The official cases that stand on the very
/// limit pass, so the last digits of a double are left to it.
pub fn near(x: f64, v: f64) -> bool {
    let may = v.abs() * 1e-6 + 1e-6;
    x == v || (x - v).abs() <= may + (v.abs() + may) * 4e-16
}

/// A number as XML Schema writes a double: no comma, no spaces.
pub fn number(s: &str) -> Option<f64> {
    match s {
        "NaN" => return Some(f64::NAN),
        "INF" | "+INF" => return Some(f64::INFINITY),
        "-INF" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    (s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-' | b'e' | b'E'))).then(|| s.parse().ok()).flatten()
}

pub fn integer(s: &str) -> Option<i64> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

pub fn boolean(s: &str) -> Option<bool> {
    match s {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        // not as the standard writes it: such a file is told so, and is understood
        _ if s.eq_ignore_ascii_case("true") => Some(true),
        _ if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

impl Got {
    fn is(&self, s: &str) -> bool {
        match self {
            Got::Text(t) => t == s,
            Got::Real(x) => number(s).is_some_and(|v| near(*x, v)),
            Got::Integer(i) => integer(s) == Some(*i),
            Got::Bool(b) => boolean(s) == Some(*b),
        }
    }

    /// Where it stands to a bound; dates and times are texts that sort as they follow each other.
    fn beside(&self, bound: &str) -> Option<std::cmp::Ordering> {
        match self {
            Got::Text(t) => Some(t.as_str().cmp(bound)),
            Got::Real(x) => x.partial_cmp(&number(bound)?),
            Got::Integer(i) => (*i as f64).partial_cmp(&number(bound)?),
            Got::Bool(_) => None,
        }
    }
}

impl Wanted {
    pub fn fits(&self, got: &Got) -> bool {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let l = match self {
            Wanted::One(s) => return got.is(s),
            Wanted::Limits(l) => l,
        };
        if !l.list.is_empty() && !l.list.iter().any(|s| got.is(s)) {
            return false;
        }
        let text = if let Got::Text(t) = got { Some(t) } else { None };
        // a pattern is about signs: a number has none of its own
        if !l.patterns.is_empty() && !text.is_some_and(|t| l.patterns.iter().any(|p| p.fits(t))) {
            return false;
        }
        let within = |bound: &Option<(String, bool)>, side| match bound {
            None => true,
            Some((b, included)) => got.beside(b).is_some_and(|o| o == side || (*included && o == Equal)),
        };
        if !within(&l.least, Greater) || !within(&l.most, Less) {
            return false;
        }
        if l.length.is_none() && l.shortest.is_none() && l.longest.is_none() {
            return true;
        }
        let Some(n) = text.map(|t| t.chars().count()) else { return false };
        l.length.is_none_or(|x| n == x) && l.shortest.is_none_or(|x| n >= x) && l.longest.is_none_or(|x| n <= x)
    }

    pub fn fits_text(&self, t: &str) -> bool {
        match self {
            Wanted::One(s) => s == t,
            _ => self.fits(&Got::Text(t.to_string())),
        }
    }

    /// The single values it allows, when it allows no others.
    pub fn values(&self) -> Option<Vec<&str>> {
        match self {
            Wanted::One(s) => Some(vec![s]),
            Wanted::Limits(l) if !l.list.is_empty() => Some(l.list.iter().map(String::as_str).collect()),
            _ => None,
        }
    }

    /// For the reply: `{"is"}` or the limits by their names.
    pub fn json(&self) -> serde_json::Value {
        use serde_json::json;
        let l = match self {
            Wanted::One(s) => return json!({"is": s}),
            Wanted::Limits(l) => l,
        };
        let mut out = serde_json::Map::new();
        if !l.list.is_empty() {
            out.insert("one_of".into(), json!(l.list));
        }
        if !l.patterns.is_empty() {
            out.insert("pattern".into(), json!(l.patterns.iter().map(|p| p.source.as_str()).collect::<Vec<_>>()));
        }
        for (bound, with, without) in [(&l.least, "min", "above"), (&l.most, "max", "below")] {
            if let Some((b, included)) = bound {
                out.insert(if *included { with } else { without }.into(), json!(b));
            }
        }
        for (n, name) in [(l.length, "length"), (l.shortest, "min_length"), (l.longest, "max_length")] {
            if let Some(n) = n {
                out.insert(name.into(), json!(n));
            }
        }
        out.into()
    }
}

/// The problems of the specification that is being read.
type Problems = Vec<Problem>;

pub fn problem(code: &'static str, args: &[&str], line: usize, fatal: bool, msg: String) -> Problem {
    Problem { code, args: args.iter().map(|a| a.to_string()).collect(), line, msg, fatal }
}

/// Reads a file. The error is for a file that is no IDS at all; what is wrong within one goes into its problems.
pub fn read(bytes: &[u8]) -> Result<Ids, Problem> {
    let root = xml::read(bytes).map_err(|e| problem("not_xml", &[&e], 0, true, format!("this is not a file of requirements (IDS): {e}")))?;
    if root.name != "ids" {
        return Err(problem("not_ids", &[&root.name], root.line, true, format!("this is not a file of requirements (IDS): it holds <{}>", root.name)));
    }
    let mut out = Ids::default();
    if root.space != SPACE {
        out.problems.push(problem("namespace", &[&root.space], root.line, false, format!("the namespace of the file is \"{}\" and not {SPACE}", root.space)));
    }
    if let Some(i) = root.child("info") {
        out.title = i.words("title").unwrap_or_default();
        out.copyright = i.words("copyright");
        out.version = i.words("version");
        out.description = i.words("description");
        out.author = i.words("author");
        out.date = i.words("date");
        out.purpose = i.words("purpose");
        out.milestone = i.words("milestone");
    }
    let mut draft = false;
    for s in root.child("specifications").into_iter().flat_map(|s| s.all("specification")) {
        out.specs.push(spec(s, &mut draft));
    }
    if out.specs.is_empty() {
        return Err(problem("no_specifications", &[], root.line, true, "the file holds no specification".into()));
    }
    if draft {
        out.problems.push(problem("draft", &[], root.line, false, "the file was written by a draft of the standard (0.9) and is read as IDS 1.0".into()));
    }
    Ok(out)
}

fn spec(n: &Node, draft: &mut bool) -> Spec {
    let mut problems = Problems::new();
    let attr = |k: &str| n.attr(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let empty = Node::default();
    let a = n.child("applicability").unwrap_or(&empty);
    let r = n.child("requirements");
    // 1.0 counts at the applicability, the drafts counted at the specification
    let counted = if a.attr("minOccurs").is_none() && a.attr("maxOccurs").is_none() && (n.attr("minOccurs").is_some() || n.attr("maxOccurs").is_some()) {
        *draft = true;
        n
    } else {
        a
    };
    let (least, most) = (counted.attr("minOccurs").unwrap_or("1"), counted.attr("maxOccurs").unwrap_or("1"));
    let occurs = match (least, most) {
        (_, "0") => Occurs::Prohibited,
        ("0", _) => Occurs::Optional,
        _ => Occurs::Required,
    };
    let applies: Vec<Facet> = a.children.iter().filter_map(|f| facet(f, &mut problems, draft)).collect();
    if applies.is_empty() {
        problems.push(problem("no_applicability", &[], n.line, true, "the specification does not say which objects it is about".into()));
    }
    let mut requires = Vec::new();
    for f in r.into_iter().flat_map(|r| &r.children) {
        let Some(facet) = facet(f, &mut problems, draft) else { continue };
        let old = f.attr("minOccurs").is_some() || f.attr("maxOccurs").is_some();
        *draft |= old && f.attr("cardinality").is_none();
        let cardinality = match (f.attr("cardinality"), f.attr("minOccurs"), f.attr("maxOccurs")) {
            (Some("prohibited"), ..) | (None, _, Some("0")) => Cardinality::Prohibited,
            (Some("optional"), ..) | (None, Some("0"), _) => Cardinality::Optional,
            (Some("required") | None, ..) => Cardinality::Required,
            (Some(x), ..) => {
                problems.push(problem("cardinality", &[x], f.line, true, format!("the cardinality \"{x}\" is not known")));
                Cardinality::Required
            }
        };
        requires.push(Requirement { facet, cardinality, instructions: f.attr("instructions").map(str::to_string).filter(|t| !t.trim().is_empty()), line: f.line });
    }
    if occurs == Occurs::Prohibited && !requires.is_empty() {
        problems.push(problem("prohibited_with_requirements", &[], n.line, true, "the objects are not allowed at all, and yet something is required of them".into()));
    }
    Spec {
        name: attr("name").unwrap_or_default(),
        identifier: attr("identifier"),
        description: attr("description"),
        instructions: attr("instructions"),
        versions: n.attr("ifcVersion").unwrap_or_default().split_whitespace().map(|v| if v.starts_with("IFC4X3") { "IFC4X3_ADD2".to_string() } else { v.to_string() }).collect(),
        occurs,
        applies,
        requires,
        requires_description: r.and_then(|r| r.attr("description")).map(str::to_string).filter(|t| !t.trim().is_empty()),
        problems,
        line: n.line,
    }
}

fn entity(n: &Node, problems: &mut Problems) -> Option<EntityFacet> {
    let name = wanted(n, "name", problems)?;
    Some(EntityFacet { name, predefined: n.child("predefinedType").and_then(|_| wanted(n, "predefinedType", problems)) })
}

fn facet(n: &Node, problems: &mut Problems, draft: &mut bool) -> Option<Facet> {
    let value = |problems: &mut Problems| n.child("value").and_then(|_| wanted(n, "value", problems));
    Some(match n.name.as_str() {
        "entity" => Facet::Entity(entity(n, problems)?),
        "attribute" => Facet::Attribute { name: wanted(n, "name", problems)?, value: value(problems) },
        "classification" => Facet::Classification { system: wanted(n, "system", problems)?, value: value(problems) },
        "material" => Facet::Material { value: value(problems) },
        "property" => {
            let old = n.child("baseName").is_none() && n.child("name").is_some();
            *draft |= old;
            let data_type = ["dataType", "datatype", "measure"].iter().find_map(|k| n.attr(k)).map(|t| t.trim().to_ascii_uppercase()).filter(|t| !t.is_empty());
            *draft |= n.attr("dataType").is_none() && data_type.is_some();
            Facet::Property { set: wanted(n, "propertySet", problems)?, name: wanted(n, if old { "name" } else { "baseName" }, problems)?, value: value(problems), data_type }
        }
        "partOf" => {
            let relation = match n.attr("relation").map(|r| r.trim().to_ascii_uppercase()) {
                None => None,
                Some(r) => match r.as_str() {
                    "IFCRELAGGREGATES" => Some(Relation::Aggregates),
                    "IFCRELASSIGNSTOGROUP" => Some(Relation::Group),
                    "IFCRELCONTAINEDINSPATIALSTRUCTURE" => Some(Relation::Contained),
                    "IFCRELNESTS" => Some(Relation::Nests),
                    "IFCRELVOIDSELEMENT IFCRELFILLSELEMENT" | "IFCRELVOIDSELEMENT" | "IFCRELFILLSELEMENT" => Some(Relation::Opening),
                    other => {
                        problems.push(problem("relation", &[other], n.line, true, format!("the relation {other} is not known")));
                        return None;
                    }
                },
            };
            let whole = n.child("entity").or_else(|| {
                problems.push(problem("missing", &["entity", "partOf"], n.line, true, "<entity> is missing in <partOf>".into()));
                None
            })?;
            Facet::PartOf { relation, whole: entity(whole, problems)? }
        }
        other => {
            problems.push(problem("facet", &[other], n.line, true, format!("<{other}> is not a part of a specification")));
            return None;
        }
    })
}

/// The value in the child `name` of a facet.
fn wanted(n: &Node, name: &str, problems: &mut Problems) -> Option<Wanted> {
    let missing = |problems: &mut Problems| {
        problems.push(problem("missing", &[name, &n.name], n.line, true, format!("<{name}> is missing in <{}>", n.name)));
        None
    };
    let Some(v) = n.child(name) else { return missing(problems) };
    if let Some(s) = v.child("simpleValue") {
        return Some(Wanted::One(s.text.clone()));
    }
    let Some(r) = v.child("restriction") else {
        // the drafts and careless files write the text without a simpleValue
        let t = v.text.trim();
        return if t.is_empty() { missing(problems) } else { Some(Wanted::One(t.to_string())) };
    };
    let mut l = Limits::default();
    for c in &r.children {
        let value = c.attr("value").unwrap_or_default().to_string();
        let count = |problems: &mut Problems| {
            let n = value.trim().parse().ok();
            if n.is_none() {
                problems.push(problem("length", &[&value], c.line, true, format!("\"{value}\" is no length")));
            }
            n
        };
        match c.name.as_str() {
            "enumeration" => l.list.push(value),
            "pattern" => match Pattern::new(&value) {
                Ok(p) => {
                    if value.starts_with('^') || value.ends_with('$') && !value.ends_with("\\$") {
                        problems.push(problem("pattern_anchor", &[&value], c.line, false, format!("in the pattern {value} the signs ^ and $ stand for themselves: a pattern of XML Schema always means the whole text")));
                    }
                    l.patterns.push(p);
                }
                Err(e) => problems.push(problem("pattern", &[&value, &e], c.line, true, format!("the pattern {value} is not correct: {e}"))),
            },
            "minInclusive" => l.least = Some((value, true)),
            "minExclusive" => l.least = Some((value, false)),
            "maxInclusive" => l.most = Some((value, true)),
            "maxExclusive" => l.most = Some((value, false)),
            "length" => l.length = count(problems),
            "minLength" => l.shortest = count(problems),
            "maxLength" => l.longest = count(problems),
            "annotation" => {}
            other => problems.push(problem("restriction", &[other], c.line, false, format!("the restriction {other} is not a part of IDS and is left out"))),
        }
    }
    Some(Wanted::Limits(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(spec: &str) -> Vec<u8> {
        format!("<ids xmlns='{SPACE}' xmlns:xs='http://www.w3.org/2001/XMLSchema'><info><title>T</title></info><specifications>{spec}</specifications></ids>").into_bytes()
    }

    #[test]
    fn numbers_are_equal_as_the_standard_has_it() {
        for (x, v, same) in [(42.00004, 42.0, true), (42.00005, 42.0, false), (0.000001, 0.0, true), (0.0000011, 0.0, false), (-1000001.000001, -1000000.0, true), (-1000001.1, -1000000.0, false)] {
            assert_eq!(near(x, v), same, "{x} {v}");
        }
        assert_eq!([number("42."), number("1.2345E3"), number("42,3"), number("e"), number(" 1")], [Some(42.0), Some(1234.5), None, None, None]);
        assert_eq!([integer("42"), integer("-7"), integer("42.0"), integer("")], [Some(42), Some(-7), None, None]);
    }

    #[test]
    fn limits_hold_together() {
        let limits = |inner: &str| {
            let ids = read(&file(&format!("<specification name='s' ifcVersion='IFC4'><applicability><attribute><name><simpleValue>Name</simpleValue></name><value><xs:restriction base='xs:string'>{inner}</xs:restriction></value></attribute></applicability></specification>"))).unwrap();
            let s = ids.specs.into_iter().next().unwrap();
            assert_eq!(s.problems, [], "{inner}");
            match s.applies.into_iter().next().unwrap() {
                Facet::Attribute { value: Some(v), .. } => v,
                other => panic!("{other:?}"),
            }
        };
        let t = |s: &str| Got::Text(s.into());
        let both = limits("<xs:pattern value='[a-z]+'/><xs:pattern value='[0-9]+'/><xs:maxLength value='3'/>");
        assert_eq!([t("abc"), t("12"), t("abcd"), t("a1"), Got::Integer(12)].map(|g| both.fits(&g)), [true, true, false, false, false]);
        let range = limits("<xs:minExclusive value='0'/><xs:maxInclusive value='10'/>");
        assert_eq!([Got::Real(0.0), Got::Real(0.0000001), Got::Integer(10), Got::Real(10.0000001)].map(|g| range.fits(&g)), [false, true, true, false]);
        let dates = limits("<xs:minInclusive value='2026-01-01'/>");
        assert_eq!([t("2025-12-31"), t("2026-12-23")].map(|g| dates.fits(&g)), [false, true]);
        assert_eq!(limits("<xs:enumeration value='1'/><xs:enumeration value='2'/>").json(), serde_json::json!({"one_of": ["1", "2"]}));
    }

    #[test]
    fn a_draft_of_the_standard_is_read_and_said() {
        let ids = read(&file(
            "<specification name='s' ifcVersion='IFC2X3 IFC4' minOccurs='0' maxOccurs='unbounded'><applicability><entity><name>IFCWALL</name></entity></applicability>\
             <requirements><property datatype='IfcLabel' minOccurs='0' maxOccurs='1'><propertySet><simpleValue>P</simpleValue></propertySet><name><simpleValue>N</simpleValue></name></property>\
             <material minOccurs='0' maxOccurs='0'/></requirements></specification>",
        ))
        .unwrap();
        assert_eq!(ids.problems.iter().map(|p| p.code).collect::<Vec<_>>(), ["draft"]);
        let s = &ids.specs[0];
        assert_eq!((s.occurs, s.requires[0].cardinality, s.requires[1].cardinality), (Occurs::Optional, Cardinality::Optional, Cardinality::Prohibited));
        assert!(matches!(&s.requires[0].facet, Facet::Property { data_type: Some(t), .. } if t == "IFCLABEL"));
    }

    #[test]
    fn what_is_wrong_in_a_file_is_told() {
        assert_eq!(read(b"ISO-10303-21;").unwrap_err().code, "not_xml");
        assert_eq!(read(b"<html/>").unwrap_err().code, "not_ids");
        assert_eq!(read(&file("")).unwrap_err().code, "no_specifications");
        let ids = read(&file(
            "<specification name='s' ifcVersion='IFC4'><applicability><entity/><door/></applicability><requirements><attribute cardinality='often'><name><xs:restriction base='xs:string'><xs:pattern value='(a'/><xs:totalDigits value='2'/></xs:restriction></name></attribute></requirements></specification>",
        ))
        .unwrap();
        assert_eq!(ids.specs[0].problems.iter().map(|p| (p.code, p.fatal)).collect::<Vec<_>>(), [("missing", true), ("facet", true), ("no_applicability", true), ("pattern", true), ("restriction", false), ("cardinality", true)]);
    }
}
