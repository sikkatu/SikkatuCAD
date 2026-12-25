// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Scene export from a CadDocument — Part 2: primitive emission.
//! Walks model-space entities, takes composites apart through acadrust
//! (`parts_of`, `Insert::explode`) and emits scene
//! primitives per spec section 5.1 (LINE/POLY/CIRCLE/ARC/TEXT/POINT/FACE).
use crate::scene_more;
use acadrust::document::CadDocument;
use acadrust::entities::{
    AcisData, AttachmentPoint, EntityType, Face3D, Insert, LeaderPathType, Line, MLine, MLineFlags, Mesh, Solid,
    Spline, Table, Wire,
};
use acadrust::types::Vector3;

use super::scene::{LayerInfo, Meta, Prim, Scene, DEFAULT_LINE_WEIGHT};
use super::scene::{cross, normalize};
use super::scene_src::{EmitCtx, SrcMeta};

/// Handle of a whole spec: DXF code 5 uppercase hex without 0x prefix.
/// For INSERT descendants this becomes "<insert handle>/<inner handle>"
/// per spec section 5.1.
pub fn entity_handle(e: &EntityType) -> String {
    format!("{:X}", e.common().handle.value())
}

/// Original DXF entity type tag (group code 0 name) as spec `ty`.
pub fn type_tag(e: &EntityType) -> String {
    match e {
        EntityType::Line(_) => "LINE",
        EntityType::Arc(_) => "ARC",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::Point(_) => "POINT",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::AttributeEntity(_) => "ATTRIB",
        EntityType::AttributeDefinition(_) => "ATTDEF",
        EntityType::Insert(_) => "INSERT",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Polyline(_) => "POLYLINE",
        EntityType::Polyline2D(_) => "POLYLINE2D",
        EntityType::Polyline3D(_) => "POLYLINE3D",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Helix(_) => "HELIX",
        EntityType::Dimension(_) => "DIMENSION",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Solid(_) => "SOLID",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Mesh(_) => "MESH",
        EntityType::PolyfaceMesh(_) => "POLYFACEMESH",
        EntityType::PolygonMesh(_) => "POLYGONMESH",
        EntityType::Solid3D(_) => "3DSOLID",
        EntityType::Region(_) => "REGION",
        EntityType::Body(_) => "BODY",
        EntityType::Ole2Frame(_) => "OLE2FRAME",
        EntityType::RasterImage(_) => "IMAGE",
        EntityType::Leader(_) => "LEADER",
        EntityType::MultiLeader(_) => "MLEADER",
        EntityType::MLine(_) => "MLINE",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Light(_) => "LIGHT",
        EntityType::Table(_) => "TABLE",
        EntityType::Shape(_) => "SHAPE",
        EntityType::SectionSymbol(_) => "SECTIONSYMBOL",
        EntityType::Surface(_) => "SURFACE",
        EntityType::Tolerance(_) => "TOLERANCE",
        EntityType::Wipeout(_) => "WIPEOUT",
        EntityType::Underlay(_) => "UNDERLAY",
        EntityType::Viewport(_) => "VIEWPORT",
        EntityType::ViewBorder(_) => "VIEWBORDER",
        EntityType::Extended(_) => "EXTENDED",
        EntityType::Unknown(_) => "UNKNOWN",
        // Block bookkeeping entries never appear in model space walks, but
        // tag rather than panic if they do.
        EntityType::Block(_) => "BLOCK",
        EntityType::BlockEnd(_) => "BLOCKEND",
        EntityType::Seqend(_) => "SEQEND",
    }
    .to_string()
}

/// Build a scene `Meta` for a primitive derived from source `src` (already
/// captured BEFORE any explode per spec section 5.1 + review item 2).
/// `insert_parent` prefixes the handle for INSERT descendants
/// ("<insert>/<child>"). Layer and color come from the (possibly exploded)
/// entity `e`; `g` and `ty` come from `src` so they always reflect the
/// original DXF source even after `EntityType::explode()` resets
/// `e.common().handle = Handle::NULL` via acadrust's `inherit_common()`.
fn make_meta(
    e: &EntityType,
    src: &SrcMeta,
    insert_parent: &str,
    layer_colors: &std::collections::HashMap<String, u32>,
) -> Meta {
    let col = resolve_color(e, layer_colors);
    Meta {
        h: combine_handle(&src.h, insert_parent),
        l: e.common().layer.clone(),
        col,
        g: src.g.clone(),
        ty: src.ty.clone(),
        lw: e.common().line_weight.value(),
        gw: 0.0,
        lt: Vec::new(),
        ltn: e.common().linetype.clone(),
        lts: e.common().linetype_scale,
    }
}

/// Join the source handle with any INSERT-parent prefix chain. Empty prefix
/// (top-level, non-insert descendant) -> the source handle as-is, matching
/// DXF group-5 format (bare uppercase hex without "0x").
fn combine_handle(src_h: &str, insert_parent: &str) -> String {
    if insert_parent.is_empty() {
        src_h.to_string()
    } else {
        format!("{insert_parent}/{src_h}")
    }
}

/// OCS -> WCS point via the entity's `normal` using the DXF
/// arbitrary-axis algorithm (spec section 5.1, review item 1: "все
/// координаты в WCS ... OCS -> WCS уже применён по «алгоритму произвольной
/// оси»"). Fast-path identity for the default (0,0,1) normal so no
/// accidental double-transform for the overwhelmingly common case.
fn to_wcs(p: Vector3, normal: Vector3) -> Vector3 {
    if normal.x.abs() < 1e-12 && normal.y.abs() < 1e-12 && (normal.z - 1.0).abs() < 1e-9 {
        return p;
    }
    acadrust::types::Matrix3::arbitrary_axis(normal) * p
}
/// Which of the three OCS cases a normal belongs to (spec 5.1): default
/// +Z, mirrored (0,0,-Z), or tilted. Curved OCS geometry must be sampled
/// point-by-point through `to_wcs` unless the normal is axis-aligned (A1).
#[derive(PartialEq, Clone, Copy)]
enum Plane { Up, Down, Tilted }

fn plane_of(n: Vector3) -> Plane {
    let n = normalize(n);
    if n.x.abs() < 1e-9 && n.y.abs() < 1e-9 {
        if n.z > 0.0 { Plane::Up } else { Plane::Down }
    } else {
        Plane::Tilted
    }
}

fn norm360(a: f64) -> f64 {
    let r = a % 360.0;
    if r < 0.0 { r + 360.0 } else { r }
}

/// Angle (deg) of an OCS direction, expressed as an angle in WCS XY.
fn dir_angle_wcs(deg: f64, normal: Vector3) -> f64 {
    let t = deg.to_radians();
    let d = to_wcs(Vector3::new(t.cos(), t.sin(), 0.0), normal);
    d.y.atan2(d.x).to_degrees()
}

/// OCS circle/arc sampled every <= 5 deg, every point converted to WCS.
fn sample_ocs_arc(center: Vector3, r: f64, a0: f64, sweep: f64, normal: Vector3) -> Vec<f64> {
    let steps = (sweep.abs() / 5.0).ceil().max(2.0) as usize;
    let mut out = Vec::with_capacity((steps + 1) * 3);
    for i in 0..=steps {
        let t = (a0 + sweep * i as f64 / steps as f64).to_radians();
        let w = to_wcs(
            Vector3::new(center.x + r * t.cos(), center.y + r * t.sin(), center.z),
            normal,
        );
        out.extend([w.x, w.y, w.z]);
    }
    out
}
/// A body as the surface that 3D shows and the lines of its edges for the flat sheet. A body whose surface cannot be made
/// whole is drawn by the wires that the file keeps for it; without them it is not drawn (`None`) and is told of.
fn body_prims(acis: &AcisData, wires: &[Wire], meta: Meta) -> Option<Vec<Prim>> {
    let line = |points: &[Vector3]| Prim::Poly { p: points.iter().flat_map(|v| [v.x, v.y, v.z]).collect(), closed: false, meta: meta.clone() };
    let Some(s) = crate::acis::surface(acis) else {
        let out: Vec<Prim> = wires.iter().filter(|w| w.points.len() >= 2).map(|w| line(&w.points)).collect();
        return (!out.is_empty()).then_some(out);
    };
    let mut out: Vec<Prim> = s.edges.iter().map(|e| line(e)).collect();
    let n = s.triangles.len() as u32;
    out.push(Prim::Mesh { p: s.triangles.iter().flat_map(|v| [v.x, v.y, v.z]).collect(), idx: (0..n).collect(), meta: meta.clone() });
    Some(out)
}

/// Resolve an entity's color to an integer 0xRRGGBB: `ByLayer` looks up the
/// layer color map; `Index(i)` / `Rgb{..}` use `aci::rgb`; `ByBlock`/
/// `None` stay at white (0xFFFFFF) as a last-resort default per spec 5.1
/// ("ByLayer разрешить в цвет слоя на стороне Rust").
fn resolve_color(e: &EntityType, layer_colors: &std::collections::HashMap<String, u32>) -> u32 {
    use acadrust::types::Color;
    let c = &e.common().color;
    match c {
        Color::ByLayer => layer_colors
            .get(&e.common().layer)
            .copied()
            .unwrap_or(0xFFFFFF),
        _ => crate::aci::rgb(c).unwrap_or(0xFFFFFF),
    }
}

