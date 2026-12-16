// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Dimensions that have no ready-made anonymous block (`*D...`): the ones this program draws itself and the ones
//! other programs leave without a block. The text follows the dimension style (value times `DIMLFAC`, rounded to
//! `DIMRND`, `DIMDEC` decimals, `DIMZIN`, `DIMDSEP`, `DIMPOST`, `<>` in an override) and the arrows follow
//! `DIMTSZ` (a tick) or `DIMASZ` (a filled triangle), both times `DIMSCALE`. A dimension that has a block is drawn
//! from the block, as before. Linear and aligned dimensions are built here; a radius or a diameter keeps its
//! simple drawing and gets the styled text.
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
        }
    }
}

/// A dimension style for a dimension of `length` that this program draws: text and arrows about a thirtieth of the
/// length (rounded to 1, 2, 2.5 or 5 times a power of ten), so that it reads on a drawing in millimetres and on
/// one in metres alike. Made when the drawing has none of that size yet; returns the name.
pub fn sized_style(doc: &mut CadDocument, length: f64) -> String {
    let raw = if length.is_finite() && length > 0.0 { length / 30.0 } else { 2.5 };
    let mag = 10f64.powf(raw.log10().floor());
    let nice = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs()))
        .unwrap_or(2.5);
    let name = format!("SKT_{}", format!("{nice:e}").replace('.', "_"));
    if doc.dim_styles.get(&name).is_none() {
        let mut st = DimStyle::new(&name);
        st.handle = doc.allocate_handle();
        st.dimtxsty_handle = doc.header.current_text_style_handle;
        st.dimtxt = nice;
        st.dimasz = nice;
        st.dimexo = nice / 4.0;
        st.dimexe = nice / 2.0;
        st.dimgap = nice / 4.0;
        st.dimscale = 1.0;
        st.dimdec = 2;
        st.dimzin = 8;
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

/// The drawing of a linear or aligned dimension, or `None` for any other kind.
pub fn parts(dim: &Dimension, st: &Style) -> Option<Vec<Part>> {
    let (base, p1, p2, def, along) = match dim {
        Dimension::Aligned(d) => (&d.base, xy(d.first_point), xy(d.second_point), xy(d.definition_point), unit(sub(xy(d.second_point), xy(d.first_point)))),
        Dimension::Linear(d) => (
            &d.base,
            xy(d.first_point),
            xy(d.second_point),
            xy(d.definition_point),
            Some([d.rotation.cos(), d.rotation.sin()]),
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
    let sc = st.scale;
    let mut out: Vec<Part> = Vec::new();
    let seg = |p: V2, q: V2| Part::Line([p[0], p[1], z, q[0], q[1], z]);

    // extension lines: a gap at the measured point, a little past the dimension line
    for (from, to) in [(p1, a), (p2, b)] {
        let d = sub(to, from);
        let l = len(d);
        if let Some(u) = unit(d) {
            if l > st.exo * sc {
                out.push(seg(add(from, mul(u, st.exo * sc)), add(to, mul(u, st.exe * sc))));
            }
        }
    }
    let Some(ab) = unit(sub(b, a)) else {
        return Some(out);
    };
    out.push(seg(a, b));

    // the ends: ticks, or triangles that point at the measured points (outside when the line is too short)
    let size = st.asz * sc;
    if st.tsz > 0.0 {
        let t = unit(add(ab, v)).unwrap_or(ab);
        let half = st.tsz * sc;
        for e in [a, b] {
            out.push(seg(sub(e, mul(t, half)), add(e, mul(t, half))));
        }
    } else {
        let inward = if line_len >= 2.0 * size { 1.0 } else { -1.0 };
        for (tip, toward) in [(a, ab), (b, mul(ab, -1.0))] {
            let dir = mul(toward, inward);
            let base_c = add(tip, mul(dir, size));
            let half = size / 6.0;
            let l = add(base_c, mul(v, half));
            let r = sub(base_c, mul(v, half));
            out.push(Part::Poly(vec![tip[0], tip[1], z, l[0], l[1], z, r[0], r[1], z], true));
        }
    }

    // the text: above the line, upright; where the file put it when the person moved it
    let text = text_of(line_len, base.text_override(), st);
    if !text.is_empty() {
        let h = st.txt * sc;
        let mut rot = w[1].atan2(w[0]).to_degrees();
        while rot > 90.0 + 1e-9 {
            rot -= 180.0;
        }
        while rot <= -90.0 + 1e-9 {
            rot += 180.0;
        }
        let (s, c) = rot.to_radians().sin_cos();
        let (r, up) = ([c, s], [-s, c]);
        let centre = if base.text_user_positioned {
            xy(base.text_middle_point)
        } else {
            add(mul(add(a, b), 0.5), mul(up, st.gap * sc + h / 2.0))
        };
        // С22: the real width of the row and its capitals centred on the place
        let width = crate::font::text_width(&text, h);
        let start = sub(sub(centre, mul(r, width / 2.0)), mul(up, h / 2.0));
        out.push(Part::Text {
            p: [start[0], start[1], z],
            s: text,
            h,
            rot,
            w: Some(width),
        });
    }
    Some(out)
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

/// Give every dimension of the model space that has no block (`*D...`) one made of its parts, so that a program that
/// draws a dimension only from its block shows it. Returns how many were made.
pub fn add_blocks(doc: &mut CadDocument) -> usize {
    use acadrust::entities::{EntityType, Line, LwPolyline, LwVertex, Solid, Text};
    use acadrust::types::{Handle, Vector2};
    let todo: Vec<(Handle, Vec<Part>)> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Dimension(d) if d.base().block_name.trim().is_empty() => {
                let st = Style::of(doc, &d.base().style_name);
                parts(d, &st).map(|p| (e.common().handle, p))
            }
            _ => None,
        })
        .collect();
    let mut next = 1usize;
    let mut made = 0;
    for (h, list) in todo {
        while doc.block_records.get(&format!("*D{next}")).is_some() {
            next += 1;
        }
        let name = format!("*D{next}");
        let br_handle = doc.allocate_handle();
        let mut br = acadrust::tables::BlockRecord::new(&name);
        br.handle = br_handle;
        br.flags.anonymous = true;
        br.block_entity_handle = doc.allocate_handle();
        br.block_end_handle = doc.allocate_handle();
        if doc.block_records.add(br).is_err() {
            continue;
        }
        let v3 = |x: f64, y: f64, z: f64| Vector3::new(x, y, z);
        for part in list {
            let mut e = match part {
                Part::Line(l) => EntityType::Line(Line::from_points(v3(l[0], l[1], l[2]), v3(l[3], l[4], l[5]))),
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
            };
            let cm = e.common_mut();
            cm.handle = Handle::NULL;
            cm.owner_handle = br_handle;
            e.as_entity_mut().set_layer("0".to_string());
            let _ = doc.add_entity(e);
        }
        if let Some(EntityType::Dimension(d)) = doc.get_entity_mut(h) {
            d.base_mut().block_name = name;
            made += 1;
        }
        next += 1;
    }
    made
}
