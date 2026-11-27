//! QR code encoder: a port of the `qr.js` encoder bundled with pdfmake 0.3.15 (by Kang
//! Seonghoon, public domain / CC0), kept step for step so that version, mask and module
//! choices, including its quirks, match pdfmake exactly.

/// Mode bits (JIS X 0510:2004 Table 2).
const MODE_NUMERIC: u32 = 1;
const MODE_ALPHANUMERIC: u32 = 2;
const MODE_OCTET: u32 = 4;

/// ECC level values used in the format information (L, M, Q, H).
const ECCLEVEL_L: usize = 1;
const ECCLEVEL_M: usize = 0;
const ECCLEVEL_Q: usize = 3;
const ECCLEVEL_H: usize = 2;

/// Per version: generator polynomial degree and block count by ECC level, and the
/// alignment pattern positions.
#[rustfmt::skip]
const VERSIONS: [([u8; 4], [u8; 4], &[u8]); 41] = [
    ([0, 0, 0, 0], [0, 0, 0, 0], &[]),
    ([10, 7, 17, 13], [1, 1, 1, 1], &[]),
    ([16, 10, 28, 22], [1, 1, 1, 1], &[4, 16]),
    ([26, 15, 22, 18], [1, 1, 2, 2], &[4, 20]),
    ([18, 20, 16, 26], [2, 1, 4, 2], &[4, 24]),
    ([24, 26, 22, 18], [2, 1, 4, 4], &[4, 28]),
    ([16, 18, 28, 24], [4, 2, 4, 4], &[4, 32]),
    ([18, 20, 26, 18], [4, 2, 5, 6], &[4, 20, 36]),
    ([22, 24, 26, 22], [4, 2, 6, 6], &[4, 22, 40]),
    ([22, 30, 24, 20], [5, 2, 8, 8], &[4, 24, 44]),
    ([26, 18, 28, 24], [5, 4, 8, 8], &[4, 26, 48]),
    ([30, 20, 24, 28], [5, 4, 11, 8], &[4, 28, 52]),
    ([22, 24, 28, 26], [8, 4, 11, 10], &[4, 30, 56]),
    ([22, 26, 22, 24], [9, 4, 16, 12], &[4, 32, 60]),
    ([24, 30, 24, 20], [9, 4, 16, 16], &[4, 24, 44, 64]),
    ([24, 22, 24, 30], [10, 6, 18, 12], &[4, 24, 46, 68]),
    ([28, 24, 30, 24], [10, 6, 16, 17], &[4, 24, 48, 72]),
    ([28, 28, 28, 28], [11, 6, 19, 16], &[4, 28, 52, 76]),
    ([26, 30, 28, 28], [13, 6, 21, 18], &[4, 28, 54, 80]),
    ([26, 28, 26, 26], [14, 7, 25, 21], &[4, 28, 56, 84]),
    ([26, 28, 28, 30], [16, 8, 25, 20], &[4, 32, 60, 88]),
    ([26, 28, 30, 28], [17, 8, 25, 23], &[4, 26, 48, 70, 92]),
    ([28, 28, 24, 30], [17, 9, 34, 23], &[4, 24, 48, 72, 96]),
    ([28, 30, 30, 30], [18, 9, 30, 25], &[4, 28, 52, 76, 100]),
    ([28, 30, 30, 30], [20, 10, 32, 27], &[4, 26, 52, 78, 104]),
    ([28, 26, 30, 30], [21, 12, 35, 29], &[4, 30, 56, 82, 108]),
    ([28, 28, 30, 28], [23, 12, 37, 34], &[4, 28, 56, 84, 112]),
    ([28, 30, 30, 30], [25, 12, 40, 34], &[4, 32, 60, 88, 116]),
    ([28, 30, 30, 30], [26, 13, 42, 35], &[4, 24, 48, 72, 96, 120]),
    ([28, 30, 30, 30], [28, 14, 45, 38], &[4, 28, 52, 76, 100, 124]),
    ([28, 30, 30, 30], [29, 15, 48, 40], &[4, 24, 50, 76, 102, 128]),
    ([28, 30, 30, 30], [31, 16, 51, 43], &[4, 28, 54, 80, 106, 132]),
    ([28, 30, 30, 30], [33, 17, 54, 45], &[4, 32, 58, 84, 110, 136]),
    ([28, 30, 30, 30], [35, 18, 57, 48], &[4, 28, 56, 84, 112, 140]),
    ([28, 30, 30, 30], [37, 19, 60, 51], &[4, 32, 60, 88, 116, 144]),
    ([28, 30, 30, 30], [38, 19, 63, 53], &[4, 28, 52, 76, 100, 124, 148]),
    ([28, 30, 30, 30], [40, 20, 66, 56], &[4, 22, 48, 74, 100, 126, 152]),
    ([28, 30, 30, 30], [43, 21, 70, 59], &[4, 26, 52, 78, 104, 130, 156]),
    ([28, 30, 30, 30], [45, 22, 74, 62], &[4, 30, 56, 82, 108, 134, 160]),
    ([28, 30, 30, 30], [47, 24, 77, 65], &[4, 24, 52, 80, 108, 136, 164]),
    ([28, 30, 30, 30], [49, 25, 81, 68], &[4, 28, 56, 84, 112, 140, 168]),
];

