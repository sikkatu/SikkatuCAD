// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Dimensions that have no ready-made anonymous block (`*D...`): the ones this program draws itself and the ones
//! other programs leave without a block. The text follows the dimension style (value times `DIMLFAC`, rounded to
//! `DIMRND`, `DIMDEC` decimals, `DIMZIN`, `DIMDSEP`, `DIMPOST`, `<>` in an override) and the arrows follow
//! `DIMTSZ` (a tick) or `DIMASZ` (a filled triangle), both times `DIMSCALE`. A dimension that has a block is drawn
//! from the block, as before. Linear and aligned dimensions, radii, diameters, angles and arc lengths are built here;
//! the others keep the simple drawing of the library.
use acadrust::document::CadDocument;
use acadrust::entities::Dimension;
use acadrust::tables::DimStyle;
use acadrust::types::Vector3;

/// The numbers of a dimension style that decide how a dimension looks.
#[derive(Debug, Clone)]
pub struct Style {
    pub lfac: f64,
    pub rnd: f64,
    pub dec: usize,
    pub zin: i16,
    pub dsep: char,
    pub post: String,
    pub tsz: f64,
    pub asz: f64,
    pub scale: f64,
    pub txt: f64,
    pub exo: f64,
    pub exe: f64,
    pub gap: f64,
    /// The decimals of an angle and which of its zeros are not written (`DIMADEC`, `DIMAZIN`).
    pub adec: usize,
    pub azin: i16,
}

impl Style {
    /// The style a dimension names, else `Standard`, else the defaults of the library.
    pub fn of(doc: &CadDocument, name: &str) -> Style {
        let found: Option<&DimStyle> = doc.dim_styles.get(name).or_else(|| doc.dim_styles.get("Standard"));
        let fallback;
        let s = match found {
            Some(s) => s,
            None => {
                fallback = DimStyle::new("Standard");
                &fallback
            }
        };
        Style::from(s)
    }
}

impl From<&DimStyle> for Style {
    fn from(s: &DimStyle) -> Style {
        let positive = |v: f64, default: f64| if v.is_finite() && v > 0.0 { v } else { default };
        Style {
            lfac: if s.dimlfac.is_finite() && s.dimlfac != 0.0 { s.dimlfac.abs() } else { 1.0 },
            rnd: if s.dimrnd.is_finite() && s.dimrnd > 0.0 { s.dimrnd } else { 0.0 },
            dec: s.dimdec.clamp(0, 16) as usize,
            zin: s.dimzin,
            dsep: match s.dimdsep {
                44 => ',',
                _ => '.',
            },
            post: s.dimpost.clone(),
            tsz: if s.dimtsz.is_finite() && s.dimtsz > 0.0 { s.dimtsz } else { 0.0 },
            asz: positive(s.dimasz, 0.18),
            scale: positive(s.dimscale, 1.0),
            txt: positive(s.dimtxt, 2.5),
            exo: if s.dimexo.is_finite() && s.dimexo >= 0.0 { s.dimexo } else { 0.0625 },
            exe: if s.dimexe.is_finite() && s.dimexe >= 0.0 { s.dimexe } else { 0.18 },
            gap: if s.dimgap.is_finite() && s.dimgap > 0.0 { s.dimgap } else { 0.09 },
            // -1: as many as a length has
            adec: usize::try_from(s.dimadec).unwrap_or(s.dimdec.max(0) as usize).min(8),
            azin: s.dimazin,
        }
    }
}

/// The style for a dimension of `length` that this program draws: text and arrows about a thirtieth of the length (rounded to
/// 1, 2, 2.5 or 5 times a power of ten), so that it reads on a drawing in millimetres and on one in metres alike.
pub fn style_for(length: f64) -> DimStyle {
    let raw = if length.is_finite() && length > 0.0 { length / 30.0 } else { 2.5 };
    let mag = 10f64.powf(raw.log10().floor());
    let nice = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs()))
        .unwrap_or(2.5);
    let mut st = DimStyle::new(format!("SKT_{}", format!("{nice:e}").replace('.', "_")));
    st.dimtxt = nice;
    st.dimasz = nice;
    st.dimexo = nice / 4.0;
    st.dimexe = nice / 2.0;
    st.dimgap = nice / 4.0;
    st.dimscale = 1.0;
    st.dimdec = 2;
    st.dimzin = 8;
    st.dimadec = 1;
    st.dimazin = 2;
    st
}

