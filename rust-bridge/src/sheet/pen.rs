// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A sheet on its way: a drawing in millimetres of the building, with letters and lines of the size that they have on
//! paper at its scale. All sheets have the same layers and styles, those of the sheets that SIKKATU draws: one house, one
//! way to read its drawings.

use acadrust::document::CadDocument;
use acadrust::entities::{BoundaryEdge, BoundaryPath, EntityType, Hatch, PolylineEdge};
use acadrust::io::dxf::DxfWriter;
use acadrust::tables::{DimStyle, LineType, LineTypeElement, TextStyle};
use acadrust::types::{DxfVersion, Vector2, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Value};

use super::place::{add, grow, len, mul, sub, unit, Box4, Shape, NOTHING, P2};

/// The GlobalId of the element that something on the sheet shows.
pub(crate) type Of = Option<String>;

pub(crate) const STYLE: &str = "SKT_DIM";
pub(crate) const LETTERS: &str = "SKT";
pub(crate) const DASHDOT: &str = "SKT_DASHDOT";
pub(crate) const WALL: &str = "WALL";
/// What is cut is filled, each wall and column by itself: its fill knows the element of the model.
pub(crate) const BODY: &str = "HATCH-CUT";
pub(crate) const COLUMN: &str = "COL";
/// The layers in front of a wall; only a drawing that has some has it.
pub(crate) const LAYER: &str = "WALL-LAYER";
pub(crate) const DOOR: &str = "DOOR";
pub(crate) const GLASS: &str = "WINDOW";
pub(crate) const STAIR: &str = "STAIR";
pub(crate) const FLOOR: &str = "FLOOR";
pub(crate) const THING: &str = "FURN";
pub(crate) const AXES: &str = "AXIS";
pub(crate) const DIMS: &str = "DIM";
pub(crate) const MARKS: &str = "TEXT";
pub(crate) const ROOMS: &str = "ROOM";
pub(crate) const TABLE: &str = "TABLE";
pub(crate) const TITLE: &str = "TITLE";
/// The frame and the lines of the title block.
pub(crate) const FRAME: &str = "FRAME";
/// The edge of the paper: seen on the screen, never printed.
pub(crate) const PAPER: &str = "PAPER";

pub(crate) struct Sheet {
    pub doc: CadDocument,
    /// Millimetres of the building to one of the paper.
    pub k: f64,
    /// What one that is given counts for: 1 while a view is drawn, `k` while something of the paper is ([`Sheet::on_paper`]).
    zoom: f64,
    /// Where what is drawn is put.
    pub shift: P2,
    pub frame: Box4,
    /// What is drawn from here on shows this element of the model, or none.
    pub of: Of,
    /// What else is said of it, in the same record.
    pub said: Vec<String>,
}

impl Sheet {
    /// An empty sheet with the layers and styles of all the others.
    pub(crate) fn blank(k: f64) -> Result<Sheet, String> {
        let mut doc = crate::draw_ops::new_document(&json!({"units": "mm"})).map_err(|e| e.1)?;
        styles(&mut doc, k);
        Ok(Sheet { doc, k, zoom: 1.0, shift: [0.0, 0.0], frame: NOTHING, of: None, said: Vec::new() })
    }

    /// A sheet that is there already: more is written on it. Its letters are ours.
    pub(crate) fn over(mut doc: CadDocument, k: f64) -> Sheet {
        let _ = crate::sketch::ensure_app(&mut doc);
        if !doc.text_styles.contains(LETTERS) {
            let mut letters = TextStyle::new(LETTERS);
            letters.handle = doc.allocate_handle();
            letters.font_file = "tahoma.ttf".into();
            letters.true_type_font = "Tahoma".into();
            let _ = doc.text_styles.add(letters);
        }
        Sheet { doc, k, zoom: 1.0, shift: [0.0, 0.0], frame: NOTHING, of: None, said: Vec::new() }
    }