/// Geometry primitives for the elementary entity types the scene supports;
/// `src` preserves the original type/handle/guid of a composite that exploded
/// into these primitives (`src.ty` == type_tag(e) for direct conversions).
fn elementary_prims(e: &EntityType, insert_parent: &str, src: &SrcMeta, layer_colors: &std::collections::HashMap<String, u32>) -> Option<Vec<Prim>> {
    let meta = make_meta(e, src, insert_parent, layer_colors);
    match e {
        EntityType::Line(line) => {
            let p0 = line.start;
            let p1 = line.end;
            Some(vec![Prim::Line {
                p: [p0.x, p0.y, p0.z, p1.x, p1.y, p1.z],
                meta,
            }])
        }
        EntityType::Circle(circle) => {
            let c = to_wcs(circle.center, circle.normal);
            Some(match plane_of(circle.normal) {
                Plane::Up | Plane::Down => vec![Prim::Circle {
                    c: [c.x, c.y, c.z],
                    r: circle.radius,
                    meta,
                }],
                Plane::Tilted => {
                    // A1: a tilted circle cannot be a screen-facing CIRCLE
                    // prim; sample the OCS curve through to_wcs.
                    let mut p = sample_ocs_arc(circle.center, circle.radius, 0.0, 360.0, circle.normal);
                    p.truncate(p.len() - 3); // last sample duplicates the first
                    vec![Prim::Poly { p, closed: true, meta }]
                }
            })
        }
        EntityType::Arc(arc) => {
            let c = to_wcs(arc.center, arc.normal);
            let a0 = arc.start_angle.to_degrees();
            let a1 = arc.end_angle.to_degrees();
            let mut sweep = a1 - a0;
            if sweep <= 0.0 {
                sweep += 360.0;
            }
            Some(match plane_of(arc.normal) {
                Plane::Up => vec![Prim::Arc {
                    c: [c.x, c.y, c.z],
                    r: arc.radius,
                    a0,
                    a1,
                    meta,
                }],
                // Mirror: angle t becomes 180-t and CCW becomes CW, so the
                // ends swap (A1: arc with -Z normal).
                Plane::Down => vec![Prim::Arc {
                    c: [c.x, c.y, c.z],
                    r: arc.radius,
                    a0: norm360(180.0 - a1),
                    a1: norm360(180.0 - a0),
                    meta,
                }],
                Plane::Tilted => vec![Prim::Poly {
                    p: sample_ocs_arc(arc.center, arc.radius, a0, sweep, arc.normal),
                    closed: false,
                    meta,
                }],
            })
        }
        EntityType::Point(pt) => {
            // a POINT is in the WCS; its extrusion only carries the thickness
            let p = pt.location;
            Some(vec![Prim::Point {
                p: [p.x, p.y, p.z],
                meta,
            }])
        }
        // С22: the rows of a text where the file puts them (alignment, attachment, wrapping), one primitive per row
        EntityType::Text(text) => {
            let lay = crate::text_layout::text(text);
            let z = text.insertion_point.z;
            Some(text_prims(lay, z, text.normal, meta))
        }
        EntityType::MText(mtext) => {
            let lay = crate::text_layout::mtext(mtext);
            let z = mtext.insertion_point.z;
            Some(text_prims(lay, z, mtext.normal, meta))
        }
        EntityType::Solid(solid) => {
            let corners = Solid::boundary_corners(solid);
            let w: Vec<Vector3> = corners
                .iter()
                .map(|c| to_wcs(*c, solid.normal))
                .collect();
            Some(face_prim(&w, true, 0, meta))
        }
        EntityType::Face3D(face) => {
            // Face3D corners are already in WCS (no normal field). `Face3D::corners` leaves out a corner that repeats
            // the one before it, so a face folded into a line would not be drawn at all: the four are taken as the
            // file has them, and `face_prim` makes a triangle of a repeated last corner.
            let corners = [face.first_corner, face.second_corner, face.third_corner, face.fourth_corner];
            let mut inv = 0u32;
            if face.invisible_edges.is_first_invisible() {
                inv |= 1;
            }
            if face.invisible_edges.is_second_invisible() {
                inv |= 2;
            }
            if face.invisible_edges.is_third_invisible() {
                inv |= 4;
            }
            if face.invisible_edges.is_fourth_invisible() {
                inv |= 8;
            }
            Some(face_prim(&corners, false, inv, meta))
        }
        EntityType::XLine(l) => scene_more::endless(l.base_point, l.direction, meta).map(|p| vec![p]),
        EntityType::Ray(l) => scene_more::endless(l.base_point, l.direction, meta).map(|p| vec![p]),
        EntityType::Solid3D(x) => body_prims(&x.acis_data, &x.wires, meta),
        EntityType::Region(x) => body_prims(&x.acis_data, &x.wires, meta),
        EntityType::Body(x) => body_prims(&x.acis_data, &x.wires, meta),
        EntityType::Surface(x) => body_prims(&x.acis_data, &x.wires, meta),
        _ => None,
    }
}
/// The rows of a laid-out text as primitives in WCS. Empty rows draw nothing and are left out; a text with no letters
/// at all stays one empty primitive at its first row, so it can still be picked and its count stays.
fn text_prims(lay: crate::text_layout::Layout, z: f64, normal: Vector3, meta: Meta) -> Vec<Prim> {
    let rot = dir_angle_wcs(lay.rot, normal);
    let mut out: Vec<Prim> = Vec::with_capacity(lay.lines.len());
    let first = lay.lines.first().cloned();
    for l in lay.lines {
        if l.s.trim().is_empty() {
            continue;
        }
        let p = to_wcs(Vector3::new(l.at[0], l.at[1], z), normal);
        out.push(Prim::Text { p: [p.x, p.y, p.z], s: l.s, h: l.h, rot, w: l.w, meta: meta.clone() });
    }
    if out.is_empty() {
        if let Some(l) = first {
            let p = to_wcs(Vector3::new(l.at[0], l.at[1], z), normal);
            out.push(Prim::Text { p: [p.x, p.y, p.z], s: String::new(), h: l.h, rot, w: None, meta });
        }
    }
    out
}

fn face_prim(corners: &[Vector3], fill: bool, inv: u32, meta: Meta) -> Vec<Prim> {
    // 3 or 4 corners expected; pad to 4 identical for triangles.
    let pts: Vec<f64> = corners.iter().flat_map(|c| [c.x, c.y, c.z]).collect();
    if pts.len() < 9 {
        return Vec::new();
    }
    // spec: FACE p is 9 or 12 numbers across all corners; if only 3 unique
    // corners we emit 9 numbers (triangle).
    let is_quad = pts.len() >= 12
        && !(corners.len() == 4
            && (corners[2].x - corners[3].x).abs() < 1e-9
            && (corners[2].y - corners[3].y).abs() < 1e-9
            && (corners[2].z - corners[3].z).abs() < 1e-9);
    let trimmed = if is_quad {
        pts[..12].to_vec()
    } else {
        pts[..9].to_vec()
    };
    vec![Prim::Face {
        p: trimmed,
        fill,
        inv,
        meta,
    }]
}

/// The width of a polyline in drawing units: the constant width, else the mean of the widths of its vertices (a
/// tapered polyline is drawn as one even stroke); 0 when it has none.
fn polyline_width(pl: &acadrust::entities::LwPolyline) -> f64 {
    if pl.constant_width > 0.0 {
        return pl.constant_width;
    }
    let widths: Vec<f64> = pl
        .vertices
        .iter()
        .flat_map(|v| [v.start_width, v.end_width])
        .filter(|w| *w > 0.0 && w.is_finite())
        .collect();
    if widths.is_empty() {
        0.0
    } else {
        widths.iter().sum::<f64>() / widths.len() as f64
    }
}

