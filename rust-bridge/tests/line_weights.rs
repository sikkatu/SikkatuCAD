// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What a line is drawn with: the weight the scene reports (`lw`, 1/100 mm) is the one the entity says, or its
// layer's when the entity says "by layer"; a line that says nothing carries no `lw` key (0.25 mm).
use cadbridge::api_global::call;
use serde_json::{json, Value};

fn ok(req: Value) -> Value {
    let (s, b) = call(&req.to_string(), true);
    let v: Value = serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"));
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn line(s: u64, layer: &str, y: f64) -> String {
    ok(json!({"op":"add","session":s,"type":"LINE","layer":layer,"params":{"start":[0.0,y],"end":[10.0,y]}}))["h"]
        .as_str()
        .unwrap()
        .to_string()
}

fn prim_of<'a>(scene: &'a Value, h: &str) -> &'a Value {
    scene["prims"].as_array().unwrap().iter().find(|p| p["h"] == h).unwrap_or_else(|| panic!("no prim {h}"))
}

#[test]
fn the_scene_tells_the_weight_a_line_is_drawn_with() {
    let s = ok(json!({"op":"new_dxf","units":"mm"}))["session"].as_u64().unwrap();
    ok(json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"THICK","lineweight":50}}));
    ok(json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"THIN","lineweight":9}}));
    let plain = line(s, "0", 0.0);
    let on_thick = line(s, "THICK", 1.0);
    let on_thin = line(s, "THIN", 2.0);
    let own = line(s, "THICK", 3.0);
    ok(json!({"op":"edit","session":s,"target":own,"action":"set_lineweight","params":{"value":70}}));
    let by_default = line(s, "THICK", 4.0);
    ok(json!({"op":"edit","session":s,"target":by_default,"action":"set_lineweight","params":{"value":-3}}));

    let scene = ok(json!({"op":"scene","session":s}));
    assert!(prim_of(&scene, &plain).get("lw").is_none(), "a line that says nothing has no lw: {}", prim_of(&scene, &plain));
    assert_eq!(prim_of(&scene, &on_thick)["lw"], 50, "by layer: the layer's weight");
    assert_eq!(prim_of(&scene, &on_thin)["lw"], 9);
    assert_eq!(prim_of(&scene, &own)["lw"], 70, "its own number wins over the layer");
    assert!(prim_of(&scene, &by_default).get("lw").is_none(), "the default weight is 0.25 mm: no key");
    ok(json!({"op":"close","session":s}));
}

/// The picture: a line of 1 mm is several pixels wide, as on the screen (С24: the default), and one pixel with
/// `lineweights: false`.
#[test]
fn a_view_draws_the_weights_as_the_screen_unless_told_not_to() {
    let s = ok(json!({"op":"new_dxf","units":"mm"}))["session"].as_u64().unwrap();
    ok(json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"THICK","lineweight":100}}));
    line(s, "THICK", 0.0);
    let ink = |want_weights: Option<bool>| -> usize {
        let mut req = json!({"op":"view","session":s,"size":[200,100],"camera":{"preset":"top"},"want":["ids"]});
        if let Some(w) = want_weights {
            req["lineweights"] = json!(w);
        }
        let bytes = cadbridge::api_global::call_bytes(&req.to_string(), true);
        // the bundle: repeated [u32 length, little endian][bytes]; part 0 is JSON, the last is the id buffer
        let mut parts: Vec<&[u8]> = Vec::new();
        let mut at = 0;
        while at + 4 <= bytes.len() {
            let n = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            parts.push(&bytes[at + 4..at + 4 + n]);
            at += 4 + n;
        }
        let ids = parts.last().expect("the id buffer");
        ids.chunks_exact(4).filter(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) != 0).count()
    };
    let thin = ink(Some(false));
    let thick = ink(Some(true));
    assert!(thin > 50, "the line is drawn: {thin} pixels");
    assert!(thick >= thin * 3, "a 1 mm line is about four pixels wide: {thick} against {thin}");
    assert_eq!(ink(None), thick, "the default is the screen's: with weights");
    ok(json!({"op":"close","session":s}));
}