const ALPHANUMERIC: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// QR options (pdfmake's `version`, `eccLevel`, `mode` and `mask`).
#[derive(Debug, Clone, Default)]
pub struct QrOptions<'a> {
    /// 1..=40; `None`, 0 or negative picks the smallest that fits.
    pub version: Option<i32>,
    /// `L` (default), `M`, `Q` or `H`, any case.
    pub ecc_level: Option<&'a str>,
    /// `numeric`, `alphanumeric` or `octet`, any case; `None` picks the smallest.
    pub mode: Option<&'a str>,
    /// 0..=7; `None` picks the best.
    pub mask: Option<i32>,
}

/// GF(2^8) tables (reducing polynomial x^8+x^4+x^3+x^2+1) and generator polynomials.
struct Gf {
    map: [u8; 255],
    /// `-1` for 0.
    invmap: [i32; 256],
    genpoly: Vec<Vec<i32>>,
}

impl Gf {
    fn new() -> Self {
        let mut map = [0u8; 255];
        let mut invmap = [-1i32; 256];
        let mut v: u32 = 1;
        for (i, m) in map.iter_mut().enumerate() {
            *m = v as u8;
            invmap[v as usize] = i as i32;
            v = (v * 2) ^ if v >= 128 { 0x11d } else { 0 };
        }
        let mut genpoly: Vec<Vec<i32>> = vec![Vec::new()];
        for i in 0..30usize {
            let prev = &genpoly[i];
            let mut poly = Vec::with_capacity(i + 1);
            for j in 0..=i {
                let a = if j < i {
                    map[prev[j] as usize] as i32
                } else {
                    0
                };
                let before = if j > 0 { prev[j - 1] } else { 0 };
                let b = map[((i as i32 + before) % 255) as usize] as i32;
                poly.push(invmap[(a ^ b) as usize]);
            }
            genpoly.push(poly);
        }
        Gf {
            map,
            invmap,
            genpoly,
        }
    }
}

fn needs_verinfo(ver: usize) -> bool {
    ver > 6
}

fn size_of(ver: usize) -> usize {
    4 * ver + 17
}

fn nfullbits(ver: usize) -> i64 {
    let v = &VERSIONS[ver];
    let ver = ver as i64;
    let mut nbits = 16 * ver * ver + 128 * ver + 64;
    if needs_verinfo(ver as usize) {
        nbits -= 36;
    }
    let m = v.2.len() as i64;
    if m > 0 {
        nbits -= 25 * m * m - 10 * m - 55;
    }
    nbits
}

fn ndatabits(ver: usize, ecc: usize) -> i64 {
    let v = &VERSIONS[ver];
    (nfullbits(ver) & !7) - 8 * v.0[ecc] as i64 * v.1[ecc] as i64
}

fn ndatalenbits(ver: usize, mode: u32) -> u32 {
    match mode {
        MODE_NUMERIC => match ver {
            0..10 => 10,
            10..27 => 12,
            _ => 14,
        },
        MODE_ALPHANUMERIC => match ver {
            0..10 => 9,
            10..27 => 11,
            _ => 13,
        },
        _ => {
            if ver < 10 {
                8
            } else {
                16
            }
        }
    }
}