    /// Draws words that send the reader to a sheet of the same set, by its number there.
    pub fn leading(&mut self, no: usize, draw: impl FnOnce(&mut Sheet)) {
        self.said.push(format!("no:{no}"));
        draw(self);
        self.said.pop();
    }

    /// Draws in millimetres of the paper from this corner on, whatever the scale.
    pub(crate) fn on_paper<R>(&mut self, corner: P2, draw: impl FnOnce(&mut Sheet) -> R) -> R {
        let was = (std::mem::replace(&mut self.zoom, self.k), std::mem::replace(&mut self.shift, corner));
        let out = draw(self);
        (self.zoom, self.shift) = was;
        out
    }

    /// The box that something takes, without leaving it on the sheet.
    pub(crate) fn measured(k: f64, draw: impl FnOnce(&mut Sheet)) -> Result<Box4, String> {
        let mut s = Sheet::blank(k)?;
        draw(&mut s);
        Ok(s.frame)
    }

    pub(crate) fn layer(&mut self, name: &str, aci: i64, lineweight: i64) {
        let _ = crate::draw_ops::add_layer(&mut self.doc, &json!({"name": name, "aci": aci, "lineweight": lineweight}));
    }

    /// How wide and how high it is on the paper.
    pub(crate) fn size(&self) -> [f64; 2] {
        [((self.frame[2] - self.frame[0]) / self.k).ceil(), ((self.frame[3] - self.frame[1]) / self.k).ceil()]
    }

    /// The drawing as the text of a DXF.
    pub(crate) fn write(mut self) -> Result<String, String> {
        reach(&mut self.doc, &self.frame);
        text_of(self.doc)
    }

    fn at(&mut self, p: P2) -> P2 {
        let q = add(mul(p, self.zoom), self.shift);
        grow(&mut self.frame, q);
        q
    }

    /// Something reaches as far as this: the number of a dimension, whose place is only known when it is drawn.
    pub(crate) fn takes(&mut self, p: P2) {
        self.at(p);
    }

    fn add(&mut self, ty: &str, layer: &str, geom: Value) -> Option<acadrust::types::Handle> {
        let (h, _) = crate::draw_ops::add(&mut self.doc, &json!({"type": ty, "layer": layer, "geom": geom})).ok()?;
        let h = crate::draw_ops::parse_handle(&h).ok()?;
        if let Some(e) = self.doc.get_entity_mut(h) {
            if let EntityType::Text(t) = e {
                t.style = LETTERS.into();
            }
            link(e, &self.of, &self.said);
        }
        Some(h)
    }

    pub(crate) fn line(&mut self, layer: &str, a: P2, b: P2) {
        if len(sub(a, b)) > 1e-6 {
            let (a, b) = (self.at(a), self.at(b));
            self.add("LINE", layer, json!({"start": a, "end": b}));
        }
    }

    pub(crate) fn dashed(&mut self, layer: &str, a: P2, b: P2) {
        self.strokes(layer, a, b, 2.0, 1.0);
    }

    /// Short strokes of their own, so long on the paper: the scale of linetypes differs from program to program.
    pub(crate) fn strokes(&mut self, layer: &str, a: P2, b: P2, on: f64, off: f64) {
        let (l, d) = (len(sub(b, a)), unit(sub(b, a)));
        let (on, off) = (on * self.k / self.zoom, off * self.k / self.zoom);
        let mut t = 0.0;
        while t < l {
            self.line(layer, add(a, mul(d, t)), add(a, mul(d, (t + on).min(l))));
            t += on + off;
        }
    }

    pub(crate) fn outline(&mut self, layer: &str, c: &[P2]) {
        let pts: Vec<P2> = c.iter().map(|p| self.at(*p)).collect();
        if pts.len() > 2 {
            self.add("LWPOLYLINE", layer, json!({"pts": pts, "closed": true}));
        }
    }

