// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The shape of what is drawn, against numbers counted by hand: arcs of polylines, curves, multilines, meshes, the
// borders of hatches. `scene_curves.rs` looks at a half circle, which is the same arc on either side of its centre.
use acadrust::document::CadDocument;
use acadrust::entities::{
    BoundaryEdge, BoundaryPath, CircularArcEdge, EllipticArcEdge, EntityType, Hatch, Leader, LeaderPathType, LineEdge,
    LwPolyline, LwVertex, MLine, MLineFlags, MLineSegment, MLineVertex, Mesh, MeshFace,
    Polyline2D, Spline, Vertex2D,
};
use acadrust::types::{Vector2, Vector3};

use cadbridge::scene::{Prim, Scene};
use cadbridge::scene_emit::build_scene;

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn drawn(e: EntityType) -> Scene {
    let mut doc = CadDocument::new();
    doc.add_entity(e).unwrap();
    build_scene(&doc)
}

/// The points of the one polyline that is drawn.
fn poly(scene: &Scene) -> Vec<[f64; 2]> {
    match scene.prims.as_slice() {
        [Prim::Poly { p, .. }] => p.chunks_exact(3).map(|c| [c[0], c[1]]).collect(),
        other => panic!("one polyline expected, got {other:?}"),
    }
}

#[test]
fn an_arc_of_a_polyline_is_on_its_own_side_and_as_deep_as_its_bulge() {
    // The bulge is the tangent of a quarter of the angle: from (0, 0) to (10, 0) the arc is 5 x bulge deep, to the
    // right of the way for a positive one (it runs counterclockwise).
    for bulge in [0.1, 0.5, 1.0, 2.5, -0.1, -0.5, -1.0, -2.5] {
        let mut light = LwPolyline::new();
        light.vertices = vec![LwVertex::new(Vector2::new(0.0, 0.0)), LwVertex::new(Vector2::new(10.0, 0.0))];
        light.vertices[0].bulge = bulge;
        let mut heavy = Polyline2D::new();
        heavy.vertices = vec![Vertex2D::new(at(0.0, 0.0)), Vertex2D::new(at(10.0, 0.0))];
        heavy.vertices[0].bulge = bulge;
        for e in [EntityType::LwPolyline(light), EntityType::Polyline2D(heavy)] {
            let scene = drawn(e);
            // the old style of polyline comes in pieces
            let points: Vec<[f64; 2]> = scene
                .prims
                .iter()
                .flat_map(|p| match p {
                    Prim::Poly { p, .. } => p.chunks_exact(3).map(|c| [c[0], c[1]]).collect::<Vec<_>>(),
                    Prim::Arc { c, r, a0, a1, .. } => {
                        let turn = (a1 - a0).rem_euclid(360.0);
                        (0..=100)
                            .map(|i| (a0 + turn * f64::from(i) / 100.0).to_radians().sin_cos())
                            .map(|(sin, cos)| [c[0] + r * cos, c[1] + r * sin])
                            .collect()
                    }
                    other => panic!("unexpected {other:?}"),
                })
                .collect();
            let radius = 10.0 * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
            let deepest = points.iter().map(|q| q[1]).fold(0.0, |a: f64, y| if y.abs() > a.abs() { y } else { a });
            assert!((deepest + 5.0 * bulge).abs() < 2e-3 * radius, "bulge {bulge}: {deepest} deep");
            let centre = -5.0 * bulge + radius * bulge.signum();
            for q in &points {
                let off = ((q[0] - 5.0).hypot(q[1] - centre) - radius).abs();
                assert!(off < 1e-9 * radius.max(1.0), "bulge {bulge}: {q:?} is {off} off the arc");
            }
        }
    }
}

