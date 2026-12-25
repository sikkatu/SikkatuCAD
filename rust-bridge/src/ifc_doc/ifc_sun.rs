// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `sun {date, guid?, storey?, lat?, lon?, utc_offset?, north?, min_elevation?}`: how long the sun reaches the windows of a
//! model on a day, with the shade that the building throws on itself: its eaves, its balconies, the depth of the opening.
//!
//! - The sun reaches a window when the way from the middle of the window to the sun is free. Panes of glass, doors of
//!   glass and rooms stand in nobody's way; trees and other houses are in nobody's way either when the model has none.
//! - The place is that of the site in the file (`RefLatitude`, `RefLongitude`), the north that of its context
//!   (`TrueNorth`); the request may name others.
//! - The position of the sun follows the equations of the NOAA solar calculator; the air bends its light, which is left out.
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::guid;
use super::ifc_mep::{attr, attr_ref, name_of};
use super::ifc_penetration::{ids_of, ray_triangle};
use super::ifc_takeoff::Reader;
use super::*;
use crate::raster::camera::{dot, normalize, V3};
use crate::refusal::Refusal;
use crate::render_scene::{Draw, RenderScene};

/// The day is looked at every so many minutes.
const STEP: f64 = 2.0;

/// The number of a day, by the calendar of today; 2000-01-01 is 0.
fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * (m - 3) + 2) / 5 + d - 1 - 730_425
}

/// The elevation of the sun and its azimuth from the north to the east, both in degrees, at a moment of universal time:
/// `day` days after noon of 2000-01-01.
fn sun_at(day: f64, lat: f64, lon: f64) -> (f64, f64) {
    let t = day / 36_525.0;
    let mean = (280.466_46 + t * (36_000.769_83 + t * 0.000_303_2)).rem_euclid(360.0);
    let anomaly = (357.529_11 + t * (35_999.050_29 - 0.000_153_7 * t)).to_radians();
    let round = 0.016_708_634 - t * (0.000_042_037 + 0.000_000_126_7 * t);
    let centre = anomaly.sin() * (1.914_602 - t * (0.004_817 + 0.000_014 * t)) + (2.0 * anomaly).sin() * (0.019_993 - 0.000_101 * t) + (3.0 * anomaly).sin() * 0.000_289;
    let node = (125.04 - 1_934.136 * t).to_radians();
    let seen = (mean + centre - 0.005_69 - 0.004_78 * node.sin()).to_radians();
    let tilt = (23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.000_59 - t * 0.001_813))) / 60.0) / 60.0 + 0.002_56 * node.cos()).to_radians();
    let declination = (tilt.sin() * seen.sin()).asin();
    let y = (tilt / 2.0).tan().powi(2);
    let l = mean.to_radians();
    // minutes that the sun is ahead of the clock
    let ahead = 4.0 * (y * (2.0 * l).sin() - 2.0 * round * anomaly.sin() + 4.0 * round * y * anomaly.sin() * (2.0 * l).cos() - 0.5 * y * y * (4.0 * l).sin() - 1.25 * round * round * (2.0 * anomaly).sin()).to_degrees();
    let minutes = (day + 0.5).rem_euclid(1.0) * 1440.0 + ahead + 4.0 * lon;
    let hour = (minutes / 4.0 - 180.0).to_radians();
    let lat = lat.to_radians();
    let up = lat.sin() * declination.sin() + lat.cos() * declination.cos() * hour.cos();
    let east = -declination.cos() * hour.sin();
    let north = declination.sin() * lat.cos() - declination.cos() * lat.sin() * hour.cos();
    (up.clamp(-1.0, 1.0).asin().to_degrees(), east.atan2(north).to_degrees().rem_euclid(360.0))
}

/// Degrees from the list of an `IfcCompoundPlaneAngleMeasure`: degrees, minutes, seconds, millionths of a second.
fn compound(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Option<f64> {
    let list = attr(m, schema, id, name)?.as_list()?;
    let at = |k: usize| list.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    (list.len() >= 3).then(|| at(0) + at(1) / 60.0 + (at(2) + at(3) / 1e6) / 3600.0)
}

/// The angle from the axis Y of the model to the true north, degrees, to the east.
pub(super) fn north_of(m: &Model, schema: &Schema) -> Option<f64> {
    ids_of(m, schema, "IfcGeometricRepresentationContext").into_iter().find_map(|c| {
        let d = attr(m, schema, attr_ref(m, schema, c, "TrueNorth")?, "DirectionRatios")?.as_list()?;
        let at = |k: usize| d.get(k).and_then(|x| x.unwrap_typed().as_f64());
        let (x, y) = (at(0)?, at(1)?);
        (x.hypot(y) > 1e-9).then(|| x.atan2(y).to_degrees())
    })
}

/// What can throw a shade: the triangles of a body in the world and their box.
struct Body {
    draw: usize,
    lo: V3,
    hi: V3,
    tris: Vec<[V3; 3]>,
}

fn body(i: usize, d: &Draw) -> Body {
    let at = |v: u32| {
        let p = &d.pos[3 * v as usize..3 * v as usize + 3];
        [0, 1, 2].map(|k| d.basis[0][k] * p[0] as f64 + d.basis[1][k] * p[1] as f64 + d.basis[2][k] * p[2] as f64 + d.origin[k])
    };
    Body { draw: i, lo: d.bbox.lo, hi: d.bbox.hi, tris: d.idx.chunks_exact(3).map(|t| [at(t[0]), at(t[1]), at(t[2])]).collect() }
}

fn meets(b: &Body, o: V3, d: V3) -> bool {
    let (mut near, mut far) = (0.0f64, f64::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < b.lo[k] || o[k] > b.hi[k] {
                return false;
            }
        } else {
            let (a, z) = ((b.lo[k] - o[k]) / d[k], (b.hi[k] - o[k]) / d[k]);
            near = near.max(a.min(z));
            far = far.min(a.max(z));
        }
    }
    near <= far && b.tris.iter().any(|t| ray_triangle(o, d, t).is_some_and(|t| t > 1e-3))
}