    /// A line of several stretches that is one thing: a bar with its bends.
    pub(crate) fn path(&mut self, layer: &str, c: &[P2]) {
        let pts: Vec<P2> = c.iter().map(|p| self.at(*p)).collect();
        if pts.len() > 1 {
            self.add("LWPOLYLINE", layer, json!({"pts": pts, "closed": false}));
        }
    }

    pub(crate) fn shape(&mut self, layer: &str, s: &Shape) {
        for c in s {
            self.outline(layer, c);
        }
    }

    pub(crate) fn filled(&mut self, layer: &str, s: &Shape) {
        let mut h = Hatch::solid();
        for (i, c) in s.iter().enumerate() {
            let v: Vec<Vector2> = c.iter().map(|p| self.at(*p)).map(|p| Vector2::new(p[0], p[1])).collect();
            let mut b = BoundaryPath::new();
            b.flags.set_polyline(true);
            b.flags.set_external(i == 0);
            b.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(v, true)));
            h.paths.push(b);
        }
        h.common.layer = layer.into();
        let mut e = EntityType::Hatch(Box::new(h));
        link(&mut e, &self.of, &self.said);
        let _ = self.doc.add_entity(e);
    }

    pub(crate) fn arc(&mut self, layer: &str, c: P2, r: f64, a0: f64, a1: f64) {
        let c = self.at(c);
        self.add("ARC", layer, json!({"center": c, "radius": r * self.zoom, "a0": a0, "a1": a1}));
    }

    pub(crate) fn circle(&mut self, layer: &str, c: P2, r: f64) {
        self.at(add(c, [r, r]));
        self.at(sub(c, [r, r]));
        let c = add(mul(c, self.zoom), self.shift);
        // the ring of an axis is a full line, whatever its layer has
        if let Some(h) = self.add("CIRCLE", layer, json!({"center": c, "radius": r * self.zoom})) {
            if let Some(e) = self.doc.get_entity_mut(h) {
                e.common_mut().linetype = "Continuous".into();
            }
        }
    }

    /// A line that is thinner or thicker than its layer, in hundredths of a millimetre.
    pub(crate) fn line_of(&mut self, layer: &str, a: P2, b: P2, width: i64) {
        let (a, b) = (self.at(a), self.at(b));
        if let Some(h) = self.add("LINE", layer, json!({"start": a, "end": b})) {
            let _ = crate::draw_ops::set_lineweight(&mut self.doc, h, &json!({"value": width}));
        }
    }

    /// A row of letters `cap` high that is read from below upwards; its lower end is at the point, its baseline on the right.
    pub(crate) fn text_up(&mut self, layer: &str, p: P2, cap: f64, s: &str) {
        if s.is_empty() {
            return;
        }
        self.at(add(p, [-cap, crate::font::text_width(s, cap)]));
        let at = self.at(p);
        self.add("TEXT", layer, json!({"at": at, "height": cap * self.zoom, "text": s, "rot": 90.0}));
    }

    /// Words in a box: in rows, with the first of the heights at which they go in. `false`: they do not even at the least
    /// one, and are made as small as it takes.
    pub(crate) fn words_in(&mut self, layer: &str, b: &Box4, caps: &[f64], s: &str, side: Side) -> bool {
        let s = s.trim();
        if s.is_empty() {
            return true;
        }
        let (w, h) = if side == Side::Up { (b[3] - b[1], b[2] - b[0]) } else { (b[2] - b[0], b[3] - b[1]) };
        let pad = pad(w);
        let set = Set::of(s, w - 2.0 * pad, h - 0.6, caps);
        // the middle of the rows is that of the box
        let high = set.cap + ROW * set.cap * (set.rows.len() - 1) as f64;
        for (i, row) in set.rows.iter().enumerate() {
            let down = (h - high) / 2.0 + set.cap + ROW * set.cap * i as f64;
            let wide = crate::font::text_width(row, set.cap);
            let along = if side == Side::Left { pad.max(1.0) } else { (w - wide) / 2.0 };
            match side {
                Side::Up => self.text_up(layer, [b[0] + down, b[1] + along], set.cap, row),
                _ => self.text(layer, [b[0] + along, b[3] - down], set.cap, row, false),
            }
        }
        set.fits
    }

    /// A row of letters `cap` high (on the building); `mid`: its middle is at the point, else its left end.
    pub(crate) fn text(&mut self, layer: &str, p: P2, cap: f64, s: &str, mid: bool) {
        if s.is_empty() {
            return;
        }
        let w = crate::font::text_width(s, cap);
        let p = if mid { [p[0] - w / 2.0, p[1] - cap / 2.0] } else { p };
        self.at(add(p, [w, cap]));
        let at = self.at(p);
        self.add("TEXT", layer, json!({"at": at, "height": cap * self.zoom, "text": s}));
    }

    /// A dimension with words of its own in place of the number: `7×100=700`.
    pub(crate) fn dim_says(&mut self, level: bool, a: f64, b: f64, from: f64, line: f64, says: &str) {
        let before = self.doc.entities().count();
        self.dim(level, a, b, from, line, 0, 0.0);
        let last = self.doc.entities().skip(before).find(|e| matches!(e, EntityType::Dimension(_))).map(|e| e.common().handle);
        if let Some(EntityType::Dimension(d)) = last.and_then(|h| self.doc.get_entity_mut(h)) {
            d.base_mut().set_text_override(Some(says.into()));
        }
    }

    /// A dimension along x (`level`) or y between two places, its line at `line`. `lift`: its number is moved up by so many
    /// rows, because the next one is too near; `aside`: the number stands so far beside the middle.
    pub(crate) fn dim(&mut self, level: bool, a: f64, b: f64, from: f64, line: f64, lift: usize, aside: f64) {
        let p = |t: f64| if level { [t, from] } else { [from, t] };
        let (pa, pb) = (self.at(p(a)), self.at(p(b)));
        self.at(if level { [a, line] } else { [line, a] });
        let kind = if level { "horizontal" } else { "vertical" };
        let Some(h) = self.add("DIMENSION", DIMS, json!({"kind": kind, "p1": pa, "p2": pb, "offset": line - from})) else { return };
        let (k, shift) = (self.k, self.shift);
        if let Some(EntityType::Dimension(d)) = self.doc.get_entity_mut(h) {
            let base = d.base_mut();
            base.style_name = STYLE.into();
            if lift > 0 || aside != 0.0 {
                // over the line for the level ones, left of it for the upright ones
                let up = (if lift > 0 { 2.2 } else { 1.875 } + 3.2 * lift as f64) * k;
                let mid = (a + b) / 2.0 + aside;
                let q = if level { [mid, line + up] } else { [line - up, mid] };
                base.text_middle_point = acadrust::types::Vector3::new(q[0] + shift[0], q[1] + shift[1], 0.0);
                base.text_user_positioned = true;
            }
        }
    }
}