/// Expand one LwPolyline into a prim: straight segments join a single POLY ;
/// each bulged segment is approximated by arc points with angular step <= 5°
/// per spec 5.1 ("включая bulge"; точный шаг по углу для кривых указан для
/// Hatch — для булавки поли-линии придерживаемся того же 5°).
fn lw_polyline_prim(pl: &acadrust::entities::LwPolyline, insert_parent: &str, src: &SrcMeta, layer_colors: &std::collections::HashMap<String, u32>) -> Option<Prim> {
    let mut meta = make_meta(&EntityType::LwPolyline(pl.clone()), src, insert_parent, layer_colors);
    meta.gw = polyline_width(pl);
    let mut pts: Vec<f64> = Vec::new();
    let verts = &pl.vertices;
    if verts.is_empty() {
        return None;
    }
    let n = verts.len();
    let seg_count = if pl.is_closed { n } else { n.saturating_sub(1) };
    // helper: arc sampled between p0 and p1 with bulge, all points at `elev`
    // (LwPolyline elevation, OCS z); WCS transform is applied at the end.
    fn sample_arc(
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        bulge: f64,
        elev: f64,
        out: &mut Vec<f64>,
    ) {
        // DXF bulge definition: bulge = tan(theta/4), theta included angle
        // (positive = CCW). Compute center/radius/angles, then sample <= 5°.
        let dx = x1 - x0;
        let dy = y1 - y0;
        let chord = (dx * dx + dy * dy).sqrt();
        if chord < 1e-12 || bulge.abs() < 1e-12 {
            out.push(x1);
            out.push(y1);
            out.push(elev);
            return;
        }
        let theta = 4.0 * bulge.atan(); // included angle, signed
        let r = chord / (2.0 * (theta / 2.0).sin());
        // midpoint + normal offset
        let mid_x = (x0 + x1) / 2.0;
        let mid_y = (y0 + y1) / 2.0;
        // distance from midpoint to center along chord normal
        let h = (r.abs()) * (theta / 2.0).cos();
        let nx = -dy / chord;
        let ny = dx / chord;
        // an arc that runs counter-clockwise (positive bulge) has its centre on the left of the chord while it is
        // less than a half turn; past that `h` is negative and takes the centre over to the other side
        let side = if bulge > 0.0 { 1.0 } else { -1.0 };
        let cx = mid_x + side * nx * h;
        let cy = mid_y + side * ny * h;
        let a0 = (y0 - cy).atan2(x0 - cx);
        let a1 = (y1 - cy).atan2(x1 - cx);
        let mut dtheta = a1 - a0;
        if bulge > 0.0 {
            while dtheta <= 0.0 {
                dtheta += std::f64::consts::TAU;
            }
        } else {
            while dtheta >= 0.0 {
                dtheta -= std::f64::consts::TAU;
            }
        }
        let steps = ((dtheta.abs().to_degrees()) / 5.0).ceil().max(2.0) as usize;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let a = a0 + dtheta * t;
            let x = cx + r.abs() * a.cos();
            let y = cy + r.abs() * a.sin();
            out.push(x);
            out.push(y);
            out.push(elev);
        }
    }

    // First vertex
    let v0 = &verts[0];
    pts.push(v0.location.x);
    pts.push(v0.location.y);
    pts.push(pl.elevation);

    for i in 0..seg_count {
        let v = &verts[i];
        let nxt = &verts[(i + 1) % n];
        if v.bulge.abs() < 1e-12 {
            pts.push(nxt.location.x);
            pts.push(nxt.location.y);
            pts.push(pl.elevation);
        } else {
            sample_arc(
                v.location.x,
                v.location.y,
                nxt.location.x,
                nxt.location.y,
                v.bulge,
                pl.elevation,
                &mut pts,
            );
        }
    }

    Some(Prim::Poly {
        p: ocs_points_to_wcs(&pts, pl.normal),
        closed: pl.is_closed,
        meta,
    })
}
/// Spline -> single POLY: points on the curve itself (`curve.rs`). acadrust's own `explode` leaves a SPLINE as it is
/// and `flatten` gives straight segments; the spec requires SPLINE to become one continuous POLY with
/// <=0.1% radial deviation (same rule as Ellipse/Hatch borders).
pub fn spline_poly_prim(
    sp: &acadrust::entities::Spline,
    insert_parent: &str,
    src: &SrcMeta,
    layer_colors: &std::collections::HashMap<String, u32>,
) -> Option<Prim> {
    let meta = make_meta(&EntityType::Spline(sp.clone()), src, insert_parent, layer_colors);
    let pts = crate::curve::spline_points(sp);
    if pts.len() < 2 {
        return None;
    }
    Some(Prim::Poly {
        // the points of a SPLINE are in the WCS; its normal only says which plane they lie in
        p: pts.iter().flat_map(|p| [p.x, p.y, p.z]).collect(),
        closed: sp.flags.closed,
        meta,
    })
}
/// Map a flat [x,y,z,...] OCS point list to WCS using `to_wcs`.
fn ocs_points_to_wcs(pts: &[f64], normal: Vector3) -> Vec<f64> {
    let mut out = Vec::with_capacity(pts.len());
    for c in pts.chunks_exact(3) {
        let w = to_wcs(Vector3::new(c[0], c[1], c[2]), normal);
        out.push(w.x);
        out.push(w.y);
        out.push(w.z);
    }
    out
}

/// Entities for elementary types; LwPolyline handled separately via
/// bulge-aware POLY construction. Composites are exploded by the caller.
pub fn prim_for(e: &EntityType, insert_parent: &str, src: &SrcMeta, layer_colors: &std::collections::HashMap<String, u32>) -> Option<Vec<Prim>> {
    if let EntityType::LwPolyline(pl) = e {
        return lw_polyline_prim(pl, insert_parent, src, layer_colors).map(|p| vec![p]);
    }
    if let EntityType::Ellipse(ell) = e {
        return ellipse_poly_prim(ell, insert_parent, src, layer_colors).map(|p| vec![p]);
    }
    if let EntityType::Spline(sp) = e {
        return spline_poly_prim(sp, insert_parent, src, layer_colors).map(|p| vec![p]);
    }
    elementary_prims(e, insert_parent, src, layer_colors)
}

/// DXF $INSUNITS code -> human-readable name (Rust-side, since the Kotlin
/// string resources s0478…s0499 carry localized labels; this canonical
/// English name matches spec 5.1's `units` field intent for API/CLI use).
pub fn ins_units_name(code: i16) -> &'static str {
    match code {
        0 => "Unspecified",
        1 => "Inches",
        2 => "Feet",
        3 => "Miles",
        4 => "Millimeters",
        5 => "Centimeters",
        6 => "Meters",
        7 => "Kilometers",
        8 => "Microinches",
        9 => "Mils",
        10 => "Yards",
        11 => "Angstroms",
        12 => "Nanometers",
        13 => "Micrometers",
        14 => "Decimeters",
        15 => "Decameters",
        16 => "Hectometers",
        17 => "Gigameters",
        18 => "Astronomical units",
        19 => "Light years",
        20 => "Parsecs",
        21 => "Unit code 21",
        _ => "Unit code",
    }
}

/// Push freshly produced prims through the global 2,000,000 cap: admission
/// clips the batch to the remaining room and latches `truncated` once full
/// (review item 3 - the limit must cover recursive emissions too).
fn emit_with_limit(out: &mut Vec<Prim>, prims: Vec<Prim>, ctx: &mut EmitCtx) {
    let n = ctx.admit(prims.len());
    if n == 0 {
        return;
    }
    if n >= prims.len() {
        out.extend(prims);
    } else {
        out.extend(prims.into_iter().take(n));
    }
}
/// Masks, frames of tolerances, pictures and other things that need more of the drawing than themselves; `None` for the
/// rest.
fn of_another_file(
    doc: &CadDocument,
    e: &EntityType,
    insert_parent: &str,
    src: &SrcMeta,
    layer_colors: &std::collections::HashMap<String, u32>,
) -> Option<scene_more::Shown> {
    let meta = || make_meta(e, src, insert_parent, layer_colors);
    let whole = |prims: Vec<Prim>| scene_more::Shown { prims, whole: true };
    Some(match e {
        EntityType::Wipeout(w) => whole(scene_more::mask(w, doc.wipeout_frame() != 0, &meta())),
        EntityType::Tolerance(t) => {
            let style = crate::dim_build::Style::of(doc, &t.dimension_style_name);
            whole(crate::tolerance_build::prims(t, style.txt * style.scale, &meta()))
        }
        EntityType::RasterImage(i) => scene_more::picture(doc, i, &meta()),
        EntityType::Underlay(u) => scene_more::underlay(doc, u, &meta()),
        EntityType::Ole2Frame(o) => scene_more::inserted(o, &meta()),
        _ => return None,
    })
}

