//! Document-level settings the way pdfmake passes them to pdfkit: the PDF `version`, the
//! `info` dictionary, XMP metadata, `subset` (PDF/A and PDF/UA identification), `tagged`,
//! `displayTitle` and `language`.

use std::collections::BTreeMap;

use pdf_writer::{Finish, Name, Pdf, Ref, TextStr};

use super::maybe_compress;
use crate::model::{DocumentDefinition, DocumentInfo, InfoValue};

/// pdfkit's sRGB output intent profile (ICC sRGB2014, freely redistributable).
const SRGB_ICC: &[u8] = include_bytes!("sRGB2014.icc");

/// `subset`: PDF/A part and conformance, or PDF/UA.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Subset {
    PdfA { part: u8, conformance: char },
    PdfUa,
}

impl Subset {
    /// pdfkit `initSubset`.
    fn parse(s: &str) -> Option<Self> {
        match s {
            "PDF/A-1" | "PDF/A-1a" | "PDF/A-1b" | "PDF/A-2" | "PDF/A-2a" | "PDF/A-2b"
            | "PDF/A-3" | "PDF/A-3a" | "PDF/A-3b" => {
                let b = s.as_bytes();
                let (part, conformance) = if b[b.len() - 3] == b'-' {
                    (
                        b[b.len() - 2],
                        (b[b.len() - 1] as char).to_ascii_uppercase(),
                    )
                } else {
                    (b[b.len() - 1], 'B')
                };
                Some(Self::PdfA {
                    part: part - b'0',
                    conformance,
                })
            }
            "PDF/UA" => Some(Self::PdfUa),
            _ => None,
        }
    }

    /// pdfkit's `subset === 1` (PDF/A-1 and PDF/UA): fonts list their glyphs in a `CIDSet`.
    pub fn needs_cid_set(self) -> bool {
        matches!(self, Self::PdfA { part: 1, .. } | Self::PdfUa)
    }
}

/// Document settings resolved for rendering.
pub(super) struct DocSettings {
    pub version: (u8, u8),
    /// pdfkit writes XMP metadata for versions other than 1.3.
    pub xmp: bool,
    pub subset: Option<Subset>,
    pub tagged: bool,
}

impl DocSettings {
    pub fn new(doc: &DocumentDefinition, encrypting: bool) -> Self {
        // pdfkit: unknown versions are 1.3; without `version`, 1.7 (pdfmake writes 1.3, but
        // the output uses later features such as transparency).
        let requested = doc.version.as_deref().map(|v| match v {
            "1.4" => (1, 4),
            "1.5" => (1, 5),
            "1.6" => (1, 6),
            "1.7" | "1.7ext3" => (1, 7),
            _ => (1, 3),
        });
        let mut version = requested.unwrap_or((1, 7));
        if encrypting {
            // AES-256 needs PDF 1.7 (Adobe extension level 8).
            version = version.max((1, 7));
        }
        Self {
            version,
            xmp: requested.is_some_and(|v| v != (1, 3)),
            subset: doc.subset.as_deref().and_then(Subset::parse),
            tagged: doc.tagged == Some(true),
        }
    }
}

/// Catalog entries written as indirect objects.
#[derive(Default)]
pub(super) struct CatalogRefs {
    pub metadata: Option<Ref>,
    pub output_intent: Option<Ref>,
    pub mark_info: Option<Ref>,
    pub struct_tree_root: Option<Ref>,
    pub viewer_preferences: Option<Ref>,
}