/// How far the drawing reaches, for the programs that look there before they draw.
pub(crate) fn reach(doc: &mut CadDocument, b: &Box4) {
    if b.iter().all(|x| x.is_finite()) && b[0] < b[2] {
        doc.header.model_space_extents_min = Vector3::new(b[0], b[1], 0.0);
        doc.header.model_space_extents_max = Vector3::new(b[2], b[3], 0.0);
    }
}

/// The drawing as the text of a DXF, its dimensions with pictures for the programs that draw none of their own.
pub(crate) fn text_of(mut doc: CadDocument) -> Result<String, String> {
    crate::dim_build::add_blocks(&mut doc);
    crate::assign_missing_handles(&mut doc);
    let bytes = DxfWriter::new(&doc).write_to_vec().map_err(|e| format!("dxf write: {e}"))?;
    String::from_utf8(bytes).map_err(|e| format!("dxf is not UTF-8: {e}"))
}

/// The air between words and the sides of their box: a narrow box has little to give.
pub(crate) fn pad(w: f64) -> f64 {
    if w > 45.0 { 2.0 } else if w > 15.0 { 1.0 } else { 0.4 }
}

/// Where words stand in their box.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Left,
    Middle,
    /// In the middle, read from below upwards.
    Up,
}

/// From one row of letters to the next, in heights of a capital.
pub(crate) const ROW: f64 = 1.6;