/// Recursively walk one model-space entity:
/// - elementary types -> `elementary_prims` (+ LwPolyline -> async POLY)
/// - `Insert` -> `emit_reference`: the entities of its block in their places,
///   recursing up to `depth <= 16`; only the parent prefix of the handles
///   grows ("<insert>/<inner>").
/// - `Dimension`, `Table` -> if the file has the finished drawing of it
///   (`ready_block`), that is emitted with all `meta.h` set to the handle of
///   the dimension or the table per spec 5.1; otherwise it is built here.
/// - everything else -> `parts_of`; if that is empty -> tally into
///   `unsupported`.
pub fn emit_walk(
    doc: &CadDocument,
    e: &EntityType,
    insert_parent: &str,
    src: &SrcMeta,
    out: &mut Vec<Prim>,
    unsupported: &mut std::collections::HashMap<String, usize>,
    depth: usize,
    layer_colors: &std::collections::HashMap<String, u32>,
    ctx: &mut EmitCtx,
) {
    if depth > 16 {
        *unsupported
            .entry(format!("DEPTH_EXCEEDED::{}", src.ty))
            .or_insert(0) += 1;
        return;
    }
    // Elementary types + LwPolyline handled before any explode attempt.
    if let Some(prims) = prim_for(e, insert_parent, src, layer_colors) {
        emit_with_limit(out, prims, ctx);
        return;
    }
    if let Some(shown) = of_another_file(doc, e, insert_parent, src, layer_colors) {
        if !shown.whole {
            *unsupported.entry(type_tag(e)).or_insert(0) += 1;
        }
        emit_with_limit(out, shown.prims, ctx);
        return;
    }
    match e {
        EntityType::Insert(insert) => {
            // Spec 5.1: all descendants handle = "<handle INSERT>/<handle
            // inside block>"; nested inserts recurse so the prefix grows
            // per level ("<a>/<b>/<inner>"). The handle comes from `src`:
            // a reference taken out of a block has none of its own.
            let path = combine_handle(&src.h, insert_parent);
            emit_reference(doc, insert, Named::Path(&path), out, unsupported, depth, layer_colors, ctx);
            // the attributes of a reference inside a block are drawn by the reference of that block
            if depth == 0 {
                for (text, own) in crate::attribs::of_insert(insert) {
                    emit_walk(doc, &text, &path, &own, out, unsupported, depth + 1, layer_colors, ctx);
                }
            }
        }
        EntityType::Dimension(dimension) => {
            // Spec 5.1: prefer the ready-made anonymous block (e.g. *D12).
            let ready = ready_block(doc, e);
            if !ready.is_empty() {
                let dim_handle = combine_handle(&src.h, insert_parent);
                for child in &ready {
                    // All descendants get the dimension's own handle per spec
                    // so tapping any of them selects the whole dimension.
                    emit_walk_dim(doc, child, &dim_handle, src, out, unsupported, depth + 1, layer_colors, ctx);
                }
            } else {
                // No block: a linear or aligned dimension is built here (arrows, offset line, styled text)
                let style = crate::dim_build::Style::of(doc, &dimension.base().style_name);
                if let Some(parts) = crate::dim_build::parts(dimension, &style) {
                    let meta = make_meta(e, src, insert_parent, layer_colors);
                    let prims: Vec<Prim> = parts
                        .into_iter()
                        .map(|p| match p {
                            crate::dim_build::Part::Line(p) => Prim::Line { p, meta: meta.clone() },
                            crate::dim_build::Part::Poly(p, closed) => Prim::Poly { p, closed, meta: meta.clone() },
                            crate::dim_build::Part::Arc { c, r, a0, a1 } => Prim::Arc { c, r, a0, a1, meta: meta.clone() },
                            crate::dim_build::Part::Text { p, s, h, rot, w } => Prim::Text { p, s, h, rot, w, meta: meta.clone() },
                        })
                        .collect();
                    emit_with_limit(out, prims, ctx);
                    return;
                }
                let mut exploded = parts_of(e);
                if exploded.is_empty() {
                    *unsupported.entry(type_tag(e)).or_insert(0) += 1;
                    return;
                }
                // The other kinds keep the simple drawing of the library. Its text goes to the place that the file gives,
                // and a radius or a diameter gets the text of the style.
                let base = dimension.base();
                let prefix = match &**dimension {
                    acadrust::entities::Dimension::Radius(_) => Some("R"),
                    acadrust::entities::Dimension::Diameter(_) => Some("\u{D8}"),
                    _ => None,
                };
                for part in &mut exploded {
                    let EntityType::MText(t) = part else { continue };
                    if base.text_middle_point != Vector3::ZERO {
                        t.insertion_point = base.text_middle_point;
                        t.attachment_point = AttachmentPoint::MiddleCenter;
                    }
                    if let Some(prefix) = prefix {
                        let user = base.text_override();
                        let shown = crate::dim_build::text_of(dimension.measurement(), user, &style);
                        t.value = if user.is_some() { shown } else { format!("{prefix}{shown}") };
                        t.height = style.txt * style.scale;
                    }
                }
                for part in &exploded {
                    emit_walk(doc, part, insert_parent, src, out, unsupported, depth + 1, layer_colors, ctx);
                }
            }
        }
        EntityType::Hatch(hatch) => {
            let mut built = crate::hatch_build::build(hatch);
            let handle = combine_handle(&src.h, insert_parent);
            for w in &built.warnings {
                ctx.notes.push((w.clone(), handle.clone()));
            }
            if built.loops.is_empty() {
                *unsupported.entry(type_tag(e)).or_insert(0) += 1;
                return;
            }
            // the pattern of one drawing is limited as a whole: past it a hatch keeps its outline and a light fill
            if ctx.hatch_segments + built.segments.len() > super::scene_src::HATCH_SEGMENTS {
                built.segments.clear();
                built.fill = true;
                built.outline = true;
                ctx.notes.push(("hatch_pattern_dropped".into(), handle));
            }
            ctx.hatch_segments += built.segments.len();
            let mut meta = make_meta(e, src, insert_parent, layer_colors);
            if let Some(rgb) = built.fill_rgb {
                meta.col = rgb;
            }
            if built.outline {
                // a light fill: the colour of the hatch halfway to white
                let mix = |c: u32| (c + 255) / 2;
                meta.col = (mix((meta.col >> 16) & 255) << 16) | (mix((meta.col >> 8) & 255) << 8) | mix(meta.col & 255);
            }
            let z = hatch.elevation;
            let up = |q: [f64; 2]| -> [f64; 3] {
                let w = to_wcs(Vector3::new(q[0], q[1], z), hatch.normal);
                [w.x, w.y, w.z]
            };
            let mut prims: Vec<Prim> = Vec::new();
            let flat = |l: &Vec<[f64; 2]>| -> Vec<f64> { l.iter().flat_map(|q| up(*q)).collect() };
            if built.fill {
                prims.push(Prim::Fill { loops: built.loops.iter().map(flat).collect(), meta: meta.clone() });
            }
            if built.outline {
                let mut line_meta = meta.clone();
                line_meta.col = make_meta(e, src, insert_parent, layer_colors).col;
                for l in &built.loops {
                    prims.push(Prim::Poly { p: flat(l), closed: true, meta: line_meta.clone() });
                }
            }
            for sgm in &built.segments {
                let (a, b) = (up([sgm[0], sgm[1]]), up([sgm[2], sgm[3]]));
                prims.push(Prim::Line { p: [a[0], a[1], a[2], b[0], b[1], b[2]], meta: meta.clone() });
            }
            emit_with_limit(out, prims, ctx);
        }
        EntityType::Table(table) => {
            // a table made by a drawing program has its anonymous block with the finished geometry
            let ready = ready_block(doc, e);
            if !ready.is_empty() {
                let handle = combine_handle(&src.h, insert_parent);
                for child in &ready {
                    emit_walk_dim(doc, child, &handle, src, out, unsupported, depth + 1, layer_colors, ctx);
                }
                return;
            }
            let style = table.table_style_handle.and_then(|h| match doc.objects.get(&h) {
                Some(acadrust::objects::ObjectType::TableStyle(st)) => Some(st),
                _ => None,
            });
            let parts = crate::table_build::parts_in(table, style);
            if parts.is_empty() {
                *unsupported.entry(type_tag(e)).or_insert(0) += 1;
                return;
            }
            let meta = make_meta(e, src, insert_parent, layer_colors);
            let prims: Vec<Prim> = parts
                .into_iter()
                .map(|p| match p {
                    crate::table_build::Part::Line(p) => Prim::Line { p, meta: meta.clone() },
                    crate::table_build::Part::Text { p, s, h, rot, w } => Prim::Text { p, s, h, rot, w, meta: meta.clone() },
                })
                .collect();
            emit_with_limit(out, prims, ctx);
        }
        _ => {
            let exploded = parts_of(e);
            if exploded.is_empty() {
                *unsupported.entry(type_tag(e)).or_insert(0) += 1;
                return;
            }
            for part in &exploded {
                emit_walk(doc, part, insert_parent, src, out, unsupported, depth + 1, layer_colors, ctx);
            }
            // `parts_of` gives the path of a leader only: the arrow is drawn here, as the entity's own part.
            if let EntityType::Leader(leader) = e {
                if let Some(p) = leader_arrowhead(leader) {
                    let meta = make_meta(e, src, insert_parent, layer_colors);
                    emit_with_limit(out, vec![Prim::Poly { p, closed: true, meta }], ctx);
                }
            }
        }
    }
}

/// The simpler entities that a composite is drawn with.
///
/// `EntityType::explode` answers what the EXPLODE command of AutoCAD leaves behind, `EntityType::flatten` gives plain
/// geometry. Neither is right on the screen for every type, so the exceptions are named here.
fn parts_of(e: &EntityType) -> Vec<EntityType> {
    match e {
        // a curved leader is a curve through its points
        EntityType::Leader(l) if l.path_type == LeaderPathType::Spline && l.vertices.len() > 2 => {
            let mut curve = Spline::from_fit_points(l.vertices.clone());
            curve.common = l.common.clone();
            vec![EntityType::Spline(curve)]
        }
        // EXPLODE cuts the path short and puts an arrow of its own size there: the path is drawn whole, the arrow of a
        // leader is `leader_arrowhead`, and the landing of a multileader stays
        EntityType::Leader(_) | EntityType::MultiLeader(_) => e.flatten(),
        // a body whose faces could not be made is not drawn in part: it stays in the list of what is not shown
        EntityType::Surface(_) | EntityType::Solid3D(_) | EntityType::Region(_) | EntityType::Body(_) => Vec::new(),
        EntityType::Mesh(mesh) => mesh_faces(mesh),
        EntityType::MLine(mline) => mline_lines(mline).unwrap_or_else(|| e.explode()),
        _ => e.explode(),
    }
}