/// [`style_for`] in the drawing: made when it has none of that size yet; returns the name.
pub fn sized_style(doc: &mut CadDocument, length: f64) -> String {
    let mut st = style_for(length);
    let name = st.name.clone();
    if doc.dim_styles.get(&name).is_none() {
        st.handle = doc.allocate_handle();
        st.dimtxsty_handle = doc.header.current_text_style_handle;
        let _ = doc.dim_styles.add(st);
    }
    name
}

/// The number of a dimension as the style writes it: `3000`, `3000.50`, `12,5`.
pub fn number_text(measure: f64, st: &Style) -> String {
    let mut v = measure * st.lfac;
    if st.rnd > 0.0 {
        v = (v / st.rnd).round() * st.rnd;
    }
    let mut s = format!("{:.*}", st.dec, v);
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
        s.remove(0); // "-0.00" is "0.00"
    }
    if st.zin & 8 != 0 && s.contains('.') {
        // DIMZIN bit 8: no zeros at the end (and no bare decimal point)
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if st.zin & 4 != 0 {
        // bit 4: no zero before the decimal point
        if let Some(rest) = s.strip_prefix("0.") {
            s = format!(".{rest}");
        } else if let Some(rest) = s.strip_prefix("-0.") {
            s = format!("-.{rest}");
        }
    }
    if st.dsep != '.' {
        s = s.replace('.', &st.dsep.to_string());
    }
    s
}

/// The text of a dimension: the measurement with the prefix or suffix of `DIMPOST`, or the user's text where
/// `<>` stands for that, or the user's text alone. A single space hides the text.
pub fn text_of(measure: f64, user: Option<&str>, st: &Style) -> String {
    let n = number_text(measure, st);
    let measured = if st.post.is_empty() {
        n
    } else if st.post.contains("<>") {
        st.post.replace("<>", &n)
    } else {
        format!("{n}{}", st.post)
    };
    match user {
        None | Some("") => measured,
        Some(" ") => String::new(),
        Some(t) if t.contains("<>") => t.replace("<>", &measured),
        Some(t) => t.to_string(),
    }
}

/// What a dimension is made of.
#[derive(Debug, Clone)]
pub enum Part {
    Line([f64; 6]),
    /// Flat x, y, z triples.
    Poly(Vec<f64>, bool),
    /// Centre, radius, from and to in degrees, counter-clockwise.
    Arc { c: [f64; 3], r: f64, a0: f64, a1: f64 },
    /// Where the text starts (the left end of its baseline), the text, its height, its angle in degrees and its width
    /// (the font of the core): the row is centred on its place by that width (С22).
    Text { p: [f64; 3], s: String, h: f64, rot: f64, w: Option<f64> },
}

type V2 = [f64; 2];

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn mul(a: V2, k: f64) -> V2 {
    [a[0] * k, a[1] * k]
}

fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn len(a: V2) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V2) -> Option<V2> {
    let l = len(a);
    (l > 1e-12).then(|| [a[0] / l, a[1] / l])
}

fn xy(p: Vector3) -> V2 {
    [p.x, p.y]
}

fn turn(a: f64) -> V2 {
    [crate::exact::cos(a), crate::exact::sin(a)]
}

fn angle(v: V2) -> f64 {
    crate::exact::atan2(v[1], v[0])
}

/// What the drawing of a dimension is put together of.
struct Drawn<'a> {
    st: &'a Style,
    z: f64,
    out: Vec<Part>,
}