/// Words set in rows for a box.
pub(crate) struct Set {
    pub rows: Vec<String>,
    pub cap: f64,
    pub fits: bool,
}

impl Set {
    pub fn of(s: &str, w: f64, h: f64, caps: &[f64]) -> Set {
        let mut last = Set { rows: vec![s.to_string()], cap: 2.5, fits: false };
        for cap in caps {
            let rows = wrapped(s, *cap, w);
            let wide = rows.iter().map(|r| crate::font::text_width(r, *cap)).fold(0.0, f64::max);
            let high = cap + ROW * cap * (rows.len() - 1) as f64;
            if wide <= w && high <= h {
                return Set { rows: even(s, *cap, w, rows), cap: *cap, fits: true };
            }
            // so much smaller
            let k = (w / wide).min(h / high).min(1.0);
            last = Set { rows, cap: cap * k, fits: false };
        }
        last
    }
}

/// The same number of rows with words shared out evenly: no last row of one short word.
fn even(s: &str, cap: f64, w: f64, rows: Vec<String>) -> Vec<String> {
    let (mut lo, mut hi, mut best) = (w / rows.len() as f64, w, rows);
    if best.len() < 2 {
        return best;
    }
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        let tried = wrapped(s, cap, mid);
        if tried.len() == best.len() && tried.iter().all(|r| crate::font::text_width(r, cap) <= mid) {
            (hi, best) = (mid, tried);
        } else {
            lo = mid;
        }
    }
    best
}