/// The faces of a MESH. A face of more than four corners is a fan of triangles whose inner edges are hidden, so its
/// outline is what shows; EXPLODE leaves such faces out.
fn mesh_faces(mesh: &Mesh) -> Vec<EntityType> {
    let mut out = Vec::with_capacity(mesh.faces.len());
    let mut add = |mut face: Face3D| {
        face.common = mesh.common.clone();
        out.push(EntityType::Face3D(face));
    };
    for face in &mesh.faces {
        let p: Vec<Vector3> = face.vertices.iter().filter_map(|i| mesh.vertices.get(*i).copied()).collect();
        if p.len() != face.vertices.len() {
            continue; // a corner that the mesh does not have
        }
        match p.len() {
            0..=2 => {}
            3 => add(Face3D::triangle(p[0], p[1], p[2])),
            4 => add(Face3D::new(p[0], p[1], p[2], p[3])),
            n => {
                for i in 1..n - 1 {
                    let mut t = Face3D::triangle(p[0], p[i], p[i + 1]);
                    // its edges are 0-i, i-(i+1) and (i+1)-0; the last one is the third of a triangle and the fourth of
                    // a record whose last corner is repeated
                    let inner = i + 2 < n;
                    t.invisible_edges.set_first_invisible(i > 1);
                    t.invisible_edges.set_third_invisible(inner);
                    t.invisible_edges.set_fourth_invisible(inner);
                    add(t);
                }
            }
        }
    }
    out
}

/// The lines of a MLINE where the file has them: at each vertex, line by line of its style, it gives how far along the
/// miter the line passes, with the justification and the scale in it. EXPLODE knows the vertices only and sets the two
/// lines of the Standard style on both sides of them. `None` when a vertex does not give these numbers.
fn mline_lines(m: &MLine) -> Option<Vec<EntityType>> {
    let n = m.vertices.len();
    let lines = m.vertices.iter().map(|v| v.segments.len()).min().filter(|l| *l > 0)?;
    let mut out = Vec::with_capacity(lines * n);
    for k in 0..lines {
        let mut at = Vec::with_capacity(n + 1);
        for v in &m.vertices {
            at.push(v.position + v.miter * *v.segments[k].parameters.first()?);
        }
        if m.flags.contains(MLineFlags::CLOSED) && n > 2 {
            at.push(at[0]);
        }
        for w in at.windows(2) {
            let mut line = Line::from_points(w[0], w[1]);
            line.common = m.common.clone();
            out.push(EntityType::Line(line));
        }
    }
    Some(out)
}

/// How the primitives of a block reference are named (spec 5.1).
#[derive(Clone, Copy)]
enum Named<'a> {
    /// "<this path>/<handle of the entity in the block>"
    Path(&'a str),
    /// all of them by this handle: the reference is a part of a dimension or a table
    Whole(&'a str),
}

/// Emits what a block reference shows, cell after cell of an array.
///
/// Each entity of the block is expanded by itself. The library gives the pieces of a whole block back without their
/// handles, leaves some entities out and makes several pieces of a polyline with arcs under unequal scales: among
/// them nothing says which piece belongs to which entity. An ATTDEF is the template of an attribute, a reference
/// does not show it.
fn emit_reference(
    doc: &CadDocument,
    insert: &Insert,
    named: Named,
    out: &mut Vec<Prim>,
    unsupported: &mut std::collections::HashMap<String, usize>,
    depth: usize,
    layer_colors: &std::collections::HashMap<String, u32>,
    ctx: &mut EmitCtx,
) {
    // Review item 5: cycle detection by block expansion path. A block
    // already being expanded higher in this chain (A -> B -> A) is a
    // reference cycle and must be cut; separate branches reusing the
    // same block are fine because leave_block pops the name afterwards.
    if doc.block_records.get(&insert.block_name).is_some_and(|b| b.flags.is_xref || b.flags.is_xref_overlay) {
        // the drawing it refers to is another file
        let parent = match named {
            Named::Path(p) | Named::Whole(p) => p,
        };
        let room = ctx.limit - ctx.prims_emitted;
        let Some(other) = scene_more::other(doc, &insert.block_name, &cells_of(doc, insert), parent, room) else {
            *unsupported.entry("XREF".to_string()).or_insert(0) += 1;
            return;
        };
        for (what, n) in other.unsupported {
            *unsupported.entry(what).or_insert(0) += n;
        }
        ctx.layers.extend(other.layers);
        let from = out.len();
        emit_with_limit(out, other.prims, ctx);
        ctx.done.push(from..out.len());
        return;
    }
    if !ctx.enter_block(&insert.block_name) {
        *unsupported.entry(format!("CYCLE::{}", insert.block_name)).or_insert(0) += 1;
        return;
    }
    // Review item 2: the source metadata of every entity, taken before it is expanded.
    let orders = ctx.orders.get_or_insert_with(|| scene_more::orders(doc));
    let content: Vec<&EntityType> = doc.entities_in_block(&insert.block_name).collect();
    let content = if orders.is_empty() { content } else { scene_more::in_order(orders, doc.block_records.get(&insert.block_name).map(|b| b.handle), content) };
    let content: Vec<(&EntityType, SrcMeta)> = content
        .into_iter()
        .filter(|e| !e.common().invisible)
        .filter(|e| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::AttributeDefinition(_)))
        .map(|e| (e, SrcMeta::of(e)))
        .collect();
    // the words among them: (what they are, what they are called, the reference in this block that they belong to)
    let mut words: Vec<(EntityType, SrcMeta, Option<String>)> = Vec::new();
    for e in doc.entities_in_block(&insert.block_name) {
        match e {
            EntityType::AttributeDefinition(a) => words.extend(crate::attribs::constant(a, insert).map(|(t, s)| (t, s, None))),
            EntityType::Insert(i) if !i.common.invisible => {
                words.extend(crate::attribs::of_insert(i).into_iter().map(|(t, s)| (t, s, Some(entity_handle(e)))))
            }
            _ => {}
        }
    }
    let cells = cells_of(doc, insert);
    if cells.is_empty() && !content.is_empty() {
        // an array of more cells than the library lays out
        *unsupported.entry("INSERT".to_string()).or_insert(0) += 1;
    }
    'cells: for cell in &cells {
        for (child, src) in &content {
            if ctx.truncated {
                break 'cells;
            }
            // the finished drawing of a dimension or a table stands in the coordinates of this block: it moves with it
            let ready = ready_block(doc, child);
            if !ready.is_empty() {
                let handle = match named {
                    Named::Path(p) => combine_handle(&src.h, p),
                    Named::Whole(h) => h.to_string(),
                };
                for part in &ready {
                    for piece in &cell.explode(std::slice::from_ref(part)) {
                        emit_walk_dim(doc, piece, &handle, src, out, unsupported, depth + 1, layer_colors, ctx);
                    }
                }
                continue;
            }
            for piece in &cell.explode(std::slice::from_ref(*child)) {
                match named {
                    Named::Path(p) => emit_walk(doc, piece, p, src, out, unsupported, depth + 1, layer_colors, ctx),
                    Named::Whole(h) => emit_walk_dim(doc, piece, h, src, out, unsupported, depth + 1, layer_colors, ctx),
                }
            }
        }
        for (text, src, owner) in &words {
            for piece in &cell.explode(std::slice::from_ref(text)) {
                match (named, owner) {
                    (Named::Path(p), Some(o)) => emit_walk(doc, piece, &combine_handle(o, p), src, out, unsupported, depth + 1, layer_colors, ctx),
                    (Named::Path(p), None) => emit_walk(doc, piece, p, src, out, unsupported, depth + 1, layer_colors, ctx),
                    (Named::Whole(h), _) => emit_walk_dim(doc, piece, h, src, out, unsupported, depth + 1, layer_colors, ctx),
                }
            }
        }
    }
    ctx.leave_block();
}

/// The single references that a block reference stands for: itself, or one for every cell of an array. The base point
/// of the block is already taken off, because the library expands a block as if that point were the origin.
fn cells_of(doc: &CadDocument, insert: &Insert) -> Vec<Insert> {
    let base = doc.block_records.get(&insert.block_name).map_or(Vector3::ZERO, |b| b.base_point);
    let (sin, cos) = insert.rotation.sin_cos();
    let (x, y) = (base.x * insert.x_scale(), base.y * insert.y_scale());
    let off = Vector3::new(cos * x - sin * y, sin * x + cos * y, base.z * insert.z_scale());
    let points = if insert.is_array() { insert.array_points() } else { vec![insert.insert_point] };
    points
        .into_iter()
        .map(|p| {
            let mut one = Insert::new(insert.block_name.clone(), p - off);
            one.common = insert.common.clone();
            one.set_scale_unchecked(insert.x_scale(), insert.y_scale(), insert.z_scale());
            one.rotation = insert.rotation;
            one.normal = insert.normal;
            one
        })
        .collect()
}