impl Drawn<'_> {
    fn line(&mut self, a: V2, b: V2) {
        self.out.push(Part::Line([a[0], a[1], self.z, b[0], b[1], self.z]));
    }

    fn arrow_size(&self) -> f64 {
        self.st.asz * self.st.scale
    }

    /// The end of a dimension line at `tip`: its body lies towards `dir`.
    fn arrow(&mut self, tip: V2, dir: V2) {
        self.arrow_on(tip, dir, [-dir[1], dir[0]]);
    }

    /// The same; `v`, across the line, says which corner of the triangle comes first.
    fn arrow_on(&mut self, tip: V2, dir: V2, v: V2) {
        if self.st.tsz > 0.0 {
            let t = mul(unit(add(dir, v)).unwrap_or(dir), self.st.tsz * self.st.scale);
            self.line(sub(tip, t), add(tip, t));
            return;
        }
        let size = self.arrow_size();
        let back = add(tip, mul(dir, size));
        let (l, r) = (add(back, mul(v, size / 6.0)), sub(back, mul(v, size / 6.0)));
        self.out.push(Part::Poly(vec![tip[0], tip[1], self.z, l[0], l[1], self.z, r[0], r[1], self.z], true));
    }

    fn arc(&mut self, c: V2, r: f64, a0: f64, a1: f64) {
        self.out.push(Part::Arc { c: [c[0], c[1], self.z], r, a0: a0.to_degrees(), a1: a1.to_degrees() });
    }

    fn text_height(&self) -> f64 {
        self.st.txt * self.st.scale
    }

    /// The way of a row that follows a line in the direction `w`, never upside down: along it and up.
    fn upright(w: V2) -> (f64, V2) {
        let mut rot = angle(w).to_degrees();
        while rot > 90.0 + 1e-9 {
            rot -= 180.0;
        }
        while rot <= -90.0 + 1e-9 {
            rot += 180.0;
        }
        (rot, turn(rot.to_radians() + std::f64::consts::FRAC_PI_2))
    }

    /// The text over the point `on` of a line that runs in the direction `w`, or with its middle at `put`.
    fn text(&mut self, text: String, on: V2, w: V2, put: Option<V2>) {
        if text.is_empty() {
            return;
        }
        let h = self.text_height();
        let (rot, up) = Self::upright(w);
        let centre = put.unwrap_or_else(|| add(on, mul(up, self.st.gap * self.st.scale + h / 2.0)));
        // С22: the real width of the row and its capitals centred on the place
        let width = crate::font::text_width(&text, h);
        let start = sub(sub(centre, mul([up[1], -up[0]], width / 2.0)), mul(up, h / 2.0));
        self.out.push(Part::Text { p: [start[0], start[1], self.z], s: text, h, rot, w: Some(width) });
    }

    /// A line from a measured point to the dimension line: a gap at the point, a little past the line.
    fn extension(&mut self, from: V2, to: V2) {
        let (exo, exe) = (self.st.exo * self.st.scale, self.st.exe * self.st.scale);
        let d = sub(to, from);
        if let Some(u) = unit(d).filter(|_| len(d) > exo) {
            self.line(add(from, mul(u, exo)), add(to, mul(u, exe)));
        }
    }

    /// A radius (`from` 0) or a diameter (`from` -r): the line through the middle `c` of the circle, from there to `r` in the
    /// direction `u`, and the number over it. `put` is the middle of the text when the file or the person says it.
    fn across(&mut self, c: V2, u: V2, from: f64, r: f64, text: String, put: Option<V2>) {
        let size = self.arrow_size();
        let half = crate::font::text_width(&text, self.text_height()) / 2.0;
        let whole = from < 0.0;
        let s = match put {
            Some(p) => dot(sub(p, c), u),
            None if 2.0 * half + 2.5 * size < r - from => (from + r - if whole { 0.0 } else { size }) / 2.0,
            None => r + 2.0 * size + half,
        };
        let at = |s: f64| add(c, mul(u, s));
        // the arrows stand inside when there is room, and the line goes on to a number that stands out of the circle
        let room = r - from >= if whole { 3.0 } else { 1.5 } * size;
        let inside = room && (whole || s <= r);
        let (mut a, mut b) = match (inside, whole) {
            (true, _) => (from, r),
            (false, true) => (from - 2.0 * size, r + 2.0 * size),
            (false, false) if s > r => (r, r),
            (false, false) => (from, r + 2.0 * size),
        };
        if s > r {
            b = b.max(s + half);
        } else if s < from {
            a = a.min(s - half);
        }
        self.line(at(a), at(b));
        let towards = if inside { -1.0 } else { 1.0 };
        self.arrow(at(r), mul(u, towards));
        if whole {
            self.arrow(at(from), mul(u, -towards));
        }
        self.text(text, at(s), u, put);
    }

    /// The bent dimension line of an angle or of an arc: from `a0` counter-clockwise by `sweep`, at `r` from `c`.
    fn bent(&mut self, c: V2, r: f64, a0: f64, sweep: f64, text: String, put: Option<V2>) {
        let size = self.arrow_size();
        let inside = r * sweep >= 2.5 * size;
        // where there is no room the arrows come from outside
        let more = if inside { 0.0 } else { 2.0 * size / r };
        self.arc(c, r, a0 - more, a0 + sweep + more);
        let lean = size / (2.0 * r);
        for (a, side) in [(a0, 1.0), (a0 + sweep, -1.0)] {
            let side = if inside { side } else { -side };
            // the body of the arrow follows the bend
            let dir = turn(a + side * (std::f64::consts::FRAC_PI_2 + lean));
            self.arrow(add(c, mul(turn(a), r)), dir);
        }
        let mid = a0 + sweep / 2.0;
        let on = add(c, mul(turn(mid), r));
        self.text(text, on, turn(mid + std::f64::consts::FRAC_PI_2), put);
    }
}

