// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C10: a model from nothing (`new_ifc`), as `new_dxf` makes a drawing: an IFC4 project with its units, the
//! "Body" and "Axis" contexts, a site, a building and its storeys. Everything a new element needs is there, so the
//! first `add_wall` or `add_preset` works at once.
//!
//! `{"op":"new_ifc","name":"House","units":"m"|"mm","storeys":[{"name":"Level 1","elevation":0}, ...]}`
use serde_json::{json, Value as J};

use super::*;

fn step_text(s: &str) -> String {
    // STEP strings: a quote is doubled, a backslash is doubled, anything outside ASCII is \X2\ hex \X0\
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            c if (' '..='~').contains(&c) => out.push(c),
            c => {
                let mut units = [0u16; 2];
                out.push_str("\\X2\\");
                for u in c.encode_utf16(&mut units) {
                    out.push_str(&format!("{:04X}", u));
                }
                out.push_str("\\X0\\");
            }
        }
    }
    out
}

/// A STEP real: always with its decimal point (`3.`, `0.25`, `1.E-5`).
fn real(x: f64) -> String {
    let s = format!("{x:?}");
    let (mant, exp) = match s.split_once('e') {
        Some((a, b)) => (a.to_string(), format!("E{b}")),
        None => (s, String::new()),
    };
    if mant.contains('.') {
        format!("{mant}{exp}")
    } else {
        format!("{mant}.{exp}")
    }
}

/// The STEP text of the new model, and the GlobalIds of its storeys.
pub(crate) fn new_model_text(v: &J, seed: u128) -> Result<(String, Vec<String>), ApiErr> {
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Project");
    let mm = match v.get("units").and_then(|x| x.as_str()).unwrap_or("m") {
        "m" | "metre" | "meter" | "metres" | "meters" => false,
        "mm" | "millimetre" | "millimeter" | "millimetres" | "millimeters" => true,
        other => return Err(err("bad_args", format!("\"units\" is m or mm, not {other}"))),
    };
    let storeys: Vec<(String, f64)> = match v.get("storeys") {
        None | Some(J::Null) => vec![("Level 1".into(), 0.0)],
        Some(J::Array(a)) if !a.is_empty() && a.len() <= 200 => a
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let n = s
                    .get("name")
                    .and_then(|x| x.as_str())
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .unwrap_or(format!("Level {}", i + 1));
                match s.get("elevation").and_then(|x| x.as_f64()) {
                    Some(e) if e.is_finite() => Ok((n, e)),
                    _ => Err(err("bad_args", "every storey needs \"elevation\" (metres)")),
                }
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(err("bad_args", "\"storeys\" is a list of 1..200 {name, elevation}")),
    };
    let k = if mm { 1000.0 } else { 1.0 };
    let seed_text = format!("{seed:032x}");
    let gid = |key: &str| {
        ifc::name_based_guid(&["sikkatucad", "new_ifc", &seed_text, key])
            .as_str()
            .to_string()
    };
    let now = {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let days = secs / 86_400;
        // civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
        let z = days as i64 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        let t = secs % 86_400;
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    };
    let mut d = String::new();
    let mut line = |s: String| {
        d.push_str(&s);
        d.push('\n');
    };
    line(format!(
        "#1=IFCPROJECT('{}',$,'{}',$,$,$,$,(#20),#10);",
        gid("project"),
        step_text(name)
    ));
    line(if mm {
        "#11=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);".into()
    } else {
        "#11=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);".into()
    });
    line("#12=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);".into());
    line("#13=IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);".into());
    line("#14=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);".into());
    line("#10=IFCUNITASSIGNMENT((#11,#12,#13,#14));".into());
    line("#22=IFCCARTESIANPOINT((0.,0.,0.));".into());
    line("#21=IFCAXIS2PLACEMENT3D(#22,$,$);".into());
    line(format!(
        "#20=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,{},#21,$);",
        real(if mm { 0.01 } else { 1.0e-5 })
    ));
    line("#23=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#20,$,.MODEL_VIEW.,$);".into());
    line("#24=IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Axis','Model',*,*,*,*,#20,$,.GRAPH_VIEW.,$);".into());
    line("#31=IFCLOCALPLACEMENT($,#21);".into());
    line(format!(
        "#30=IFCSITE('{}',$,'Site',$,$,#31,$,$,.ELEMENT.,$,$,$,$,$);",
        gid("site")
    ));
    line("#41=IFCLOCALPLACEMENT(#31,#21);".into());
    line(format!(
        "#40=IFCBUILDING('{}',$,'Building',$,$,#41,$,$,.ELEMENT.,$,$,$);",
        gid("building")
    ));
    line(format!("#50=IFCRELAGGREGATES('{}',$,$,$,#1,(#30));", gid("rel-site")));
    line(format!(
        "#51=IFCRELAGGREGATES('{}',$,$,$,#30,(#40));",
        gid("rel-building")
    ));
    let mut refs = Vec::new();
    let mut guids = Vec::new();
    for (i, (n, e)) in storeys.iter().enumerate() {
        let base = 100 + 4 * i;
        let g = gid(&format!("storey-{i}"));
        line(format!("#{}=IFCCARTESIANPOINT((0.,0.,{}));", base + 1, real(e * k)));
        line(format!("#{}=IFCAXIS2PLACEMENT3D(#{},$,$);", base + 2, base + 1));
        line(format!("#{}=IFCLOCALPLACEMENT(#41,#{});", base + 3, base + 2));
        line(format!(
            "#{base}=IFCBUILDINGSTOREY('{g}',$,'{}',$,$,#{},$,$,.ELEMENT.,{});",
            step_text(n),
            base + 3,
            real(e * k)
        ));
        refs.push(format!("#{base}"));
        guids.push(g);
    }
    line(format!(
        "#52=IFCRELAGGREGATES('{}',$,$,$,#40,({}));",
        gid("rel-storeys"),
        refs.join(",")
    ));
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [DesignTransferView]'),'2;1');\nFILE_NAME('{}.ifc','{now}',(''),(''),'SikkatuCAD','SikkatuCAD','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{d}ENDSEC;\nEND-ISO-10303-21;\n",
        step_text(name)
    );
    Ok((text, guids))
}

/// `new_ifc`: the model as an IFC session of its own; it has no file until `save`.
pub(crate) fn op_new_ifc(v: &J) -> Result<(IfcDoc, J), ApiErr> {
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for the GlobalIds: {e}")))?;
    let (text, storeys) = new_model_text(v, seed)?;
    let doc =
        IfcDoc::open(text.into_bytes()).map_err(|e| err("internal", format!("the new model does not read: {e}")))?;
    Ok((doc, json!({"format": "ifc", "schema": "IFC4", "storeys": storeys})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_into_step_as_step_writes_them() {
        assert_eq!(
            step_text("Дом 'A'"),
            "\\X2\\0414\\X0\\\\X2\\043E\\X0\\\\X2\\043C\\X0\\ ''A''"
        );
        assert_eq!(real(3.0), "3.0");
        assert_eq!(real(0.00001), "1.E-5");
        assert_eq!(real(-2.5), "-2.5");
    }
}