/// The finished drawing of a dimension or of a table that a program left in the file (an anonymous block), in the
/// coordinates that the entity itself is in. Empty when the file has none.
fn ready_block(doc: &CadDocument, e: &EntityType) -> Vec<EntityType> {
    match e {
        EntityType::Dimension(d) => doc
            .entities_in_block(&d.base().block_name)
            .filter(|c| !c.common().invisible)
            .cloned()
            .map(|mut c| {
                // the block belongs to this dimension alone: layer 0 in it is the layer of the dimension
                crate::attribs::by_reference(c.common_mut(), &d.base().common);
                if c.common().layer == "0" {
                    c.common_mut().layer.clone_from(&d.base().common.layer);
                }
                c
            })
            .collect(),
        EntityType::Table(t) => {
            let Some(at) = table_reference(doc, t) else { return Vec::new() };
            cells_of(doc, &at)
                .iter()
                .flat_map(|cell| {
                    doc.entities_in_block(&at.block_name)
                        .filter(|c| !c.common().invisible)
                        .flat_map(|c| cell.explode(std::slice::from_ref(c)))
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A table is a reference of its block at its insertion point, turned to its direction. A DXF names the block, a DWG
/// gives the handle of its record.
fn table_reference(doc: &CadDocument, t: &Table) -> Option<Insert> {
    let name = if doc.block_records.contains(&t.block_name) {
        t.block_name.clone()
    } else {
        let h = t.block_record_handle?;
        doc.block_records.iter().find(|b| b.handle == h)?.name.clone()
    };
    let mut at = Insert::new(name, t.insertion_point);
    at.common = t.common.clone();
    at.normal = t.normal;
    let along = acadrust::types::Matrix3::arbitrary_axis(t.normal).transpose() * t.horizontal_direction;
    if along.x != 0.0 || along.y != 0.0 {
        at.rotation = along.y.atan2(along.x);
    }
    Some(at)
}

/// The arrow at the first vertex of a leader: a small triangle (flat x, y, z triples), as long as the text is high
/// (the arrow size of the dimension style is not read from the file here). `None` for a leader without an arrow or a
/// path without direction.
fn leader_arrowhead(l: &acadrust::entities::Leader) -> Option<Vec<f64>> {
    if !l.arrow_enabled || l.vertices.len() < 2 {
        return None;
    }
    let (a, b) = (l.vertices[0], l.vertices[1]);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-12 {
        return None;
    }
    let wanted = if l.arrow_size > 0.0 {
        l.arrow_size
    } else if l.text_height > 0.0 {
        l.text_height
    } else {
        2.5
    };
    let size = wanted.min(len * 0.8);
    let (ux, uy) = (dx / len, dy / len);
    let (bx, by) = (a.x + ux * size, a.y + uy * size);
    let w = size / 6.0;
    Some(vec![a.x, a.y, a.z, bx - uy * w, by + ux * w, a.z, bx + uy * w, by - ux * w, a.z])
}

/// Walk a DIMENSION-block child, stamping every produced primitive's `h`
/// with the parent dimension's handle (spec 5.1, all descendants same `h`).
/// Internally reuses `elementary_prims` but overrides `meta.h` afterwards.
fn emit_walk_dim(
    doc: &CadDocument,
    e: &EntityType,
    dim_handle: &str,
    src: &SrcMeta,
    out: &mut Vec<Prim>,
    unsupported: &mut std::collections::HashMap<String, usize>,
    depth: usize,
    layer_colors: &std::collections::HashMap<String, u32>,
    ctx: &mut EmitCtx,
) {
    if depth > 16 {
        *unsupported
            .entry(format!("DEPTH_EXCEEDED::{}", src.ty))
            .or_insert(0) += 1;
        return;
    }
    // A5: definition points live on layer Defpoints inside *D… blocks;
    // AutoCAD never prints them — skip so they do not appear as points in
    // the scene.
    if let EntityType::Point(pt) = e {
        if pt.common.layer.eq_ignore_ascii_case("DEFPOINTS") {
            return;
        }
    }
    if let Some(mut prims) = prim_for(e, "", src, layer_colors) {
        for p in &mut prims {
            set_prim_handle(p, dim_handle);
        }
        emit_with_limit(out, prims, ctx);
        return;
    }
    if let Some(mut shown) = of_another_file(doc, e, "", src, layer_colors) {
        for p in &mut shown.prims {
            set_prim_handle(p, dim_handle);
        }
        emit_with_limit(out, shown.prims, ctx);
        return;
    }
    if let EntityType::Insert(insert) = e {
        // Nested INSERT inside a DIMENSION anonymous block (arrow heads,
        // marker circles) must be expanded, not treated as unsupported.
        emit_reference(doc, insert, Named::Whole(dim_handle), out, unsupported, depth, layer_colors, ctx);
        return;
    }
    let exploded = parts_of(e);
    if exploded.is_empty() {
        *unsupported.entry(type_tag(e)).or_insert(0) += 1;
        return;
    }
    for part in &exploded {
        emit_walk_dim(doc, part, dim_handle, src, out, unsupported, depth + 1, layer_colors, ctx);
    }
}

/// Overwrite `Meta.h` on a primitive (in place).
fn set_prim_handle(p: &mut Prim, h: &str) {
    let m: &mut Meta = match p {
        Prim::Line { meta, .. }
        | Prim::Poly { meta, .. }
        | Prim::Circle { meta, .. }
        | Prim::Arc { meta, .. }
        | Prim::Text { meta, .. }
        | Prim::Point { meta, .. }
        | Prim::Face { meta, .. }
        | Prim::Mesh { meta, .. }
        | Prim::Image { meta, .. }
        | Prim::Fill { meta, .. } => meta,
    };
    m.h = h.to_string();
}
/// Borrow a primitive's `Meta` regardless of variant (A6).
pub(crate) fn prim_meta(p: &Prim) -> &Meta {
    match p {
        Prim::Line { meta, .. }
        | Prim::Poly { meta, .. }
        | Prim::Circle { meta, .. }
        | Prim::Arc { meta, .. }
        | Prim::Text { meta, .. }
        | Prim::Point { meta, .. }
        | Prim::Face { meta, .. }
        | Prim::Mesh { meta, .. }
        | Prim::Image { meta, .. }
        | Prim::Fill { meta, .. } => meta,
    }
}

pub(crate) fn prim_meta_mut(p: &mut Prim) -> &mut Meta {
    match p {
        Prim::Line { meta, .. }
        | Prim::Poly { meta, .. }
        | Prim::Circle { meta, .. }
        | Prim::Arc { meta, .. }
        | Prim::Text { meta, .. }
        | Prim::Point { meta, .. }
        | Prim::Face { meta, .. }
        | Prim::Mesh { meta, .. }
        | Prim::Image { meta, .. }
        | Prim::Fill { meta, .. } => meta,
    }
}

/// The weight (1/100 mm) a line is drawn with, from what it says (`raw`), its layer and the INSERT it sits in:
/// a number stands; by layer takes the layer's weight; by block takes the insert's; the default is 0.25 mm.
fn effective_line_weight(raw: i16, layer: &str, layer_lw: &std::collections::HashMap<String, i16>, block: Option<i16>) -> i16 {
    let of_layer = || match layer_lw.get(layer) {
        Some(w) if *w >= 0 => *w,
        _ => DEFAULT_LINE_WEIGHT,
    };
    match raw {
        w if w >= 0 => w,
        -1 => of_layer(),
        -2 => block.unwrap_or(DEFAULT_LINE_WEIGHT),
        _ => DEFAULT_LINE_WEIGHT,
    }
}

/// Replaces the line weight every primitive got from its entity by the effective one (see
/// [`effective_line_weight`]); an INSERT's own weight is what "by block" means for the primitives inside it.
fn resolve_line_weights(doc: &CadDocument, prims: &mut [Prim]) {
    let layer_lw: std::collections::HashMap<String, i16> =
        doc.layers.iter().map(|l| (l.name.clone(), l.line_weight.value())).collect();
    let insert_lw = by_insert(doc, prims, |e| effective_line_weight(e.common().line_weight.value(), &e.common().layer, &layer_lw, None));
    for p in prims.iter_mut() {
        let meta = prim_meta_mut(p);
        let block = meta.h.split('/').next().filter(|_| meta.h.contains('/')).and_then(|h| insert_lw.get(h)).copied();
        meta.lw = effective_line_weight(meta.lw, &meta.l, &layer_lw, block);
    }
}

/// `f` of every INSERT of the model that some of these primitives are inside of, by its handle.
fn by_insert<T>(doc: &CadDocument, prims: &[Prim], f: impl Fn(&EntityType) -> T) -> std::collections::HashMap<String, T> {
    let mut out = std::collections::HashMap::new();
    let mut last = "";
    for p in prims {
        let Some((h, _)) = prim_meta(p).h.split_once('/') else { continue };
        if h == last || out.contains_key(h) {
            continue;
        }
        last = h;
        let e = u64::from_str_radix(h, 16).ok().and_then(|n| doc.get_entity(acadrust::types::Handle::from(n)));
        if let Some(e) = e.filter(|e| matches!(e, EntityType::Insert(_))) {
            out.insert(h.to_string(), f(e));
        }
    }
    out
}

/// Gives every primitive the pattern of the linetype it is drawn with: its own, else its layer's, else (by block)
/// the one of the INSERT it sits in; scaled by LTSCALE and the entity's own scale. A solid line gets none.
fn resolve_line_types(doc: &CadDocument, prims: &mut [Prim]) {
    let scale = if doc.header.linetype_scale > 0.0 { doc.header.linetype_scale } else { 1.0 };
    let layer_lt: std::collections::HashMap<String, String> =
        doc.layers.iter().map(|l| (l.name.clone(), l.line_type.clone())).collect();
    let by = |n: &str, k: &str| n.eq_ignore_ascii_case(k);
    let of_layer = |layer: &str| layer_lt.get(layer).cloned().unwrap_or_default();
    let insert_lt = by_insert(doc, prims, |e| {
        let raw = e.common().linetype.clone();
        if raw.is_empty() || by(&raw, "bylayer") { of_layer(&e.common().layer) } else { raw }
    });
    for p in prims.iter_mut() {
        let meta = prim_meta_mut(p);
        let name = if meta.ltn.is_empty() || by(&meta.ltn, "bylayer") {
            of_layer(&meta.l)
        } else if by(&meta.ltn, "byblock") {
            meta.h
                .split('/')
                .next()
                .filter(|_| meta.h.contains('/'))
                .and_then(|h| insert_lt.get(h))
                .cloned()
                .unwrap_or_default()
        } else {
            meta.ltn.clone()
        };
        let k = scale * if meta.lts > 0.0 { meta.lts } else { 1.0 };
        meta.lt = crate::linetypes::pattern_of(doc, &name).map(|p| p.iter().map(|x| x * k).collect()).unwrap_or_default();
    }
}

/// The frozen layers that hide more than what lies on them. A block reference on a frozen layer is not drawn at all, on
/// whatever layers its parts are; one on a layer that is off hides only the parts that take its layer. The same goes for
/// the finished drawing of a dimension or a table.
pub(crate) struct Frozen {
    layers: std::collections::HashSet<String>,
    /// The layer of a reference, a dimension or a table by its handle, if that layer is frozen.
    seen: std::collections::HashMap<String, Option<String>>,
}

impl Frozen {
    pub(crate) fn new(layers: impl IntoIterator<Item = String>) -> Self {
        Frozen { layers: layers.into_iter().collect(), seen: std::collections::HashMap::new() }
    }

    /// The frozen layer that hides a primitive: its own, or the one of a whole that it is a part of.
    pub(crate) fn hides(&mut self, doc: &CadDocument, meta: &Meta) -> Option<String> {
        if self.layers.is_empty() {
            return None;
        }
        if self.layers.contains(&meta.l) {
            return Some(meta.l.clone());
        }
        meta.h.split('/').find_map(|h| {
            if let Some(known) = self.seen.get(h) {
                return known.clone();
            }
            let e = u64::from_str_radix(h, 16).ok().and_then(|n| doc.get_entity(acadrust::types::Handle::from(n)));
            let whole = e.filter(|e| matches!(e, EntityType::Insert(_) | EntityType::Dimension(_) | EntityType::Table(_)));
            let layer = whole.map(|e| e.common().layer.clone()).filter(|l| self.layers.contains(l));
            self.seen.insert(h.to_string(), layer.clone());
            layer
        })
    }
}

/// Table of layers for `Scene::layers` (name, resolved color, linetype, off,
/// frozen) straight from the DXF LAYER table.
pub fn scene_layers(doc: &CadDocument) -> Vec<LayerInfo> {
    doc.layers
        .iter()
        .map(|l| LayerInfo {
            name: l.name.clone(),
            color: crate::aci::rgb(&l.color).unwrap_or(0xFFFFFF),
            ltype: l.line_type.clone(),
            off: l.flags.off,
            frozen: l.flags.frozen,
        })
        .collect()
}

/// Assemble a full `Scene` from the model-space entities (spec 5.1):
/// prims, layers, counts/unsupported histograms, `units` ($INSUNITS name),
/// `bounds` computed from produced prims (spec: "по примитивам") and
/// `declared_bounds` straight from the header $EXTMIN/$EXTMAX.
pub fn build_scene(doc: &CadDocument) -> Scene {
    build_scene_limited(doc, MAX_PRIMS)
}
/// The most primitives of a scene (spec 5.1).
pub(crate) const MAX_PRIMS: usize = 2_000_000;

/// Same as `build_scene` but with a custom primitive cap — used to exercise
/// the global limit (review item 3) without allocating two million prims;
/// production code always uses the spec's 2,000,000.
pub fn build_scene_limited(doc: &CadDocument, max_prims: usize) -> Scene {
    build_scene_of(doc, scene_more::model_in_order(doc).into_iter(), max_prims)
}

/// The scene of the given top-level entities: model space, or (С30) the entities of a paper layout.
pub fn build_scene_of<'a>(doc: &'a CadDocument, entities: impl Iterator<Item = &'a EntityType>, max_prims: usize) -> Scene {
    build_scene_marked(doc, entities, max_prims, &mut |_| {})
}

/// The same; `mark` hears before each entity how many primitives there are so far.
pub(crate) fn build_scene_marked<'a>(
    doc: &'a CadDocument,
    entities: impl Iterator<Item = &'a EntityType>,
    max_prims: usize,
    mark: &mut dyn FnMut(usize),
) -> Scene {
    let mut prims = Vec::new();
    let mut counts = std::collections::HashMap::new();
    let mut unsupported = std::collections::HashMap::new();
    let mut ctx = EmitCtx::new();
    ctx.limit = max_prims;
    let layers = scene_layers(doc);
    // name -> resolved color 0xRRGGBB, used to resolve entity `ByLayer`.
    let layer_colors: std::collections::HashMap<String, u32> =
        layers.iter().map(|l| (l.name.clone(), l.color)).collect();

    for e in entities {
        if ctx.truncated {
            break;
        }
        mark(prims.len());
        let tag = type_tag(e);
        *counts.entry(tag.clone()).or_insert(0) += 1;
        if e.common().invisible {
            continue;
        }
        let src = SrcMeta::of(e);
        let before = prims.len();
        let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            emit_walk(doc, e, "", &src, &mut prims, &mut unsupported, 0, &layer_colors, &mut ctx);
        }));
        if walked.is_err() {
            // Fix A2: drop partial output of the broken entity, reset the
            // walk state and count it; one bad entity must never poison the
            // whole scene (or the SESSIONS mutex via cb_call).
            prims.truncate(before);
            ctx.done.retain(|r| r.end <= before);
            ctx.prims_emitted = before;
            ctx.block_path.clear();
            *unsupported.entry(format!("PANIC::{}", src.ty)).or_insert(0) += 1;
        }
    }
    let truncated = ctx.truncated;
    let endless = scene_more::cut_endless(&mut prims, &ctx.done);
    // what came from another drawing has the weights and the linetypes of that one already
    let mut from = 0;
    for r in ctx.done.iter().cloned().chain(std::iter::once(prims.len()..prims.len())) {
        resolve_line_weights(doc, &mut prims[from..r.start]);
        resolve_line_types(doc, &mut prims[from..r.start]);
        from = r.end;
    }
    let mut layers = layers;
    for l in std::mem::take(&mut ctx.layers) {
        // the layers of another drawing stand in the table of this one as a rule
        if !layers.iter().any(|x| x.name == l.name) {
            layers.push(l);
        }
    }
    // what a frozen layer hides is named by it: it goes with the layer and comes back with it
    let mut frozen = Frozen::new(layers.iter().filter(|l| l.frozen).map(|l| l.name.clone()));
    for p in &mut prims {
        if let Some(layer) = frozen.hides(doc, prim_meta(p)) {
            prim_meta_mut(p).l = layer;
        }
    }
    let mut scene = whole_scene(doc, prims, layers, counts, unsupported, truncated, &ctx.notes);
    scene.tied = endless || !ctx.done.is_empty();
    scene
}