/// Where two lines meet, each through a point in a direction.
fn crossing(p: V2, d: V2, q: V2, e: V2) -> Option<V2> {
    let den = d[0] * e[1] - d[1] * e[0];
    let w = sub(q, p);
    (den.abs() > 1e-9).then(|| add(p, mul(d, (w[0] * e[1] - w[1] * e[0]) / den)))
}

/// The angle that a dimension measures: its corner, from which direction it goes (counter-clockwise) and by how much, how far
/// from the corner its bent line runs, and the two measured points.
pub struct Angle {
    pub corner: [f64; 2],
    pub from: f64,
    pub sweep: f64,
    pub r: f64,
    pub ends: [[f64; 2]; 2],
}

pub fn angle_of(dim: &Dimension) -> Option<Angle> {
    let tau = std::f64::consts::TAU;
    // which side of the two directions the bent line lies in
    let between = |a: f64, b: f64, x: f64| (x - a).rem_euclid(tau) <= (b - a).rem_euclid(tau);
    let (corner, p, q, at) = match dim {
        Dimension::Angular3Pt(d) => (xy(d.angle_vertex), xy(d.first_point), xy(d.second_point), xy(d.definition_point)),
        Dimension::Angular2Ln(d) => {
            let (a, b, e, f, at) = (xy(d.first_point), xy(d.second_point), xy(d.angle_vertex), xy(d.definition_point), xy(d.dimension_arc));
            let (u, v) = (unit(sub(b, a))?, unit(sub(f, e))?);
            let c = crossing(a, u, e, v)?;
            // two lines have four angles: the one with the bent line in it
            let x = sub(at, c);
            let den = u[0] * v[1] - u[1] * v[0];
            let (s, t) = ((x[0] * v[1] - x[1] * v[0]) / den, (u[0] * x[1] - u[1] * x[0]) / den);
            let far = |p: V2, q: V2, w: V2| if dot(sub(p, c), w) > dot(sub(q, c), w) { p } else { q };
            let side = |p: V2, q: V2, w: V2, k: f64| {
                let w = mul(w, if k < 0.0 { -1.0 } else { 1.0 });
                let p = far(p, q, w);
                if dot(sub(p, c), w) > 0.0 { p } else { add(c, mul(w, 1e-9 * len(x).max(1e-9))) }
            };
            (c, side(a, b, u, s), side(e, f, v, t), at)
        }
        _ => return None,
    };
    let r = len(sub(at, corner));
    let (a, b) = (angle(unit(sub(p, corner))?), angle(unit(sub(q, corner))?));
    let x = angle(unit(sub(at, corner))?);
    let (from, to, ends) = if between(a, b, x) { (a, b, [p, q]) } else { (b, a, [q, p]) };
    Some(Angle { corner, from, sweep: (to - from).rem_euclid(tau), r, ends })
}

/// The number of an angle: `45°`, `22.5°`.
pub fn angle_text(degrees: f64, user: Option<&str>, st: &Style) -> String {
    // DIMAZIN says 1 for the zero before the point and 2 for those at the end, DIMZIN 4 and 8
    let zin = (st.azin & 1) << 2 | (st.azin & 2) << 2;
    let own = Style { lfac: 1.0, rnd: 0.0, dec: st.adec, zin, post: "<>°".into(), ..st.clone() };
    text_of(degrees, user, &own)
}