/// Writes the metadata, output intent and structure objects; returns the catalog entries.
pub(super) fn write_catalog_objects(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    doc: &DocumentDefinition,
    settings: &DocSettings,
    compress: bool,
) -> CatalogRefs {
    let mut refs = CatalogRefs::default();
    if settings.tagged {
        let id = alloc();
        pdf.indirect(id).dict().pair(Name(b"Marked"), true);
        refs.mark_info = Some(id);
        let id = alloc();
        let mut root = pdf.indirect(id).dict();
        root.pair(Name(b"Type"), Name(b"StructTreeRoot"));
        root.insert(Name(b"ParentTree"))
            .dict()
            .insert(Name(b"Nums"))
            .array();
        root.pair(Name(b"ParentTreeNextKey"), 0);
        root.finish();
        refs.struct_tree_root = Some(id);
    }
    if doc.display_title == Some(true) {
        let id = alloc();
        pdf.indirect(id).dict().pair(Name(b"DisplayDocTitle"), true);
        refs.viewer_preferences = Some(id);
    }
    if let Some(Subset::PdfA { .. }) = settings.subset {
        let profile = alloc();
        let (bytes, compressed) = maybe_compress(SRGB_ICC, compress);
        let mut stream = pdf.stream(profile, &bytes);
        if compressed {
            stream.filter(pdf_writer::Filter::FlateDecode);
        }
        stream.pair(Name(b"N"), 3);
        stream.finish();
        let id = alloc();
        let mut intent = pdf.indirect(id).dict();
        intent.pair(Name(b"Type"), Name(b"OutputIntent"));
        intent.pair(Name(b"S"), Name(b"GTS_PDFA1"));
        intent.pair(Name(b"Info"), TextStr("sRGB IEC61966-2.1"));
        intent.pair(
            Name(b"OutputConditionIdentifier"),
            TextStr("sRGB IEC61966-2.1"),
        );
        intent.pair(Name(b"DestOutputProfile"), profile);
        intent.finish();
        refs.output_intent = Some(id);
    }
    if settings.xmp {
        let id = alloc();
        let xml = xmp(doc.info.as_ref(), settings.subset);
        // Never compressed, so that tools can find it.
        let mut stream = pdf.stream(id, xml.as_bytes());
        stream.pair(Name(b"Type"), Name(b"Metadata"));
        stream.pair(Name(b"Subtype"), Name(b"XML"));
        stream.finish();
        refs.metadata = Some(id);
    }
    refs
}

/// pdfkit `endMetadata`: creation date, creator tool, title, author, subject, producer,
/// keywords, and the PDF/A or PDF/UA identification.
fn xmp(info: Option<&DocumentInfo>, subset: Option<Subset>) -> String {
    let entries = info.map(info_entries).unwrap_or_default();
    let text = |key: &str| match entries.get(key) {
        Some(InfoValue::Text(s)) => Some(escape_xml(s)),
        Some(InfoValue::Number(n)) => Some(n.to_string()),
        Some(InfoValue::Bool(b)) => Some(b.to_string()),
        None => None,
    };
    let mut x = String::from(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n",
    );
    x.push_str("<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n");
    if let Some(date) = entries.get("CreationDate").and_then(|v| match v {
        InfoValue::Text(s) => iso_date(s),
        _ => None,
    }) {
        x.push_str(&format!("<xmp:CreateDate>{date}</xmp:CreateDate>\n"));
    }
    if let Some(creator) = text("Creator") {
        x.push_str(&format!("<xmp:CreatorTool>{creator}</xmp:CreatorTool>\n"));
    }
    x.push_str("</rdf:Description>\n");
    let (title, author, subject) = (text("Title"), text("Author"), text("Subject"));
    if title.is_some() || author.is_some() || subject.is_some() {
        x.push_str(
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n",
        );
        if let Some(t) = title {
            x.push_str(&format!(
                "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>\n"
            ));
        }
        if let Some(a) = author {
            x.push_str(&format!(
                "<dc:creator><rdf:Seq><rdf:li>{a}</rdf:li></rdf:Seq></dc:creator>\n"
            ));
        }
        if let Some(s) = subject {
            x.push_str(&format!(
                "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{s}</rdf:li></rdf:Alt></dc:description>\n"
            ));
        }
        x.push_str("</rdf:Description>\n");
    }
    x.push_str("<rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n");
    if let Some(p) = text("Producer") {
        x.push_str(&format!("<pdf:Producer>{p}</pdf:Producer>\n"));
    }
    if let Some(k) = text("Keywords") {
        x.push_str(&format!("<pdf:Keywords>{k}</pdf:Keywords>\n"));
    }
    x.push_str("</rdf:Description>\n");
    match subset {
        Some(Subset::PdfA { part, conformance }) => x.push_str(&format!(
            "<rdf:Description xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" rdf:about=\"\">\n\
             <pdfaid:part>{part}</pdfaid:part>\n\
             <pdfaid:conformance>{conformance}</pdfaid:conformance>\n\
             </rdf:Description>\n"
        )),
        Some(Subset::PdfUa) => x.push_str(
            "<rdf:Description xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\" rdf:about=\"\">\n\
             <pdfuaid:part>1</pdfuaid:part>\n\
             </rdf:Description>\n",
        ),
        None => {}
    }
    x.push_str("</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>");
    x
}