/// The scene of these primitives: what is said of all of them together. `notes` are the warnings of single entities.
pub(crate) fn whole_scene(
    doc: &CadDocument,
    prims: Vec<Prim>,
    layers: Vec<LayerInfo>,
    counts: std::collections::HashMap<String, usize>,
    unsupported: std::collections::HashMap<String, usize>,
    truncated: bool,
    notes: &[(String, String)],
) -> Scene {
    // Bounds from the produced primitives (spec 5.1: computed across prims).
    let mut bounds = [0.0f64; 6]; // minx,miny,minz,maxx,maxy,maxz
    let mut have_point = false;
    for p in &prims {
        each_point(p, |pt| {
            if !have_point {
                bounds = [pt[0], pt[1], pt[2], pt[0], pt[1], pt[2]];
                have_point = true;
                return;
            }
            bounds[0] = bounds[0].min(pt[0]);
            bounds[1] = bounds[1].min(pt[1]);
            bounds[2] = bounds[2].min(pt[2]);
            bounds[3] = bounds[3].max(pt[0]);
            bounds[4] = bounds[4].max(pt[1]);
            bounds[5] = bounds[5].max(pt[2]);
        });
    }

    // $EXTMIN/$EXTMAX from the header (spec 5.1: `declared_bounds`).
    let extmin = doc.header.model_space_extents_min;
    let extmax = doc.header.model_space_extents_max;
    // Only report declared_bounds when $EXTMIN/$EXTMAX were actually set —
    // a fresh document leaves them at +1/-1e20 sentinels which is not real
    // data (spec 5.1: declared_bounds come "straight from the header").
    let declared_bounds = if extmin.x <= extmax.x
        && extmin.y <= extmax.y
        && extmin.z <= extmax.z
        && extmin.x.abs() < 1e19
        && extmax.x.abs() < 1e19
    {
        Some([extmin.x, extmin.y, extmin.z, extmax.x, extmax.y, extmax.z])
    } else {
        None
    };

    // H2: robust initial viewport (None for ordinary drawings).
    let view_bounds = view_bounds(&prims);

    // one warning per body that is drawn by its wires and has no surface
    let mut warnings: Vec<serde_json::Value> = Vec::new();
    let mut warned: std::collections::HashSet<String> = prims.iter().filter(|p| matches!(p, Prim::Mesh { .. })).map(|p| prim_meta(p).h.clone()).collect();
    for p in &prims {
        let m = prim_meta(p);
        if matches!(m.ty.as_str(), "3DSOLID" | "REGION" | "BODY") && warned.insert(m.h.clone()) {
            warnings.push(serde_json::json!({"type": "solid3d_not_meshed", "handle": m.h}));
        }
    }
    for (ty, h) in notes.iter().take(200) {
        warnings.push(serde_json::json!({"type": ty, "handle": h}));
    }
    Scene {
        prims,
        layers,
        counts,
        unsupported,
        warnings,
        units: Some(ins_units_name(doc.header.insertion_units).to_string()),
        bounds,
        declared_bounds,
        view_bounds,
        truncated,
        tied: false,
    }
}