fn max_data_len(ver: usize, mode: u32, ecc: usize) -> i64 {
    let nbits = ndatabits(ver, ecc) - 4 - ndatalenbits(ver, mode) as i64;
    match mode {
        MODE_NUMERIC => {
            nbits / 10 * 3
                + match nbits % 10 {
                    r if r < 4 => 0,
                    r if r < 7 => 1,
                    _ => 2,
                }
        }
        MODE_ALPHANUMERIC => nbits / 11 * 2 + if nbits % 11 < 6 { 0 } else { 1 },
        _ => nbits / 8,
    }
}

/// `validatedata`: numeric and alphanumeric data as ASCII bytes (alphanumeric uppercased),
/// octet data as UTF-8 of each UTF-16 unit (surrogates encode separately, as in qr.js).
fn validate(mode: u32, data: &str) -> Option<Vec<u8>> {
    match mode {
        MODE_NUMERIC => data
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| data.into()),
        MODE_ALPHANUMERIC => data
            .bytes()
            .all(|b| ALPHANUMERIC.contains(&b.to_ascii_uppercase()) && b.is_ascii())
            .then(|| data.to_ascii_uppercase().into_bytes()),
        _ => {
            let mut out = Vec::with_capacity(data.len());
            for ch in data.encode_utf16().map(u32::from) {
                if ch < 0x80 {
                    out.push(ch as u8);
                } else if ch < 0x800 {
                    out.extend([0xc0 | (ch >> 6) as u8, 0x80 | (ch & 0x3f) as u8]);
                } else {
                    out.extend([
                        0xe0 | (ch >> 12) as u8,
                        0x80 | ((ch >> 6) & 0x3f) as u8,
                        0x80 | (ch & 0x3f) as u8,
                    ]);
                }
            }
            Some(out)
        }
    }
}

/// Code words without ECC. Like qr.js, a terminator that overflows is not truncated.
fn encode(ver: usize, mode: u32, data: &[u8], maxbuflen: usize) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    let (mut bits, mut remaining) = (0u32, 8u32);
    let mut pack = |buf: &mut Vec<u8>, x: u32, mut n: u32| {
        if n >= remaining {
            n -= remaining;
            buf.push((bits | (x >> n)) as u8);
            while n >= 8 {
                n -= 8;
                buf.push(((x >> n) & 255) as u8);
            }
            bits = 0;
            remaining = 8;
        }
        if n > 0 {
            remaining -= n;
            bits |= (x & ((1 << n) - 1)) << remaining;
        }
    };
    let len = data.len();
    pack(&mut buf, mode, 4);
    pack(&mut buf, len as u32, ndatalenbits(ver, mode));
    match mode {
        MODE_NUMERIC => {
            let num = |s: &[u8]| s.iter().fold(0u32, |a, d| a * 10 + (d - b'0') as u32);
            let mut i = 2;
            while i < len {
                pack(&mut buf, num(&data[i - 2..=i]), 10);
                i += 3;
            }
            let rest = [0, 4, 7][len % 3];
            if rest > 0 {
                pack(&mut buf, num(&data[i - 2..]), rest);
            }
        }
        MODE_ALPHANUMERIC => {
            let code = |b: u8| ALPHANUMERIC.iter().position(|&c| c == b).unwrap_or(0) as u32;
            let mut i = 1;
            while i < len {
                pack(&mut buf, code(data[i - 1]) * 45 + code(data[i]), 11);
                i += 2;
            }
            if len % 2 == 1 {
                pack(&mut buf, code(data[i - 1]), 6);
            }
        }
        _ => {
            for &b in data {
                pack(&mut buf, b as u32, 8);
            }
        }
    }
    pack(&mut buf, 0, 4);
    if remaining < 8 {
        buf.push(bits as u8);
    }
    while buf.len() + 1 < maxbuflen {
        buf.extend([0xec, 0x11]);
    }
    if buf.len() < maxbuflen {
        buf.push(0xec);
    }
    buf
}

fn calculate_ecc(gf: &Gf, poly: &[u8], genpoly: &[i32]) -> Vec<u8> {
    let mut modulus: Vec<u8> = poly.to_vec();
    modulus.extend(std::iter::repeat_n(0, genpoly.len()));
    let mut i = 0;
    while i < poly.len() {
        let quotient = gf.invmap[modulus[i] as usize];
        i += 1;
        if quotient >= 0 {
            for (j, &g) in genpoly.iter().enumerate() {
                modulus[i + j] ^= gf.map[((quotient + g) % 255) as usize];
            }
        }
    }
    modulus.split_off(poly.len())
}