/// `D:YYYYMMDDHHmmss…` → `YYYY-MM-DDTHH:mm:ssZ` (the time is taken as UTC, like pdfkit's).
fn iso_date(pdf_date: &str) -> Option<String> {
    let d = pdf_date.strip_prefix("D:").unwrap_or(pdf_date);
    let digits: String = d.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return None;
    }
    let part = |range: std::ops::Range<usize>, default: &str| {
        digits
            .get(range)
            .map_or(default.to_string(), str::to_string)
    };
    Some(format!(
        "{}-{}-{}T{}:{}:{}Z",
        &digits[0..4],
        part(4..6, "01"),
        part(6..8, "01"),
        part(8..10, "00"),
        part(10..12, "00"),
        part(12..14, "00"),
    ))
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' => out.push_str("&#xD;"),
            '\t' | '\n' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// pdfmake `createMetadata`: the info entries with their PDF keys. Standard keys are
/// capitalized (`title` → `Title`), other keys lose their spaces; empty values are skipped.
pub(super) fn info_entries(info: &DocumentInfo) -> BTreeMap<String, InfoValue> {
    const STANDARD: [&str; 9] = [
        "Title",
        "Author",
        "Subject",
        "Keywords",
        "Creator",
        "Producer",
        "CreationDate",
        "ModDate",
        "Trapped",
    ];
    let mut out = BTreeMap::new();
    let fields = [
        ("Title", &info.title),
        ("Author", &info.author),
        ("Subject", &info.subject),
        ("Keywords", &info.keywords),
        ("Creator", &info.creator),
        ("Producer", &info.producer),
        ("CreationDate", &info.creation_date),
        ("ModDate", &info.mod_date),
        ("Trapped", &info.trapped),
    ];
    for (key, value) in fields {
        if let Some(v) = value.as_ref().filter(|v| !v.is_empty()) {
            out.insert(key.to_string(), InfoValue::Text(v.clone()));
        }
    }
    for (key, value) in &info.custom {
        let empty = match value {
            None => true,
            Some(InfoValue::Text(s)) => s.is_empty(),
            Some(InfoValue::Number(n)) => *n == 0.0 || n.is_nan(),
            Some(InfoValue::Bool(b)) => !b,
        };
        let Some(value) = value.as_ref().filter(|_| !empty) else {
            continue;
        };
        let mut chars = key.chars();
        let capitalized: String = chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default();
        let key = if STANDARD.contains(&capitalized.as_str()) {
            capitalized
        } else {
            key.chars().filter(|c| !c.is_whitespace()).collect()
        };
        out.insert(key, value.clone());
    }
    out
}

/// Writes the document information dictionary (nothing when it has no entries).
pub(super) fn write_info(pdf: &mut Pdf, alloc: &mut impl FnMut() -> Ref, info: &DocumentInfo) {
    let entries = info_entries(info);
    if entries.is_empty() {
        return;
    }
    let mut dict = pdf.document_info(alloc());
    for (key, value) in &entries {
        let name = Name(key.as_bytes());
        match value {
            // pdfkit writes date strings and `Trapped` as strings too.
            InfoValue::Text(s) => dict.pair(name, TextStr(s)),
            InfoValue::Number(n) => dict.pair(name, *n as f32),
            InfoValue::Bool(b) => dict.pair(name, *b),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_subsets_like_pdfkit() {
        assert_eq!(
            Subset::parse("PDF/A-1a"),
            Some(Subset::PdfA {
                part: 1,
                conformance: 'A'
            })
        );
        assert_eq!(
            Subset::parse("PDF/A-3"),
            Some(Subset::PdfA {
                part: 3,
                conformance: 'B'
            })
        );
        assert_eq!(Subset::parse("PDF/UA"), Some(Subset::PdfUa));
        assert_eq!(Subset::parse("PDF/X"), None);
    }

    #[test]
    fn converts_pdf_dates_to_iso() {
        assert_eq!(
            iso_date("D:20260102030405Z").as_deref(),
            Some("2026-01-02T03:04:05Z")
        );
        assert_eq!(iso_date("D:2026").as_deref(), Some("2026-01-01T00:00:00Z"));
        assert_eq!(iso_date("x"), None);
    }
}
