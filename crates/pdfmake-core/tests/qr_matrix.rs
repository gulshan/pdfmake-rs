//! The QR encoder produces the same module matrices as pdfmake 0.3.15's `qrEnc.js` (expected
//! sizes and FNV-1a hashes of the module bits were generated with it).
use pdfmake_core::qr::{encode_matrix, QrOptions};

fn long(n: usize) -> String {
    (0..n).map(|i| (b'a' + (i % 10) as u8) as char).collect()
}

fn fnv(rows: &[Vec<bool>]) -> u64 {
    rows.iter()
        .flatten()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        })
}

#[rustfmt::skip]
const EXPECTED: [(usize, u64); 37] = [
    (21, 0xe43858bfd31a2001),
    (21, 0x20918f0bdded65eb),
    (21, 0xa183ffada18f0679),
    (21, 0x4fe453b7849971d),
    (21, 0xc66d4897a8933c1),
    (25, 0x9d983c3d277fc20f),
    (21, 0xed6e962c6c353f1f),
    (29, 0x663c06d72bc0e5d8),
    (21, 0x88c2f028bd1ab39b),
    (25, 0xc74ab865a282ad44),
    (21, 0xf32c7163ddcfa2d9),
    (21, 0x869085766afcd4e3),
    (25, 0x3d93fa118db0c037),
    (21, 0x7ef24648c906d49d),
    (21, 0x42402db4c61d664b),
    (21, 0xfd5cef5f75adc79b),
    (21, 0x74b90a2bea4559eb),
    (21, 0x40f801d41ac2cdcd),
    (57, 0x51b582a8860fbbe5),
    (45, 0x714056be0c074247),
    (21, 0x6bddfa767594e3b),
    (21, 0x5e6ddfc21e3cbdd5),
    (21, 0x596b06527d828201),
    (21, 0xa5046f88df570157),
    (21, 0xd176e65e39d70c69),
    (21, 0x8a9f0929445fbebf),
    (21, 0x8007d79d2a91ba67),
    (21, 0xeae4dba6fe2c5105),
    (21, 0x97c30e0d3f990b2f),
    (21, 0x90454724063c7789),
    (21, 0x3455668ebdd2a9a5),
    (61, 0xa03f2e8ac47bfbf7),
    (121, 0xd62fdaad55c8237f),
    (177, 0x26624c8ba67c58c5),
    (173, 0x33b989e96b74c097),
    (177, 0x8fec3e4eda5ac3fd),
    (157, 0x25704337c4347373),
];

#[test]
fn matrices_match_pdfmake() {
    let o = |ecc: Option<&'static str>,
             version: Option<i32>,
             mode: Option<&'static str>,
             mask: Option<i32>| {
        QrOptions {
            version,
            ecc_level: ecc,
            mode,
            mask,
        }
    };
    let none = o(None, None, None, None);
    let mut cases: Vec<(String, QrOptions)> = [
        "",
        "0",
        "12345",
        "0123456789012345678901234567890123456789",
        "HELLO WORLD",
        "HTTPS://EXAMPLE.COM/$%*+-./:",
        "hello world",
        "https://example.com/a/fairly/long/path?q=1",
        "héllo wörld",
        "日本語のテキスト",
        "emoji 😀 here",
        "abcdefghijklmnopq",
        "abcdefghijklmnopqr",
        "01234567890123456789012345678901234567",
        "ABCDEFGHIJKLMNOPQRSTUVWXY",
    ]
    .iter()
    .map(|s| (s.to_string(), none.clone()))
    .collect();
    for opts in [
        o(Some("M"), None, None, None),
        o(Some("q"), None, None, None),
        o(Some("H"), None, None, None),
        o(None, Some(10), None, None),
        o(Some("H"), Some(7), None, None),
    ] {
        cases.push(("pdfmake".into(), opts));
    }
    for m in 0..8 {
        cases.push(("mask test".into(), o(None, None, None, Some(m))));
    }
    cases.push((
        "lower case".into(),
        o(None, None, Some("alphanumeric"), None),
    ));
    cases.push(("123".into(), o(None, None, Some("octet"), None)));
    cases.push(("777".into(), o(None, None, Some("Alphanumeric"), None)));
    cases.push((long(300), none.clone()));
    cases.push((long(1000), o(Some("M"), None, None, None)));
    cases.push((long(2953), none.clone()));
    cases.push((long(1200), o(Some("H"), None, None, None)));
    cases.push(("9".repeat(7089), none.clone()));
    cases.push(("A".repeat(1852), o(Some("Q"), None, None, None)));
    assert_eq!(cases.len(), EXPECTED.len());
    for (i, ((data, opts), &(size, hash))) in cases.iter().zip(&EXPECTED).enumerate() {
        let m = encode_matrix(data, opts).unwrap();
        assert_eq!(
            (m.len(), fnv(&m)),
            (size, hash),
            "case {i}: {:.40} {opts:?}",
            data
        );
    }
}