fn augment_eccs(gf: &Gf, poly: &[u8], nblocks: usize, genpoly: &[i32]) -> Vec<u8> {
    let subsize = poly.len() / nblocks;
    let pivot = nblocks - poly.len() % nblocks;
    let mut subsizes = Vec::with_capacity(nblocks + 1);
    let mut subsize0 = 0;
    for i in 0..nblocks {
        subsizes.push(subsize0);
        subsize0 += if i < pivot { subsize } else { subsize + 1 };
    }
    subsizes.push(subsize0);

    let eccs: Vec<Vec<u8>> = (0..nblocks)
        .map(|i| calculate_ecc(gf, &poly[subsizes[i]..subsizes[i + 1]], genpoly))
        .collect();
    let mut result = Vec::with_capacity(poly.len() + nblocks * genpoly.len());
    for i in 0..subsize {
        for &start in &subsizes[..nblocks] {
            result.push(poly[start + i]);
        }
    }
    for j in pivot..nblocks {
        result.push(poly[subsizes[j + 1] - 1]);
    }
    for i in 0..genpoly.len() {
        for ecc in &eccs {
            result.push(ecc[i]);
        }
    }
    result
}

fn augment_bch(poly: u32, p: u32, genpoly: u32, q: u32) -> u32 {
    let mut modulus = poly << q;
    for i in (0..p).rev() {
        if (modulus >> (q + i)) & 1 != 0 {
            modulus ^= genpoly << i;
        }
    }
    (poly << q) | modulus
}

type Grid = Vec<Vec<u8>>;

fn base_matrix(ver: usize) -> (Grid, Grid) {
    let n = size_of(ver);
    let mut matrix = vec![vec![0u8; n]; n];
    let mut reserved = vec![vec![0u8; n]; n];
    let blit = |matrix: &mut Grid,
                reserved: &mut Grid,
                (y, x): (usize, usize),
                (h, w): (usize, usize),
                bits: &[u32]| {
        for i in 0..h {
            for j in 0..w {
                matrix[y + i][x + j] = ((bits[i] >> j) & 1) as u8;
                reserved[y + i][x + j] = 1;
            }
        }
    };
    blit(
        &mut matrix,
        &mut reserved,
        (0, 0),
        (9, 9),
        &[0x7f, 0x41, 0x5d, 0x5d, 0x5d, 0x41, 0x17f, 0x00, 0x40],
    );
    blit(
        &mut matrix,
        &mut reserved,
        (n - 8, 0),
        (8, 9),
        &[0x100, 0x7f, 0x41, 0x5d, 0x5d, 0x5d, 0x41, 0x7f],
    );
    blit(
        &mut matrix,
        &mut reserved,
        (0, n - 8),
        (9, 8),
        &[0xfe, 0x82, 0xba, 0xba, 0xba, 0x82, 0xfe, 0x00, 0x00],
    );
    // Timing patterns, then alignment patterns over them (qr.js order).
    for i in 9..n - 8 {
        let bit = (!i & 1) as u8;
        matrix[6][i] = bit;
        matrix[i][6] = bit;
        reserved[6][i] = 1;
        reserved[i][6] = 1;
    }
    let aligns = VERSIONS[ver].2;
    let m = aligns.len();
    for i in 0..m {
        let minj = if i == 0 || i == m - 1 { 1 } else { 0 };
        let maxj = if i == 0 { m - 1 } else { m };
        for j in minj..maxj {
            let at = (aligns[i] as usize, aligns[j] as usize);
            blit(
                &mut matrix,
                &mut reserved,
                at,
                (5, 5),
                &[0x1f, 0x11, 0x15, 0x11, 0x1f],
            );
        }
    }
    if needs_verinfo(ver) {
        let code = augment_bch(ver as u32, 6, 0x1f25, 12);
        let mut k = 0;
        for i in 0..6 {
            for j in 0..3 {
                let bit = ((code >> k) & 1) as u8;
                k += 1;
                matrix[i][n - 11 + j] = bit;
                matrix[n - 11 + j][i] = bit;
                reserved[i][n - 11 + j] = 1;
                reserved[n - 11 + j][i] = 1;
            }
        }
    }
    (matrix, reserved)
}