/// The parts of a word that a line may end after: Chinese is written without spaces, a line of it ends after any sign, only a
/// comma or a stop does not begin the next one.
fn parts(word: &str) -> Vec<String> {
    let wide = |c: char| ('\u{2e80}'..='\u{9fff}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c);
    let mut out: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in word.chars() {
        let joined = !wide(c) && !wide(last) || "。，、；：！？）》」".contains(c) || "（《「".contains(last);
        match out.last_mut() {
            Some(l) if joined => l.push(c),
            _ => out.push(c.into()),
        }
        last = c;
    }
    out
}

/// Words in rows that are not wider than `w`; a word that is wider stands alone.
pub(crate) fn wrapped(s: &str, cap: f64, w: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in s.lines() {
        let mut new = true;
        for word in part.split_whitespace() {
            for (i, piece) in parts(word).into_iter().enumerate() {
                let between = if i == 0 { " " } else { "" };
                match out.last_mut() {
                    Some(l) if !new && crate::font::text_width(&format!("{l}{between}{piece}"), cap) <= w => {
                        l.push_str(between);
                        l.push_str(&piece);
                    }
                    _ => out.push(piece),
                }
                new = false;
            }
        }
    }
    if out.is_empty() { vec![String::new()] } else { out }
}

/// XDATA `SKT`: `guid:<GlobalId>`, which element of the model an object of the sheet shows, and what else is said of it.
fn link(e: &mut EntityType, of: &Of, said: &[String]) {
    if of.is_none() && said.is_empty() {
        return;
    }
    let mut rec = ExtendedDataRecord::new("SKT");
    for t in of.iter().map(|g| format!("guid:{g}")).chain(said.iter().cloned()) {
        rec.add_value(XDataValue::String(t));
    }
    e.common_mut().extended_data.upsert_record(rec);
}

fn styles(doc: &mut CadDocument, k: f64) {
    doc.version = DxfVersion::AC1027;
    let _ = crate::sketch::ensure_app(doc);
    let mut letters = TextStyle::new(LETTERS);
    letters.handle = doc.allocate_handle();
    letters.font_file = "tahoma.ttf".into();
    letters.true_type_font = "Tahoma".into();
    let current = letters.handle;
    let _ = doc.text_styles.add(letters);
    doc.header.current_text_style_handle = current;
    // the line of an axis: long, gap, dot, gap, in the millimetres of the model at the scale of the sheet
    let mut lt = LineType::new(DASHDOT);
    lt.handle = doc.allocate_handle();
    lt.description = "Axis __ . __ . __".into();
    for n in [12.0, -3.0, 0.0, -3.0] {
        lt.add_element(if n < 0.0 { LineTypeElement::space(n * k) } else { LineTypeElement::dash(n * k) });
    }
    lt.pattern_length = 18.0 * k;
    let _ = doc.line_types.add(lt);
    let mut ds = DimStyle::new(STYLE);
    ds.handle = doc.allocate_handle();
    ds.dimtxsty_handle = current;
    ds.dimtxsty = LETTERS.into();
    ds.dimtxt = 2.5;
    ds.dimasz = 2.5;
    // strokes and no arrows, as drawings of buildings have them
    ds.dimtsz = 1.2;
    ds.dimexo = 1.25;
    ds.dimexe = 1.25;
    ds.dimgap = 0.625;
    ds.dimscale = k;
    ds.dimdec = 0;
    ds.dimzin = 8;
    // a ladder of numbers to the nearest millimetre
    ds.dimrnd = 1.0;
    // the variables say the same as the style: some programs draw dimensions by them
    let h = &mut doc.header;
    (h.dim_scale, h.dim_text_height, h.dim_arrow_size, h.dim_tick_size) = (ds.dimscale, ds.dimtxt, ds.dimasz, ds.dimtsz);
    (h.dim_ext_line_offset, h.dim_ext_line_extension, h.dim_line_gap) = (ds.dimexo, ds.dimexe, ds.dimgap);
    (h.dim_decimal_places, h.dim_zero_suppression, h.dim_rounding) = (ds.dimdec, ds.dimzin, ds.dimrnd);
    h.current_dimstyle_name.clone_from(&ds.name);
    h.current_dimstyle_handle = ds.handle;
    let _ = doc.dim_styles.add(ds);
    let of = [(WALL, 7, 50), (BODY, 8, 13), (COLUMN, 7, 50), (DOOR, 3, 25), (GLASS, 4, 18), (STAIR, 8, 18), (FLOOR, 8, 18), (THING, 9, 13), (AXES, 1, 13), (DIMS, 8, 13), (MARKS, 7, 18), (ROOMS, 7, 18), (TABLE, 7, 18), (TITLE, 7, 18), (FRAME, 7, 50)];
    for (name, aci, lw) in of {
        let _ = crate::draw_ops::add_layer(doc, &json!({"name": name, "aci": aci, "lineweight": lw}));
    }
    let _ = crate::draw_ops::add_layer(doc, &json!({"name": PAPER, "aci": 8, "lineweight": 13}));
    if let Some(l) = doc.layers.get_mut(PAPER) {
        l.is_plottable = false;
    }
    if let Some(l) = doc.layers.get_mut(AXES) {
        l.line_type = DASHDOT.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_chinese_ends_where_it_is_full() {
        let t = "模板面积按混凝土接触面计算，扣除构件相交处和洞口。构件重叠处的混凝土只计一次。0.5 MPa";
        let rows = wrapped(t, 2.5, 60.0);
        assert!(rows.len() > 1 && rows.iter().all(|r| crate::font::text_width(r, 2.5) <= 60.0), "{rows:?}");
        // nothing is lost, and no line begins with a comma
        assert_eq!(rows.concat().replace(' ', ""), t.replace(' ', ""));
        assert!(rows.iter().all(|r| !r.starts_with(['，', '。'])), "{rows:?}");
        // words with spaces are broken at them alone, as before
        assert_eq!(wrapped("one two three", 2.5, 14.0), ["one two", "three"]);
        assert_eq!(wrapped("Борта снимать", 2.5, 1.0), ["Борта", "снимать"]);
    }
}