/// The drawing of a dimension, or `None` for a kind that is not built here.
pub fn parts(dim: &Dimension, st: &Style) -> Option<Vec<Part>> {
    let base = dim.base();
    let own = |sign: &str, measure: f64| {
        let t = text_of(measure, base.text_override(), st);
        if base.text_override().is_some() { t } else { format!("{sign}{t}") }
    };
    let said = (base.text_middle_point != Vector3::ZERO).then(|| xy(base.text_middle_point));
    let put = said.filter(|_| base.text_user_positioned);
    let mut d = Drawn { st, z: dim.definition_point().z, out: Vec::new() };
    match dim {
        Dimension::Aligned(_) | Dimension::Linear(_) => return linear(dim, st),
        Dimension::Radius(x) => {
            let (c, p) = (xy(x.angle_vertex), xy(x.definition_point));
            d.across(c, unit(sub(p, c))?, 0.0, len(sub(p, c)), own("R", x.measurement()), said);
        }
        Dimension::Diameter(x) => {
            let (p, q) = (xy(x.angle_vertex), xy(x.definition_point));
            let r = len(sub(p, q)) / 2.0;
            d.across(mul(add(p, q), 0.5), unit(sub(p, q))?, -r, r, own("Ø", x.measurement()), said);
        }
        Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_) => {
            let a = angle_of(dim)?;
            for (k, p) in a.ends.iter().enumerate() {
                let to = add(a.corner, mul(turn(a.from + a.sweep * k as f64), a.r));
                // a line that reaches past the bent one needs no other
                if len(sub(*p, a.corner)) < a.r {
                    d.extension(*p, to);
                }
            }
            d.bent(a.corner, a.r, a.from, a.sweep, angle_text(a.sweep.to_degrees(), base.text_override(), st), put);
        }
        Dimension::Arc(x) => {
            let c = xy(x.center_point);
            let (p, q) = (xy(x.first_extension_point), xy(x.second_extension_point));
            let r = len(sub(xy(x.definition_point), c));
            let (a0, sweep) = (angle(unit(sub(p, c))?), x.measurement() / len(sub(p, c)));
            for (p, a) in [(p, a0), (q, a0 + sweep)] {
                d.extension(p, add(c, mul(turn(a), r)));
            }
            d.bent(c, r, a0, sweep, own("", x.measurement()), put);
            // the sign of an arc over the number; few fonts have it as a letter
            if let (Some(Part::Text { p, h, rot, w: Some(w), .. }), None) = (d.out.last().cloned(), base.text_override()) {
                let (s, k) = rot.to_radians().sin_cos();
                let top = add([p[0], p[1]], add(mul([k, s], w / 2.0), mul([-s, k], 1.15 * h)));
                let (r, half) = (0.6 * h, 60f64);
                d.out.push(Part::Arc { c: [top[0] + s * 0.5 * r, top[1] - k * 0.5 * r, d.z], r, a0: rot + 90.0 - half, a1: rot + 90.0 + half });
            }
        }
        _ => return None,
    }
    Some(d.out)
}

