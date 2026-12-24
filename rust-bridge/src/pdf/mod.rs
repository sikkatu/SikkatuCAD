// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A PDF file, written from nothing (ISO 32000-1, version 1.7): its objects, streams and cross-reference table, and what
//! an archive asks for (PDF/A-2b, or PDF/A-3b when a file is attached): the metadata, the colour profile, fonts in the
//! file. What is on the pages comes from [`ink`] (lines, fills, letters) and [`letters`] (the fonts).
//!
//! Every length on a page is in points, 72 to an inch; a drawing counts in millimetres, see [`MM`].

pub(crate) mod ink;
pub(crate) mod letters;

use std::fmt::Write as _;

/// Points in a millimetre.
pub(crate) const MM: f64 = 72.0 / 25.4;

/// The number of an object of the file.
pub(crate) type Id = usize;

/// The objects of a file on its way. An object gets its number first and its content whenever it is known.
#[derive(Default)]
pub(crate) struct Pdf {
    objects: Vec<Vec<u8>>,
}

impl Pdf {
    pub fn new() -> Pdf {
        Pdf::default()
    }

    pub fn reserve(&mut self) -> Id {
        self.objects.push(Vec::new());
        self.objects.len()
    }

    pub fn put(&mut self, id: Id, body: impl Into<Vec<u8>>) {
        self.objects[id - 1] = body.into();
    }

    pub fn add(&mut self, body: impl Into<Vec<u8>>) -> Id {
        let id = self.reserve();
        self.put(id, body);
        id
    }

    /// A stream; `dict` is what its dictionary has besides the length. Data that does not get smaller is left as it is.
    pub fn stream(&mut self, dict: &str, data: &[u8]) -> Id {
        let id = self.reserve();
        self.put_stream(id, dict, data);
        id
    }

    pub fn put_stream(&mut self, id: Id, dict: &str, data: &[u8]) {
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
        if packed.len() < data.len() {
            self.put(id, raw_stream(&format!("{dict}/Filter/FlateDecode"), &packed));
        } else {
            self.put(id, raw_stream(dict, data));
        }
    }

    /// A stream that is packed already (a JPEG).
    pub fn packed_stream(&mut self, dict: &str, data: &[u8]) -> Id {
        self.add(raw_stream(dict, data))
    }

    /// The file. `root` is the catalog, `seed` anything that tells this file from others.
    pub fn finish(self, root: Id, info: Id, seed: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut at = Vec::with_capacity(self.objects.len());
        for (i, body) in self.objects.iter().enumerate() {
            at.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(if body.is_empty() { b"null" } else { body });
            out.extend_from_slice(b"\nendobj\n");
        }
        let start = out.len();
        let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        for a in &at {
            let _ = writeln!(xref, "{a:010} 00000 n ");
        }
        let id = file_id(seed, &out);
        let _ = write!(xref, "trailer\n<</Size {}/Root {root} 0 R/Info {info} 0 R/ID[<{id}><{id}>]>>\nstartxref\n{start}\n%%EOF\n", at.len() + 1);
        out.extend_from_slice(xref.as_bytes());
        out
    }
}

fn raw_stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<<{dict}/Length {}>>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