/// Fix H2 (device finding on example_2000.dwg): one INSERT scaled x3256 puts
/// five lines ~2.7 million units away, `$EXTMIN/$EXTMAX` include them, and the
/// real drawing (~14 000 units wide) is fitted into ~9 screen pixels.
///
/// Robust initial viewport: take every primitive's XY bbox, find the median of
/// the bbox centres and the 90th-percentile distance from it per axis, keep the
/// primitives whose centre lies within 4x that distance, and return the union
/// of their bboxes plus a 5% margin. Returned only when the plain extents are
/// more than 8x wider/taller than that core — normal drawings (MEP) get
/// `None` and keep fitting the declared extents. Needs >= 20 primitives.
pub fn view_bounds(prims: &[Prim]) -> Option<[f64; 4]> {
    // A hatch pattern or a table is hundreds of primitives for one thing: it counts once, as the box of the whole,
    // so that one big hatch does not decide what "the middle of the drawing" is.
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    let mut open_group: Option<String> = None;
    for p in prims {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut points = 0;
        each_point(p, |q| {
            points += 1;
            b[0] = b[0].min(q[0]);
            b[1] = b[1].min(q[1]);
            b[2] = b[2].max(q[0]);
            b[3] = b[3].max(q[1]);
        });
        if points == 0 {
            continue;
        }
        if !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        let m = prim_meta(p);
        let grouped = matches!(m.ty.as_str(), "HATCH" | "TABLE");
        if grouped && open_group.as_deref() == Some(m.h.as_str()) {
            if let Some(last) = boxes.last_mut() {
                last[0] = last[0].min(b[0]);
                last[1] = last[1].min(b[1]);
                last[2] = last[2].max(b[2]);
                last[3] = last[3].max(b[3]);
                continue;
            }
        }
        open_group = if grouped { Some(m.h.clone()) } else { None };
        boxes.push(b);
    }
    if boxes.len() < 20 {
        return None;
    }
    // the one that would stand at `k` if they were sorted
    let nth = |mut v: Vec<f64>, k: usize| *v.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1;
    let cx: Vec<f64> = boxes.iter().map(|b| (b[0] + b[2]) / 2.0).collect();
    let cy: Vec<f64> = boxes.iter().map(|b| (b[1] + b[3]) / 2.0).collect();
    let mx = nth(cx.clone(), cx.len() / 2);
    let my = nth(cy.clone(), cy.len() / 2);
    let p90 = |c: &[f64], m: f64| nth(c.iter().map(|v| (v - m).abs()).collect(), (c.len() * 9 / 10).min(c.len() - 1));
    let (hx, hy) = (4.0 * p90(&cx, mx), 4.0 * p90(&cy, my));
    let union = |it: &mut dyn Iterator<Item = &[f64; 4]>| {
        let mut u = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for b in it {
            u[0] = u[0].min(b[0]);
            u[1] = u[1].min(b[1]);
            u[2] = u[2].max(b[2]);
            u[3] = u[3].max(b[3]);
        }
        u
    };
    let full = union(&mut boxes.iter());
    let mut core_it = boxes.iter().enumerate().filter_map(|(i, b)| {
        ((cx[i] - mx).abs() <= hx && (cy[i] - my).abs() <= hy).then_some(b)
    });
    let core = union(&mut core_it);
    if core[0] > core[2] {
        return None; // nothing inside the window (degenerate spread)
    }
    let (cw, ch) = ((core[2] - core[0]).max(1e-9), (core[3] - core[1]).max(1e-9));
    let (fw, fh) = (full[2] - full[0], full[3] - full[1]);
    if fw <= 8.0 * cw && fh <= 8.0 * ch {
        return None;
    }
    let (mgx, mgy) = (cw * 0.05, ch * 0.05);
    Some([core[0] - mgx, core[1] - mgy, core[2] + mgx, core[3] + mgy])
}

/// All coordinate triplets covered by one primitive (for bounds math).
pub(crate) fn each_point(p: &Prim, mut f: impl FnMut([f64; 3])) {
    let flat = |v: &[f64], f: &mut dyn FnMut([f64; 3])| v.chunks_exact(3).for_each(|c| f([c[0], c[1], c[2]]));
    match p {
        Prim::Line { p, .. } => flat(p, &mut f),
        Prim::Poly { p, .. } | Prim::Face { p, .. } | Prim::Mesh { p, .. } | Prim::Image { edge: p, .. } => flat(p, &mut f),
        Prim::Circle { c, r, .. } | Prim::Arc { c, r, .. } => {
            f([c[0] - r, c[1] - r, c[2]]);
            f([c[0] + r, c[1] + r, c[2]]);
        }
        Prim::Text { p, .. } | Prim::Point { p, .. } => f(*p),
        Prim::Fill { loops, .. } => loops.iter().for_each(|l| flat(l, &mut f)),
    }
}

/// Ellipse -> POLY: approximate with chords at <=5 degree angular step,
/// bypassing `EntityType::explode()` which bails out on degenerate ellipses
/// (major_axis_length < 1e-10 -> Vec::new() empties). Review item 6, second
/// half of the fix (the first half is nested INSERT inside DIMENSION blocks,
/// handled in emit_walk_dim's explicit Insert branch).
pub fn ellipse_poly_prim(
    ell: &acadrust::entities::Ellipse,
    insert_parent: &str,
    src: &SrcMeta,
    layer_colors: &std::collections::HashMap<String, u32>,
) -> Option<Prim> {
    let meta = make_meta(&EntityType::Ellipse(ell.clone()), src, insert_parent, layer_colors);
    let a = ell.major_axis.length();
    let b = ell.minor_axis_length();
    let px = ell.major_axis.length().max(1e-12);
    let major_dir = if a > 1e-12 { ell.major_axis * (1.0 / a) } else { acadrust::types::Vector3::new(1.0, 0.0, 0.0) };
    let minor_dir = cross(normalize(ell.normal), major_dir);
    let full = ell.is_full();
    let t_start = ell.start_parameter;
    // counter-clockwise from the start: an arc over the end of the long axis goes from 270 to 90 degrees
    let dt = if full { std::f64::consts::TAU } else { (ell.end_parameter - t_start).rem_euclid(std::f64::consts::TAU) };
    let steps = (dt.abs().to_degrees() / 5.0).ceil().max(2.0) as usize;
    let _ = px; // divisor reserved for future parameter tuning
    let mut pts: Vec<f64> = Vec::with_capacity((steps + 1) * 3);
    for i in 0..=steps {
        let t = t_start + dt * (i as f64 / steps as f64);
        let p = ell.center
            + major_dir * (a * t.cos())
            + minor_dir * (b * t.sin());
        pts.push(p.x);
        pts.push(p.y);
        pts.push(p.z);
    }
    Some(Prim::Poly {
        p: pts,
        closed: full,
        meta,
    })
}