/// The drawing of a linear or aligned dimension, or `None` for any other kind.
fn linear(dim: &Dimension, st: &Style) -> Option<Vec<Part>> {
    let (base, p1, p2, def, along) = match dim {
        Dimension::Aligned(d) => (&d.base, xy(d.first_point), xy(d.second_point), xy(d.definition_point), unit(sub(xy(d.second_point), xy(d.first_point)))),
        Dimension::Linear(d) => (
            &d.base,
            xy(d.first_point),
            xy(d.second_point),
            xy(d.definition_point),
            Some([crate::exact::cos(d.rotation), crate::exact::sin(d.rotation)]),
        ),
        _ => return None,
    };
    let w = along?;
    let v = [-w[1], w[0]];
    let z = match dim {
        Dimension::Aligned(d) => d.definition_point.z,
        Dimension::Linear(d) => d.definition_point.z,
        _ => 0.0,
    };
    // where the extension lines meet the dimension line, which runs through `def` along `w`
    let a = add(p1, mul(v, dot(sub(def, p1), v)));
    let b = add(p2, mul(v, dot(sub(def, p2), v)));
    let line_len = len(sub(b, a));
    let mut d = Drawn { st, z, out: Vec::new() };
    d.extension(p1, a);
    d.extension(p2, b);
    let Some(ab) = unit(sub(b, a)) else {
        return Some(d.out);
    };
    d.line(a, b);
    // ticks, or triangles that point at the measured points (outside when the line is too short)
    if st.tsz > 0.0 {
        for e in [a, b] {
            d.arrow_on(e, ab, v);
        }
    } else {
        let inward = if line_len >= 2.0 * d.arrow_size() { 1.0 } else { -1.0 };
        d.arrow_on(a, mul(ab, inward), v);
        d.arrow_on(b, mul(ab, -inward), v);
    }
    // the text: above the line, upright; where the file put it when the person moved it
    let put = base.text_user_positioned.then(|| xy(base.text_middle_point));
    d.text(text_of(line_len, base.text_override(), st), mul(add(a, b), 0.5), w, put);
    Some(d.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(dec: usize, zin: i16) -> Style {
        Style {
            lfac: 1.0,
            rnd: 0.0,
            dec,
            zin,
            dsep: '.',
            post: "<>".into(),
            tsz: 0.0,
            asz: 0.18,
            scale: 1.0,
            txt: 2.5,
            exo: 0.0625,
            exe: 0.18,
            gap: 0.09,
            adec: 1,
            azin: 2,
        }
    }

    #[test]
    fn the_text_follows_the_style() {
        assert_eq!(text_of(3000.0, None, &style(0, 0)), "3000");
        assert_eq!(text_of(3000.0, None, &style(2, 0)), "3000.00");
        assert_eq!(text_of(3000.0, None, &style(2, 8)), "3000");
        assert_eq!(text_of(12.5, None, &style(2, 8)), "12.5");
        assert_eq!(text_of(0.5, None, &style(2, 8 | 4)), ".5");
        assert_eq!(text_of(-0.0001, None, &style(2, 0)), "0.00");
        let mut s = style(1, 0);
        s.lfac = 0.001;
        assert_eq!(text_of(3000.0, None, &s), "3.0");
        s.rnd = 0.5;
        s.lfac = 1.0;
        assert_eq!(text_of(12.3, None, &s), "12.5");
        s.post = "<> mm".into();
        assert_eq!(text_of(12.3, None, &s), "12.5 mm");
        s.post = "mm".into();
        assert_eq!(text_of(12.3, None, &s), "12.5mm");
        s.post = "<>".into();
        s.dsep = ',';
        assert_eq!(text_of(12.5, None, &s), "12,5");
    }

    #[test]
    fn the_text_of_the_person_wins() {
        let s = style(0, 0);
        assert_eq!(text_of(3000.0, Some("<> typ"), &s), "3000 typ");
        assert_eq!(text_of(3000.0, Some("see plan"), &s), "see plan");
        assert_eq!(text_of(3000.0, Some(" "), &s), "");
        assert_eq!(text_of(3000.0, Some(""), &s), "3000");
    }
}

/// The points of a dimension have changed: its number is measured anew, and its finished drawing, which shows the old one, is
/// let go (the scene builds it from the points, a saved file gets a new one).
pub fn measured_anew(d: &mut Dimension) {
    match d {
        Dimension::Aligned(x) => x.base.actual_measurement = x.first_point.distance(&x.second_point),
        Dimension::Linear(x) => {
            let (dx, dy) = (x.second_point.x - x.first_point.x, x.second_point.y - x.first_point.y);
            x.base.actual_measurement = (dx * x.rotation.cos() + dy * x.rotation.sin()).abs();
        }
        _ => {}
    }
    let base = d.base_mut();
    base.block_name.clear();
    base.text_user_positioned = false;
}

/// The text style that a dimension style writes with, when the drawing has it.
fn letters_of(doc: &CadDocument, name: &str) -> Option<String> {
    let st = doc.dim_styles.get(name)?;
    let by_name = doc.text_styles.get(st.dimtxsty.trim());
    by_name.or_else(|| doc.text_styles.iter().find(|t| !t.handle.is_null() && t.handle == st.dimtxsty_handle)).map(|t| t.name.clone())
}

/// Give every dimension of the model space that has no block (`*D...`) one made of its parts, so that a program that
/// draws a dimension only from its block shows it. Returns how many were made.
pub fn add_blocks(doc: &mut CadDocument) -> usize {
    use acadrust::entities::{EntityType, Line, LwPolyline, LwVertex, Solid, Text};
    use acadrust::types::{Handle, Vector2};
    let todo: Vec<(Handle, Vec<Part>, Option<String>)> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Dimension(d) if doc.block_records.get(d.base().block_name.trim()).is_none() => {
                let st = Style::of(doc, &d.base().style_name);
                parts(d, &st).map(|p| (e.common().handle, p, letters_of(doc, &d.base().style_name)))
            }
            _ => None,
        })
        .collect();
    let v3 = |x: f64, y: f64, z: f64| Vector3::new(x, y, z);
    let number = free_number(doc);
    let mut made = 0;
    for (h, list, letters) in todo {
        let entity = |part: Part| {
            match part {
                Part::Line(l) => EntityType::Line(Line::from_points(v3(l[0], l[1], l[2]), v3(l[3], l[4], l[5]))),
                Part::Arc { c, r, a0, a1 } => {
                    EntityType::Arc(acadrust::entities::Arc::from_center_radius_angles(v3(c[0], c[1], c[2]), r, a0.to_radians(), a1.to_radians()))
                }
                Part::Poly(pts, closed) => {
                    let ps: Vec<Vector3> = pts.chunks_exact(3).map(|c| v3(c[0], c[1], c[2])).collect();
                    if closed && (ps.len() == 3 || ps.len() == 4) {
                        // a filled arrow
                        let d = *ps.last().expect("three or four");
                        EntityType::Solid(Solid::new(ps[0], ps[1], d, ps[2]))
                    } else {
                        let mut pl = LwPolyline::new();
                        pl.vertices = ps.iter().map(|p| LwVertex::with_bulge(Vector2::new(p.x, p.y), 0.0)).collect();
                        pl.is_closed = closed;
                        EntityType::LwPolyline(pl)
                    }
                }
                Part::Text { p, s, h, rot, w } => {
                    let mut t = Text::with_value(&s, v3(p[0], p[1], p[2])).with_height(h).with_rotation(rot.to_radians());
                    if let Some(style) = &letters {
                        t.style.clone_from(style);
                    }
                    // С22: centred on its place (72 = 1, 73 = 2), so a program with another font centres it too
                    if let Some(w) = w {
                        let (sn, cs) = rot.to_radians().sin_cos();
                        let (u, v) = (w / 2.0, h / 2.0);
                        t.alignment_point = Some(v3(p[0] + u * cs - v * sn, p[1] + u * sn + v * cs, p[2]));
                        t.horizontal_alignment = acadrust::entities::TextHorizontalAlignment::Center;
                        t.vertical_alignment = acadrust::entities::TextVerticalAlignment::Middle;
                    }
                    EntityType::Text(t)
                }
            }
        };
        let mut list: Vec<EntityType> = list.into_iter().map(entity).collect();
        list.iter_mut().for_each(|e| e.as_entity_mut().set_layer("0".to_string()));
        let Some(name) = own_block(doc, number + made, list) else { continue };
        if let Some(EntityType::Dimension(d)) = doc.get_entity_mut(h) {
            d.base_mut().block_name = name;
            made += 1;
        }
    }
    made
}

/// The first number that no block of a dimension (`*D12`) has, nor any above it.
pub(crate) fn free_number(doc: &CadDocument) -> usize {
    doc.block_records.iter().filter_map(|r| r.name.strip_prefix("*D")?.parse::<usize>().ok()).max().map_or(1, |n| n + 1)
}

/// A new block of a dimension with these objects in it; returns its name.
pub(crate) fn own_block(doc: &mut CadDocument, number: usize, list: Vec<acadrust::entities::EntityType>) -> Option<String> {
    use acadrust::types::Handle;
    let name = format!("*D{number}");
    let owner = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new(&name);
    br.handle = owner;
    br.flags.anonymous = true;
    br.block_entity_handle = doc.allocate_handle();
    br.block_end_handle = doc.allocate_handle();
    doc.block_records.add(br).ok()?;
    for mut e in list {
        let cm = e.common_mut();
        (cm.handle, cm.owner_handle) = (Handle::NULL, owner);
        let _ = doc.add_entity(e);
    }
    Some(name)
}