/// Sixteen bytes that belong to this content: two sums over it, forwards from different beginnings.
fn file_id(seed: &str, body: &[u8]) -> String {
    let mut h = [0xcbf2_9ce4_8422_2325u64, 0x9e37_79b9_7f4a_7c15];
    for (k, x) in h.iter_mut().enumerate() {
        for b in seed.bytes().chain(body.iter().copied().skip(k)) {
            *x = (*x ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{:016x}{:016x}", h[0], h[1])
}

/// A number as short as it can be: three places after the point are a third of a thousandth of a millimetre.
pub(crate) fn num(out: &mut Vec<u8>, v: f64) {
    let n = if v.is_finite() { (v * 1000.0).round().clamp(-9e15, 9e15) as i64 } else { 0 };
    if n < 0 {
        out.push(b'-');
    }
    let n = n.unsigned_abs();
    let (whole, mut part) = (n / 1000, n % 1000);
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut w = whole;
    while w > 0 || i == buf.len() {
        if w == 0 && part > 0 {
            break; // ".5"
        }
        i -= 1;
        buf[i] = b'0' + (w % 10) as u8;
        w /= 10;
    }
    out.extend_from_slice(&buf[i..]);
    if part > 0 {
        out.push(b'.');
        let mut unit = 100;
        while part > 0 {
            out.push(b'0' + (part / unit) as u8);
            part %= unit;
            unit /= 10;
        }
    }
}

/// The same as a text.
pub(crate) fn n(v: f64) -> String {
    let mut out = Vec::new();
    num(&mut out, v);
    String::from_utf8(out).expect("digits")
}

pub(crate) fn rect(r: [f64; 4]) -> String {
    format!("[{} {} {} {}]", n(r[0]), n(r[1]), n(r[2]), n(r[3]))
}

/// A text for people (a title, a note): in any script.
pub(crate) fn text(s: &str) -> String {
    let mut out = String::from("<FEFF");
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

/// `D:20261224120000Z` of `2026-12-24T12:00:00Z`.
pub(crate) fn date(iso: &str) -> String {
    let digits: String = iso.chars().take(19).filter(char::is_ascii_digit).collect();
    format!("(D:{digits}Z)")
}

fn escaped(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).map(|c| match c {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        c => c.to_string(),
    }).collect()
}

/// What the file says of itself, for the catalog: `/Metadata` and `/OutputIntents`, and the number of the info dictionary.
/// `part` is the part of PDF/A: 2, or 3 for a file with others inside.
pub(crate) fn about(pdf: &mut Pdf, title: &str, author: &str, iso: &str, part: u8) -> (String, Id) {
    let (t, a) = (escaped(title), escaped(author));
    let creator = if a.is_empty() { String::new() } else { format!("<dc:creator><rdf:Seq><rdf:li>{a}</rdf:li></rdf:Seq></dc:creator>") };
    let xmp = format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\
         <dc:format>application/pdf</dc:format><dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>{creator}\
         <xmp:CreatorTool>SikkatuCAD</xmp:CreatorTool><xmp:CreateDate>{iso}</xmp:CreateDate><xmp:ModifyDate>{iso}</xmp:ModifyDate>\
         <pdf:Producer>SikkatuCAD</pdf:Producer><pdfaid:part>{part}</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>\
         </rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
    );
    // the metadata of an archive is not packed: programs that know nothing of PDF find it
    let meta = pdf.add(raw_stream("/Type/Metadata/Subtype/XML", xmp.as_bytes()));
    let icc = pdf.stream("/N 3/Alternate/DeviceRGB", &srgb());
    let info = pdf.add(format!(
        "<</Title {}{}/Creator(SikkatuCAD)/Producer(SikkatuCAD)/CreationDate{d}/ModDate{d}>>",
        text(title),
        if author.is_empty() { String::new() } else { format!("/Author {}", text(author)) },
        d = date(iso),
    ));
    let intents = format!("/Metadata {meta} 0 R/OutputIntents[<</Type/OutputIntent/S/GTS_PDFA1/OutputConditionIdentifier(sRGB)/Info(sRGB)/DestOutputProfile {icc} 0 R>>]");
    (intents, info)
}

/// The colour profile of sRGB (ICC version 4), made here from its numbers: the primaries adapted to D50 and the curve.
fn srgb() -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |v: [f64; 3]| {
        let mut t = b"XYZ \0\0\0\0".to_vec();
        v.iter().for_each(|x| t.extend_from_slice(&fixed(*x)));
        t
    };
    let words = |s: &str| {
        let mut t = b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS".to_vec();
        t.extend_from_slice(&(2 * s.len() as u32).to_be_bytes());
        t.extend_from_slice(&28u32.to_be_bytes());
        s.encode_utf16().for_each(|u| t.extend_from_slice(&u.to_be_bytes()));
        t
    };
    let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
    for v in [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045] {
        curve.extend_from_slice(&fixed(v));
    }
    let mut chad = b"sf32\0\0\0\0".to_vec();
    for v in [1.047_882, 0.022_919, -0.050_201, 0.029_587, 0.990_479, -0.017_059, -0.009_232, 0.015_076, 0.751_678] {
        chad.extend_from_slice(&fixed(v));
    }
    let tags: [(&[u8; 4], Vec<u8>); 10] = [
        (b"desc", words("sRGB")),
        (b"cprt", words("CC0")),
        (b"wtpt", xyz([0.9642, 1.0, 0.8249])),
        (b"chad", chad),
        (b"rXYZ", xyz([0.436_066, 0.222_488, 0.013_916])),
        (b"gXYZ", xyz([0.385_147, 0.716_873, 0.097_076])),
        (b"bXYZ", xyz([0.143_066, 0.060_608, 0.714_096])),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    let first = 128 + 4 + 12 * tags.len();
    for (tag, body) in &tags {
        table.extend_from_slice(*tag);
        table.extend_from_slice(&((first + data.len()) as u32).to_be_bytes());
        table.extend_from_slice(&(body.len() as u32).to_be_bytes());
        data.extend_from_slice(body);
        while data.len() % 4 != 0 {
            data.push(0);
        }
    }
    let mut out = ((first + data.len()) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(b"\0\0\0\0\x04\x20\0\0mntrRGB XYZ ");
    [2026u16, 1, 1, 0, 0, 0].iter().for_each(|x| out.extend_from_slice(&x.to_be_bytes()));
    out.extend_from_slice(b"acsp");
    out.resize(68, 0);
    [0.9642, 1.0, 0.8249].iter().for_each(|x| out.extend_from_slice(&fixed(*x)));
    out.resize(128, 0);
    out.extend(table);
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_true() {
        let all = [(0.0, "0"), (-0.0001, "0"), (0.5, ".5"), (-0.25, "-.25"), (12.0, "12"), (595.2756, "595.276"), (-3.1, "-3.1"), (0.007, ".007"), (100.05, "100.05"), (f64::NAN, "0")];
        for (v, s) in all {
            assert_eq!(n(v), s, "{v}");
        }
    }

    #[test]
    fn a_text_takes_any_letter() {
        assert_eq!(text("Aж"), "<FEFF00410436>");
        assert_eq!(date("2026-12-24T12:03:04Z"), "(D:20261224120304Z)");
    }

    #[test]
    fn the_profile_says_how_long_it_is() {
        let p = srgb();
        assert_eq!(u32::from_be_bytes([p[0], p[1], p[2], p[3]]) as usize, p.len());
        assert_eq!(&p[36..40], b"acsp");
    }
}