#[test]
fn a_spline_is_the_curve_of_its_net() {
    // a quarter of a circle, exact as a rational curve
    let mut curve = Spline::from_control_points(2, vec![at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]);
    curve.knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    curve.weights = vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0];
    let points = poly(&drawn(EntityType::Spline(curve)));
    assert_eq!((points[0], points[points.len() - 1]), ([10.0, 0.0], [0.0, 10.0]));
    for q in &points {
        assert!((q[0].hypot(q[1]) - 10.0).abs() < 1e-9, "{q:?} is off the circle");
    }

    // a cubic of three spans; its points at 0.5, 1, 1.5, 2 and 2.5 as ezdxf counts them
    let net = vec![at(0.0, 0.0), at(1.0, 5.0), at(4.0, 5.0), at(6.0, 0.0), at(9.0, -3.0), at(12.0, 0.0)];
    let mut curve = Spline::from_control_points(3, net);
    curve.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 3.0, 3.0];
    let points = poly(&drawn(EntityType::Spline(curve)));
    assert_eq!((points[0], points[points.len() - 1]), ([0.0, 0.0], [12.0, 0.0]));
    for (x, y) in [(1.760416667, 4.270833333), (3.583333333, 4.166666667), (5.0, 2.40625), (6.416666667, 0.083333333), (8.489583333, -1.677083333)] {
        // the distance to the nearest piece of the polyline
        let off = points
            .windows(2)
            .map(|w| {
                let (d, v) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [x - w[0][0], y - w[0][1]]);
                let t = ((v[0] * d[0] + v[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
                (v[0] - t * d[0]).hypot(v[1] - t * d[1])
            })
            .fold(f64::MAX, f64::min);
        assert!(off < 0.02, "({x}, {y}) is {off} off the curve");
    }
}

#[test]
fn a_curved_leader_goes_through_its_points() {
    let way = [at(0.0, 0.0), at(10.0, 8.0), at(20.0, 0.0), at(30.0, 4.0)];
    let mut leader = Leader::from_vertices(way.to_vec());
    leader.path_type = LeaderPathType::Spline;
    leader.arrow_enabled = false;
    let points = poly(&drawn(EntityType::Leader(leader)));
    assert!(points.len() > way.len() * 4, "it is a curve: {} points", points.len());
    for w in way {
        let near = points.iter().map(|q| (q[0] - w.x).hypot(q[1] - w.y)).fold(f64::MAX, f64::min);
        assert!(near < 1e-9, "{w:?} is {near} off the leader");
    }
}

#[test]
fn a_multiline_has_its_lines_where_the_file_puts_them() {
    // two lines 0 and 20 to the right of the way (100, 0) (100, 50): justification "top", scale 20
    let vertex = |x: f64, y: f64, miter: Vector3| {
        let mut v = MLineVertex::new(at(x, y));
        v.miter = miter;
        // how far each line passes, along the miter
        v.segments = [0.0, -20.0]
            .iter()
            .map(|d| MLineSegment { parameters: vec![*d, 0.0], area_fill_parameters: vec![] })
            .collect();
        v
    };
    let mut m = MLine::new();
    m.vertices = vec![
        vertex(0.0, 0.0, at(0.0, 1.0)),
        vertex(100.0, 0.0, at(-1.0, 1.0)),
        vertex(100.0, 50.0, at(-1.0, 0.0)),
    ];
    let lines = |m: &MLine| -> Vec<[f64; 4]> {
        drawn(EntityType::MLine(m.clone()))
            .prims
            .iter()
            .map(|p| match p {
                Prim::Line { p, .. } => [p[0], p[1], p[3], p[4]],
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    };
    assert_eq!(
        lines(&m),
        [[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 50.0], [0.0, -20.0, 120.0, -20.0], [120.0, -20.0, 120.0, 50.0]]
    );
    // a closed one comes back to its start
    m.flags |= MLineFlags::CLOSED;
    assert_eq!(lines(&m).len(), 6);
}

#[test]
fn a_face_of_a_mesh_with_five_corners_shows_its_outline() {
    let mut mesh = Mesh::new();
    mesh.vertices = vec![at(0.0, 0.0), at(10.0, 0.0), at(12.0, 6.0), at(5.0, 10.0), at(-2.0, 6.0)];
    mesh.faces = vec![MeshFace::new(vec![0, 1, 2, 3, 4])];
    let scene = drawn(EntityType::Mesh(mesh));
    // three triangles; an edge that is not hidden is drawn
    let mut edges: Vec<[f64; 4]> = Vec::new();
    for p in &scene.prims {
        let Prim::Face { p, inv, .. } = p else { panic!("unexpected {p:?}") };
        let c: Vec<[f64; 2]> = p.chunks_exact(3).map(|c| [c[0], c[1]]).collect();
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            if a != b && inv & (1 << i) == 0 {
                edges.push([a[0], a[1], b[0], b[1]]);
            }
        }
    }
    assert_eq!(scene.prims.len(), 3);
    assert_eq!(edges.len(), 5, "{edges:?}");
    assert!(edges.contains(&[-2.0, 6.0, 0.0, 0.0]), "{edges:?}");
}

/// The box (x0, y0, x1, y1) and the area of a solid hatch inside the edges.
fn filled(edges: Vec<BoundaryEdge>) -> ([f64; 4], f64) {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::external();
    edges.into_iter().for_each(|e| path.add_edge(e));
    hatch.paths = vec![path];
    let scene = drawn(EntityType::Hatch(Box::new(hatch)));
    let [Prim::Fill { loops, .. }] = scene.prims.as_slice() else { panic!("one region: {:?}", scene.prims) };
    assert_eq!(loops.len(), 1);
    let q: Vec<[f64; 2]> = loops[0].chunks_exact(3).map(|c| [c[0], c[1]]).collect();
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut twice = 0.0;
    for i in 0..q.len() {
        let (u, v) = (q[i], q[(i + 1) % q.len()]);
        b = [b[0].min(u[0]), b[1].min(u[1]), b[2].max(u[0]), b[3].max(u[1])];
        twice += u[0] * v[1] - v[0] * u[1];
    }
    (b, twice.abs() / 2.0)
}

fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02)
}