fn put_data(matrix: &mut Grid, reserved: &Grid, buf: &[u8]) {
    let n = matrix.len() as i64;
    let mut k: usize = 0;
    let mut dir: i64 = -1;
    let mut i = n - 1;
    while i >= 0 {
        if i == 6 {
            i -= 1;
        }
        let mut jj = if dir < 0 { n - 1 } else { 0 };
        for _ in 0..n {
            for ii in (i - 1..=i).rev() {
                let (r, c) = (jj as usize, ii as usize);
                if reserved[r][c] == 0 {
                    // Bits past the buffer are 0 (qr.js: `undefined >> x`).
                    matrix[r][c] = buf.get(k >> 3).map_or(0, |b| (b >> (!k & 7)) & 1);
                    k += 1;
                }
            }
            jj += dir;
        }
        dir = -dir;
        i -= 2;
    }
}

// The mask formulas as JIS X 0510 writes them.
#[allow(clippy::manual_is_multiple_of)]
fn mask_bit(mask: i32, i: usize, j: usize) -> bool {
    match mask {
        0 => (i + j) % 2 == 0,
        1 => i % 2 == 0,
        2 => j % 3 == 0,
        3 => (i + j) % 3 == 0,
        4 => (i / 2 + j / 3) % 2 == 0,
        5 => (i * j) % 2 + (i * j) % 3 == 0,
        6 => ((i * j) % 2 + (i * j) % 3) % 2 == 0,
        _ => ((i + j) % 2 + (i * j) % 3) % 2 == 0,
    }
}

fn mask_data(matrix: &mut Grid, reserved: &Grid, mask: i32) {
    let n = matrix.len();
    for i in 0..n {
        for j in 0..n {
            if reserved[i][j] == 0 && mask_bit(mask, i, j) {
                matrix[i][j] ^= 1;
            }
        }
    }
}

fn put_format_info(matrix: &mut Grid, ecc: usize, mask: i32) {
    let n = matrix.len();
    let code = augment_bch(((ecc as u32) << 3) | mask as u32, 5, 0x537, 10) ^ 0x5412;
    let rows = [
        0,
        1,
        2,
        3,
        4,
        5,
        7,
        8,
        n - 7,
        n - 6,
        n - 5,
        n - 4,
        n - 3,
        n - 2,
        n - 1,
    ];
    let cols = [
        n - 1,
        n - 2,
        n - 3,
        n - 4,
        n - 5,
        n - 6,
        n - 7,
        n - 8,
        7,
        5,
        4,
        3,
        2,
        1,
        0,
    ];
    for i in 0..15 {
        let bit = ((code >> i) & 1) as u8;
        matrix[rows[i]][8] = bit;
        matrix[8][cols[i]] = bit;
    }
}

/// Penalty score of a masked matrix (lower is better), as qr.js computes it.
fn evaluate(matrix: &Grid) -> i64 {
    fn group_score(groups: &[usize]) -> i64 {
        let mut score = 0i64;
        for &g in groups {
            if g >= 5 {
                score += 3 + (g as i64 - 5);
            }
        }
        let mut i = 5;
        while i < groups.len() {
            let p = groups[i];
            if groups[i - 1] == p
                && groups[i - 2] == 3 * p
                && groups[i - 3] == p
                && groups[i - 4] == p
                && (groups[i - 5] >= 4 * p || groups.get(i + 1).is_some_and(|&g| g >= 4 * p))
            {
                score += 40;
            }
            i += 2;
        }
        score
    }
    let runs = |cell: &dyn Fn(usize) -> u8, n: usize| {
        let mut groups = vec![0usize];
        let mut j = 0;
        while j < n {
            let mut k = 0;
            while j < n && cell(j) != 0 {
                j += 1;
                k += 1;
            }
            groups.push(k);
            k = 0;
            while j < n && cell(j) == 0 {
                j += 1;
                k += 1;
            }
            groups.push(k);
        }
        groups
    };
    let n = matrix.len();
    let (mut score, mut blacks) = (0i64, 0usize);
    for i in 0..n {
        let row = &matrix[i];
        score += group_score(&runs(&|j| row[j], n));
        score += group_score(&runs(&|j| matrix[j][i], n));
        blacks += row[0] as usize;
        for j in 1..n {
            let p = row[j];
            blacks += p as usize;
            if let Some(next) = matrix.get(i + 1) {
                if row[j - 1] == p && next[j] == p && next[j - 1] == p {
                    score += 3;
                }
            }
        }
    }
    let density = blacks as f64 / n as f64 / n as f64;
    score + 10 * ((density - 0.5).abs() / 0.05) as i64
}