#[test]
fn invalid_options_are_errors() {
    let err = |data: &str, opts: QrOptions| encode_matrix(data, &opts).unwrap_err();
    assert_eq!(
        err(
            "x",
            QrOptions {
                ecc_level: Some("Z"),
                ..Default::default()
            }
        ),
        "invalid ECC level"
    );
    assert_eq!(
        err(
            "x",
            QrOptions {
                mode: Some("numeric"),
                ..Default::default()
            }
        ),
        "invalid data format"
    );
    assert_eq!(
        err(
            "x",
            QrOptions {
                version: Some(41),
                ..Default::default()
            }
        ),
        "invalid Qr version! should be between 1 and 40"
    );
    assert_eq!(
        err(
            "x",
            QrOptions {
                mask: Some(8),
                ..Default::default()
            }
        ),
        "invalid mask"
    );
    assert_eq!(
        err(&"x".repeat(3000), QrOptions::default()),
        "too large data for the Qr format"
    );
}

mod layout {
    use pdfmake_core::build::*;
    use pdfmake_core::layout::{layout_document, Paint, PathOp};
    use pdfmake_core::{PageItem, PdfMake};

    fn squares(doc: &DocumentDefinition) -> Vec<([f32; 4], Color)> {
        let pm = PdfMake::new();
        let laid = layout_document(doc, pm.fonts(), pm.vfs()).unwrap();
        laid.pages[0]
            .items
            .iter()
            .filter_map(|i| match i {
                PageItem::Vector(v) => match (&v.path[..], &v.fill) {
                    ([PathOp::Rect(x, y, w, h)], Some(Paint::Solid(c))) => {
                        Some(([*x, *y, *w, *h], *c))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    #[test]
    fn qr_nodes_draw_a_background_and_one_square_per_dark_module() {
        let doc = |n: Node| DocumentDefinition::new().content(nodes![n]);
        let plain = squares(&doc(qr("12345")));
        // Version 1: 21 modules of 5 pt.
        assert_eq!(
            plain[0],
            ([40.0, 40.0, 105.0, 105.0], Color::rgb(255, 255, 255))
        );
        assert!(plain[1..]
            .iter()
            .all(|(r, c)| r[2] == 5.0 && *c == Color::BLACK));

        let styled = squares(&doc(qr("12345")
            .qr_fit(50.0)
            .qr_padding(1.0)
            .foreground("red")
            .background("#eeeeee")
            .center()));
        // floor(50 / 21) = 2 pt modules, 1 module of padding on each side.
        let (bg, color) = styled[0];
        assert_eq!((bg[2], color), (46.0, Color::hex(0xeeeeee)));
        assert!((bg[0] + 23.0 - 297.64).abs() < 0.01, "centered: {bg:?}");
        assert_eq!(styled[1].1, Color::rgb(255, 0, 0));
        assert_eq!(styled.len(), plain.len());

        let json: DocumentDefinition = serde_json::from_str(
            r##"{ "content": [{ "qr": "12345", "fit": 50, "padding": 1, "foreground": "red",
                  "background": "#eeeeee", "alignment": "center" }] }"##,
        )
        .unwrap();
        assert_eq!(squares(&json), styled);
    }

    #[test]
    fn invalid_qr_options_fail_layout() {
        let doc = DocumentDefinition::new().content(nodes![qr("abc").qr_mode("numeric")]);
        let err = PdfMake::new().render(&doc).unwrap_err();
        assert!(
            err.to_string().contains("QR code: invalid data format"),
            "{err}"
        );
    }
}