#[test]
fn a_clockwise_arc_of_a_hatch_border_runs_clockwise() {
    // An edge that runs clockwise has its angles counted clockwise in the file: 0 to 90 degrees is the quarter below
    // the X axis, and the same numbers counterclockwise the one above it.
    use std::f64::consts::{FRAC_PI_2, PI};
    let to = |x0: f64, y0: f64, x1: f64, y1: f64| {
        BoundaryEdge::Line(LineEdge { start: Vector2::new(x0, y0), end: Vector2::new(x1, y1) })
    };
    for (counter_clockwise, side) in [(true, 1.0), (false, -1.0)] {
        let round = BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(0.0, 0.0),
            radius: 10.0,
            start_angle: 0.0,
            end_angle: FRAC_PI_2,
            counter_clockwise,
        });
        let (b, area) = filled(vec![round, to(0.0, 10.0 * side, 0.0, 0.0), to(0.0, 0.0, 10.0, 0.0)]);
        assert!(close(b, [0.0, (10.0 * side).min(0.0), 10.0, (10.0 * side).max(0.0)]), "{counter_clockwise}: {b:?}");
        assert!((area - 25.0 * PI).abs() < 0.1, "{counter_clockwise}: {area}");

        // half of the ellipse 10 x 5 standing on its point: from the lower to the upper end of the long axis
        let long = BoundaryEdge::EllipticArc(EllipticArcEdge {
            center: Vector2::new(0.0, 0.0),
            major_axis_endpoint: Vector2::new(0.0, 10.0),
            minor_axis_ratio: 0.5,
            start_angle: 0.0,
            end_angle: PI,
            counter_clockwise,
        });
        let (b, area) = filled(vec![long, to(0.0, -10.0, 0.0, 10.0)]);
        // counterclockwise from the top of the long axis it goes over the left side
        assert!(close(b, [(-5.0 * side).min(0.0), -10.0, (-5.0 * side).max(0.0), 10.0]), "{counter_clockwise}: {b:?}");
        assert!((area - 25.0 * PI).abs() < 0.1, "{counter_clockwise}: {area}");
    }
}