/// The module matrix (`true`: dark) of `data`, rows top to bottom.
pub fn encode_matrix(data: &str, options: &QrOptions) -> Result<Vec<Vec<bool>>, String> {
    let ecc = match options
        .ecc_level
        .unwrap_or("L")
        .to_ascii_uppercase()
        .as_str()
    {
        "L" => ECCLEVEL_L,
        "M" => ECCLEVEL_M,
        "Q" => ECCLEVEL_Q,
        "H" => ECCLEVEL_H,
        _ => return Err("invalid ECC level".into()),
    };
    let mode = match options.mode.map(str::to_ascii_lowercase).as_deref() {
        None => {
            if data.bytes().all(|b| b.is_ascii_digit()) {
                MODE_NUMERIC
            } else if data.bytes().all(|b| ALPHANUMERIC.contains(&b)) {
                MODE_ALPHANUMERIC
            } else {
                MODE_OCTET
            }
        }
        Some("numeric") => MODE_NUMERIC,
        Some("alphanumeric") => MODE_ALPHANUMERIC,
        Some("octet") => MODE_OCTET,
        Some(_) => return Err("invalid or unsupported mode".into()),
    };
    let data = validate(mode, data).ok_or("invalid data format")?;
    let ver = match options.version.filter(|v| *v > 0) {
        None => (1..=40)
            .find(|&v| data.len() as i64 <= max_data_len(v, mode, ecc))
            .ok_or("too large data for the Qr format")?,
        Some(v @ 1..=40) => v as usize,
        Some(_) => return Err("invalid Qr version! should be between 1 and 40".into()),
    };
    let mask = match options.mask {
        None | Some(-1) => None,
        Some(m @ 0..=7) => Some(m),
        Some(_) => return Err("invalid mask".into()),
    };

    let gf = Gf::new();
    let v = &VERSIONS[ver];
    let buf = encode(ver, mode, &data, (ndatabits(ver, ecc) >> 3) as usize);
    let buf = augment_eccs(&gf, &buf, v.1[ecc] as usize, &gf.genpoly[v.0[ecc] as usize]);
    let (mut matrix, reserved) = base_matrix(ver);
    put_data(&mut matrix, &reserved, &buf);

    let mask = match mask {
        Some(m) => m,
        None => {
            let mut best = (i64::MAX, 0);
            for m in 0..8 {
                mask_data(&mut matrix, &reserved, m);
                put_format_info(&mut matrix, ecc, m);
                let score = evaluate(&matrix);
                if score < best.0 {
                    best = (score, m);
                }
                mask_data(&mut matrix, &reserved, m);
            }
            best.1
        }
    };
    mask_data(&mut matrix, &reserved, mask);
    put_format_info(&mut matrix, ecc, mask);
    Ok(matrix
        .into_iter()
        .map(|row| row.into_iter().map(|b| b != 0).collect())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_mode_and_version_like_qr_js() {
        let size = |s: &str| encode_matrix(s, &QrOptions::default()).unwrap().len();
        assert_eq!(size("12345"), 21);
        assert_eq!(size("HELLO WORLD"), 21);
        assert_eq!(size("https://example.com/a/fairly/long/path?q=1"), 29);
        let h = QrOptions {
            ecc_level: Some("h"),
            ..Default::default()
        };
        assert_eq!(encode_matrix("12345", &h).unwrap().len(), 21);
        assert!(encode_matrix(
            "x",
            &QrOptions {
                mode: Some("numeric"),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn finder_patterns_are_in_place() {
        let m = encode_matrix("pdfmake", &QrOptions::default()).unwrap();
        let n = m.len();
        for (r, c) in [(0, 0), (0, n - 7), (n - 7, 0)] {
            assert!(m[r][c] && m[r + 6][c + 6] && !m[r + 1][c + 1] && m[r + 3][c + 3]);
        }
    }
}