/// The way out through a window: square to its pane, to the side where more of the sky and of the land is seen.
fn outward(d: &Draw, bodies: &[Body], own: usize) -> V3 {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in d.pos.chunks_exact(3) {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let thin = (0..3).min_by(|a, b| (hi[*a] - lo[*a]).total_cmp(&(hi[*b] - lo[*b]))).unwrap_or(1);
    let n = normalize(d.basis[thin]);
    if n[2].abs() > 0.3 {
        return if n[2] > 0.0 { n } else { n.map(|x| -x) };
    }
    let eye = d.bbox.centre();
    let free = |side: f64| {
        let from = [0, 1, 2].map(|k| eye[k] + n[k] * side);
        (0..24)
            .filter(|i| {
                let (s, c) = (std::f64::consts::TAU * *i as f64 / 24.0).sin_cos();
                let to = normalize([c, s, if i % 2 == 0 { 0.0 } else { 0.7 }]);
                !bodies.iter().any(|b| b.draw != own && meets(b, from, to))
            })
            .count()
    };
    if free(1.0) >= free(-1.0) { n } else { n.map(|x| -x) }
}

pub(super) fn op_sun(m: &Model, schema: &Schema, scene: &RenderScene, v: &J) -> Result<J, ApiErr> {
    let bad = |what: &'static str, msg: String| ApiErr::from(Refusal::bad("param_bad_value", msg).param(what));
    let date = v.get("date").and_then(|x| x.as_str()).unwrap_or_default();
    let parts: Vec<i64> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    let days = |y: i64, mo: i64| day_number(if mo == 12 { y + 1 } else { y }, mo % 12 + 1, 1) - day_number(y, mo, 1);
    let [y, mo, d] = parts[..] else { return Err(bad("date", "\"date\" is a day like 2026-03-22".into())) };
    if !(1900..=2100).contains(&y) || !(1..=12).contains(&mo) || d < 1 || d > days(y, mo) {
        return Err(bad("date", "\"date\" is a day like 2026-03-22".into()));
    }
    let number = |key: &'static str, most: f64| -> Result<Option<f64>, ApiErr> {
        match v.get(key) {
            None | Some(J::Null) => Ok(None),
            Some(x) => x.as_f64().filter(|x| x.abs() <= most).map(Some).ok_or_else(|| bad(key, format!("\"{key}\" is a number from -{most} to {most}"))),
        }
    };
    let site = ids_of(m, schema, "IfcSite").into_iter().find(|s| compound(m, schema, *s, "RefLatitude").is_some());
    let place = |key: &'static str, name: &str, most: f64| -> Result<Option<f64>, ApiErr> { Ok(number(key, most)?.or_else(|| site.and_then(|s| compound(m, schema, s, name)))) };
    let (Some(lat), Some(lon)) = (place("lat", "RefLatitude", 90.0)?, place("lon", "RefLongitude", 180.0)?) else {
        return Err(Refusal::bad("needs_place", "the model does not say where the building stands: give \"lat\" and \"lon\"").param("lat").into());
    };
    let offset = number("utc_offset", 14.0)?.unwrap_or((lon / 15.0).round());
    let north = number("north", 360.0)?.or_else(|| north_of(m, schema)).unwrap_or(0.0);
    let least = number("min_elevation", 90.0)?.unwrap_or(0.0).max(0.0);

    // where the sun stands through the day, in the axes of the model
    let midnight = day_number(y, mo, d) as f64 - 0.5 - offset / 24.0;
    let day: Vec<(f64, V3)> = (0..(1440.0 / STEP) as usize)
        .filter_map(|i| {
            let minute = i as f64 * STEP;
            let (up, azimuth) = sun_at(midnight + minute / 1440.0, lat, lon);
            let (az, e) = ((azimuth + north).to_radians(), up.to_radians());
            (up > least).then(|| (minute, normalize([az.sin() * e.cos(), az.cos() * e.cos(), e.sin()])))
        })
        .collect();

    let reader = Reader::new(m, schema, false)?;
    let want = v.get("guid").and_then(|x| x.as_str());
    let storey = v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty());
    let on = |id: EntityId| reader.storey(id).map(|s| (guid(m, schema, s), name_of(m, schema, s)));
    let windows: Vec<EntityId> = ids_of(m, schema, "IfcWindow")
        .into_iter()
        .filter(|w| want.is_none_or(|g| guid(m, schema, *w).as_deref() == Some(g)))
        .filter(|w| storey.is_none_or(|s| on(*w).is_some_and(|(g, n)| g.as_deref() == Some(s) || n.as_deref() == Some(s))))
        .collect();
    if let (Some(g), true) = (want, windows.is_empty()) {
        return Err(Refusal::new("not_found", "no_such_element", format!("there is no window {g}")).param("guid").into());
    }
    let clear = |class: &str| matches!(class, "IfcWindow" | "IfcDoor" | "IfcSpace" | "IfcOpeningElement" | "IfcCurtainWall" | "IfcGrid" | "IfcAnnotation" | "IfcSite") || class.starts_with("IfcWindow") || class.starts_with("IfcDoor");
    let bodies: Vec<Body> = scene.draws.iter().enumerate().filter(|(i, d)| !clear(scene.infos[*i].class.as_str()) && !d.idx.is_empty()).map(|(i, d)| body(i, d)).collect();

    let clock = |minute: f64| format!("{:02}:{:02}", minute as i64 / 60, minute as i64 % 60);
    let mut list: Vec<J> = Vec::new();
    for w in windows {
        let g = guid(m, schema, w);
        let Some(i) = g.as_deref().and_then(|g| scene.find_guid(g)) else { continue };
        let eye = scene.draws[i].bbox.centre();
        let out = outward(&scene.draws[i], &bodies, i);
        // of one moment to the next mostly the same body is in the way
        let mut last = 0usize;
        let lit: Vec<f64> = day
            .iter()
            // light that comes through the house from its other side is not the sun in this window
            .filter(|(_, to)| dot(*to, out) > 0.0)
            .filter(|(_, to)| {
                if bodies.get(last).is_some_and(|b| meets(b, eye, *to)) {
                    return false;
                }
                match bodies.iter().position(|b| b.draw != i && meets(b, eye, *to)) {
                    Some(k) => {
                        last = k;
                        false
                    }
                    None => true,
                }
            })
            .map(|(minute, _)| *minute)
            .collect();
        let mut spans: Vec<[f64; 2]> = Vec::new();
        for t in &lit {
            match spans.last_mut() {
                Some(s) if t - s[1] < STEP * 1.5 => s[1] = *t,
                _ => spans.push([*t, *t]),
            }
        }
        let hours = |minutes: f64| (minutes / 60.0 * 100.0).round() / 100.0;
        let long = |s: &[f64; 2]| s[1] - s[0] + STEP;
        list.push(json!({
            "guid": g,
            "name": name_of(m, schema, w),
            "storey": on(w).and_then(|s| s.1),
            "hours": hours(spans.iter().map(long).fold(0.0, |a, b| a + b)),
            "longest": hours(spans.iter().map(long).fold(0.0, f64::max)),
            "spans": spans.iter().map(|s| json!([clock(s[0]), clock(s[1] + STEP)])).collect::<Vec<_>>(),
        }));
    }
    Ok(json!({
        "date": date, "lat": (lat * 1e4).round() / 1e4, "lon": (lon * 1e4).round() / 1e4, "utc_offset": offset, "north": (north * 100.0).round() / 100.0,
        "sunrise": day.first().map(|d| clock(d.0)), "sunset": day.last().map(|d| clock(d.0)),
        "total": list.len(), "windows": list,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_days_are_counted() {
        assert_eq!(day_number(2000, 1, 1), 0);
        assert_eq!(day_number(2000, 3, 1), 60);
        assert_eq!(day_number(2026, 12, 25), 9855);
        assert_eq!(day_number(1999, 12, 31), -1);
    }

    /// At noon by the sun of an equinox it stands as high as the pole is low, in the south; at midsummer in Greenwich it
    /// is 90 - 51.48 + 23.44 degrees high.
    #[test]
    fn the_sun_stands_where_the_almanac_has_it() {
        let highest = |y, mo, d, lat: f64| (0..1440).map(|i| sun_at(day_number(y, mo, d) as f64 - 0.5 + i as f64 / 1440.0, lat, 0.0)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let (up, azimuth) = highest(2026, 6, 21, 51.48);
        assert!((up - 61.96).abs() < 0.03 && (azimuth - 180.0).abs() < 0.6, "{up} {azimuth}");
        let (up, _) = highest(2026, 12, 21, 51.48);
        assert!((up - 15.08).abs() < 0.03, "{up}");
        // south of the equator it stands in the north
        let (_, azimuth) = highest(2026, 12, 21, -40.0);
        assert!(!(0.6..=359.4).contains(&azimuth), "{azimuth}");
        // in the morning in the east
        let (up, azimuth) = sun_at(day_number(2026, 3, 20) as f64 - 0.5 + 6.5 / 24.0, 0.0, 0.0);
        assert!(up > 0.0 && (azimuth - 90.0).abs() < 2.0, "{up} {azimuth}");
    }
}
