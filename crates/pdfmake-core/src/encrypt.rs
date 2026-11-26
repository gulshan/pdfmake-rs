//! PDF Standard Security Handler, revision 6 (AES-256, ISO 32000-2).
//!
//! Encryption is applied as a post-processing step over the unencrypted PDF written by
//! `pdf-writer` (including objects embedded from `svg2pdf` chunks): every string is
//! replaced by an encrypted hex string, every stream body is encrypted, and a new
//! cross-reference table + trailer with `/Encrypt` and `/ID` is written.

use std::fmt::Write as _;

use aes::cipher::block_padding::{NoPadding, Pkcs7};
use aes::cipher::{BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit};
use aes::{Aes128, Aes256};
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::model::PdfPermissions;
use crate::PdfMakeError;

type Res<T> = Result<T, PdfMakeError>;

fn err(msg: impl Into<String>) -> PdfMakeError {
    PdfMakeError::Encryption(msg.into())
}

/// Passwords and permissions for the standard security handler.
#[derive(Debug, Clone)]
pub struct EncryptionSettings {
    pub user_password: String,
    pub owner_password: String,
    /// The `/P` permission flags.
    pub permissions: i32,
}

impl EncryptionSettings {
    /// Builds settings from pdfmake's `userPassword`, `ownerPassword` and `permissions`.
    /// Returns `None` when no password is set (no encryption).
    pub fn from_document(
        user: Option<&str>,
        owner: Option<&str>,
        permissions: Option<&PdfPermissions>,
    ) -> Option<Self> {
        if user.is_none() && owner.is_none() {
            return None;
        }
        let user_password = user.unwrap_or_default().to_string();
        let owner_password = owner
            .filter(|o| !o.is_empty())
            .unwrap_or(&user_password)
            .to_string();
        Some(Self {
            user_password,
            owner_password,
            permissions: permission_flags(permissions),
        })
    }
}

/// pdfkit-compatible `/P` flags (revision >= 3).
pub fn permission_flags(p: Option<&PdfPermissions>) -> i32 {
    let mut flags: u32 = 0xFFFF_F0C0;
    if let Some(p) = p {
        match p.printing.as_deref() {
            Some("lowResolution") => flags |= 0b0000_0000_0100,
            Some("highResolution") => flags |= 0b1000_0000_0100,
            _ => {}
        }
        let mut set = |on: Option<bool>, bit: u32| {
            if on == Some(true) {
                flags |= bit;
            }
        };
        set(p.modifying, 1 << 3);
        set(p.copying, 1 << 4);
        set(p.annotating, 1 << 5);
        set(p.filling_forms, 1 << 8);
        set(p.content_accessibility, 1 << 9);
        set(p.document_assembly, 1 << 10);
    }
    flags as i32
}

fn random_bytes<const N: usize>() -> Res<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).map_err(|e| err(format!("random source failed: {e}")))?;
    Ok(buf)
}

/// Truncates a UTF-8 password to 127 bytes (SASLprep is not applied).
fn password_bytes(pw: &str) -> &[u8] {
    let b = pw.as_bytes();
    &b[..b.len().min(127)]
}

/// ISO 32000-2 Algorithm 2.B (hardened hash for revision 6).
pub(crate) fn hash_r6(password: &[u8], salt: &[u8], udata: &[u8]) -> [u8; 32] {
    let mut k: Vec<u8> = {
        let mut h = Sha256::new();
        h.update(password);
        h.update(salt);
        h.update(udata);
        h.finalize().to_vec()
    };
    let mut round = 0usize;
    loop {
        let mut k1 = Vec::with_capacity(64 * (password.len() + k.len() + udata.len()));
        for _ in 0..64 {
            k1.extend_from_slice(password);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(udata);
        }
        let enc = cbc::Encryptor::<Aes128>::new_from_slices(&k[..16], &k[16..32])
            .expect("valid AES-128 key/iv")
            .encrypt_padded_vec_mut::<NoPadding>(&k1);
        let sum: u32 = enc[..16].iter().map(|&b| b as u32).sum();
        k = match sum % 3 {
            0 => Sha256::digest(&enc).to_vec(),
            1 => Sha384::digest(&enc).to_vec(),
            _ => Sha512::digest(&enc).to_vec(),
        };
        round += 1;
        let last = *enc.last().expect("non-empty");
        if round >= 64 && (last as usize) <= round - 32 {
            break;
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&k[..32]);
    out
}

fn aes256_cbc_no_iv(key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    cbc::Encryptor::<Aes256>::new_from_slices(key, &[0u8; 16])
        .expect("valid AES-256 key/iv")
        .encrypt_padded_vec_mut::<NoPadding>(data)
}

/// Encrypts a string or stream body: random 16-byte IV followed by AES-256-CBC/PKCS#7.
fn encrypt_data(key: &[u8; 32], data: &[u8]) -> Res<Vec<u8>> {
    let iv = random_bytes::<16>()?;
    let mut out = iv.to_vec();
    out.extend(
        cbc::Encryptor::<Aes256>::new_from_slices(key, &iv)
            .expect("valid AES-256 key/iv")
            .encrypt_padded_vec_mut::<Pkcs7>(data),
    );
    Ok(out)
}

struct EncryptDict {
    o: Vec<u8>,
    u: Vec<u8>,
    oe: Vec<u8>,
    ue: Vec<u8>,
    perms: Vec<u8>,
    p: i32,
}

fn build_encrypt_dict(settings: &EncryptionSettings, file_key: &[u8; 32]) -> Res<EncryptDict> {
    let user = password_bytes(&settings.user_password);
    let owner = password_bytes(&settings.owner_password);

    let salts = random_bytes::<16>()?;
    let (u_valid, u_key) = (&salts[..8], &salts[8..]);
    let mut u = hash_r6(user, u_valid, &[]).to_vec();
    u.extend_from_slice(u_valid);
    u.extend_from_slice(u_key);
    let ue = aes256_cbc_no_iv(&hash_r6(user, u_key, &[]), file_key);

    let salts = random_bytes::<16>()?;
    let (o_valid, o_key) = (&salts[..8], &salts[8..]);
    let mut o = hash_r6(owner, o_valid, &u).to_vec();
    o.extend_from_slice(o_valid);
    o.extend_from_slice(o_key);
    let oe = aes256_cbc_no_iv(&hash_r6(owner, o_key, &u), file_key);

    let mut perms_plain = [0u8; 16];
    perms_plain[..4].copy_from_slice(&settings.permissions.to_le_bytes());
    perms_plain[4..8].copy_from_slice(&[0xFF; 4]);
    perms_plain[8] = b'T';
    perms_plain[9..12].copy_from_slice(b"adb");
    perms_plain[12..16].copy_from_slice(&random_bytes::<4>()?);
    let mut block = aes::Block::clone_from_slice(&perms_plain);
    Aes256::new_from_slice(file_key)
        .expect("valid AES-256 key")
        .encrypt_block(&mut block);

    Ok(EncryptDict {
        o,
        u,
        oe,
        ue,
        perms: block.to_vec(),
        p: settings.permissions,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2 + 2);
    s.push('<');
    for b in bytes {
        let _ = write!(s, "{b:02X}");
    }
    s.push('>');
    s
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | b'\x0C' | b'\0')
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Minimal tokenizer/rewriter over one serialized PDF document.
struct Rewriter<'a> {
    src: &'a [u8],
    pos: usize,
    key: [u8; 32],
}

impl Rewriter<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(is_ws) {
            self.pos += 1;
        }
    }

    fn read_token(&mut self) -> &[u8] {
        let start = self.pos;
        while self.peek().is_some_and(|c| !is_ws(c) && !is_delim(c)) {
            self.pos += 1;
        }
        &self.src[start..self.pos]
    }

    fn read_int(&mut self) -> Res<i64> {
        self.skip_ws();
        let tok = self.read_token();
        std::str::from_utf8(tok)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| err("expected integer"))
    }

    /// Parses a literal string `( ... )` starting at `(`, returning its decoded bytes.
    fn read_literal_string(&mut self) -> Res<Vec<u8>> {
        self.pos += 1; // '('
        let mut out = Vec::new();
        let mut depth = 1usize;
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.pos += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        other => out.push(other),
                    }
                }
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        Err(err("unterminated string"))
    }

    /// Parses a hex string `< ... >` starting at `<`.
    fn read_hex_string(&mut self) -> Res<Vec<u8>> {
        self.pos += 1;
        let mut nibbles = Vec::new();
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                b'>' => {
                    if nibbles.len() % 2 == 1 {
                        nibbles.push(0);
                    }
                    return Ok(nibbles.chunks(2).map(|p| (p[0] << 4) | p[1]).collect());
                }
                c if is_ws(c) => {}
                c => nibbles.push(
                    (c as char)
                        .to_digit(16)
                        .ok_or_else(|| err("invalid hex string"))? as u8,
                ),
            }
        }
        Err(err("unterminated hex string"))
    }

    /// Rewrites one indirect object body (after `N G obj`) up to and including `endobj`.
    fn rewrite_object(&mut self, out: &mut Vec<u8>) -> Res<()> {
        let mut depth = 0usize;
        let mut pending_length_key = false;
        // (start, end) in `out` and value of the stream dictionary's /Length.
        let mut length_slot: Option<(usize, usize, usize)> = None;

        loop {
            let Some(c) = self.peek() else {
                return Err(err("unexpected end of file in object"));
            };
            match c {
                c if is_ws(c) => {
                    out.push(c);
                    self.pos += 1;
                }
                b'%' => {
                    while let Some(c) = self.peek() {
                        out.push(c);
                        self.pos += 1;
                        if c == b'\n' || c == b'\r' {
                            break;
                        }
                    }
                }
                b'(' => {
                    let plain = self.read_literal_string()?;
                    out.extend_from_slice(hex(&encrypt_data(&self.key, &plain)?).as_bytes());
                    pending_length_key = false;
                }
                b'<' if self.src.get(self.pos + 1) == Some(&b'<') => {
                    out.extend_from_slice(b"<<");
                    self.pos += 2;
                    depth += 1;
                }
                b'<' => {
                    let plain = self.read_hex_string()?;
                    out.extend_from_slice(hex(&encrypt_data(&self.key, &plain)?).as_bytes());
                    pending_length_key = false;
                }
                b'>' if self.src.get(self.pos + 1) == Some(&b'>') => {
                    out.extend_from_slice(b">>");
                    self.pos += 2;
                    depth = depth.saturating_sub(1);
                }
                b'[' | b']' | b'{' | b'}' | b'>' | b')' => {
                    out.push(c);
                    self.pos += 1;
                }
                b'/' => {
                    let start = self.pos;
                    self.pos += 1;
                    let name = self.read_token();
                    pending_length_key = depth == 1 && name == b"Length";
                    out.extend_from_slice(&self.src[start..self.pos]);
                }
                _ => {
                    let start = self.pos;
                    let tok = self.read_token().to_vec();
                    if tok.is_empty() {
                        // Unknown delimiter; copy it to guarantee progress.
                        out.push(c);
                        self.pos += 1;
                        continue;
                    }
                    if pending_length_key {
                        let value: usize = std::str::from_utf8(&tok)
                            .ok()
                            .and_then(|s| s.parse().ok())
                            .ok_or_else(|| err("unsupported indirect stream /Length"))?;
                        length_slot = Some((out.len(), out.len() + tok.len(), value));
                        pending_length_key = false;
                    }
                    match tok.as_slice() {
                        b"endobj" => {
                            out.extend_from_slice(b"endobj");
                            return Ok(());
                        }
                        b"stream" => {
                            out.extend_from_slice(b"stream");
                            if self.peek() == Some(b'\r') {
                                self.pos += 1;
                            }
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                            out.push(b'\n');
                            let (ls, le, len) = length_slot
                                .take()
                                .ok_or_else(|| err("stream without /Length"))?;
                            let data = self
                                .src
                                .get(self.pos..self.pos + len)
                                .ok_or_else(|| err("stream data out of bounds"))?;
                            let enc = encrypt_data(&self.key, data)?;
                            self.pos += len;
                            out.extend_from_slice(&enc);
                            let new_len = enc.len().to_string();
                            out.splice(ls..le, new_len.bytes());
                        }
                        _ => out.extend_from_slice(&self.src[start..self.pos]),
                    }
                }
            }
        }
    }
}

/// Finds `/<key> <num> <gen> R` in a dictionary text and returns `"num gen R"`.
fn find_ref(dict: &str, key: &str) -> Option<String> {
    let idx = dict.find(&format!("/{key}"))?;
    let rest = dict[idx + key.len() + 1..].trim_start();
    let parts: Vec<&str> = rest.split_whitespace().take(3).collect();
    (parts.len() == 3 && parts[2].starts_with('R')).then(|| format!("{} {} R", parts[0], parts[1]))
}

/// Encrypts a complete, unencrypted PDF produced by `pdf-writer`.
pub fn encrypt_pdf(input: &[u8], settings: &EncryptionSettings) -> Res<Vec<u8>> {
    let file_key = random_bytes::<32>()?;
    let dict = build_encrypt_dict(settings, &file_key)?;

    // Header: copy leading comment lines verbatim.
    let mut pos = 0usize;
    while input.get(pos) == Some(&b'%') {
        while let Some(&c) = input.get(pos) {
            pos += 1;
            if c == b'\n' {
                break;
            }
        }
    }
    let mut out = input[..pos].to_vec();
    out.push(b'\n');

    let mut rw = Rewriter {
        src: input,
        pos,
        key: file_key,
    };
    let mut offsets: Vec<(u32, usize)> = Vec::new();
    loop {
        rw.skip_ws();
        if rw.pos >= input.len() {
            return Err(err("missing xref table"));
        }
        if input[rw.pos..].starts_with(b"xref") {
            break;
        }
        let num = rw.read_int()?;
        let gen = rw.read_int()?;
        rw.skip_ws();
        if rw.read_token() != b"obj" {
            return Err(err("expected 'obj'"));
        }
        offsets.push((num as u32, out.len()));
        out.extend_from_slice(format!("{num} {gen} obj").as_bytes());
        rw.rewrite_object(&mut out)?;
        out.extend_from_slice(b"\n\n");
    }

    let trailer_start = input[rw.pos..]
        .windows(7)
        .position(|w| w == b"trailer")
        .map(|i| rw.pos + i)
        .ok_or_else(|| err("missing trailer"))?;
    let trailer = String::from_utf8_lossy(&input[trailer_start..]);
    let root = find_ref(&trailer, "Root").ok_or_else(|| err("trailer without /Root"))?;
    let info = find_ref(&trailer, "Info");

    // Encryption dictionary (written in clear).
    let encrypt_id = offsets.iter().map(|o| o.0).max().unwrap_or(0) + 1;
    offsets.push((encrypt_id, out.len()));
    let encrypt_obj = format!(
        "{encrypt_id} 0 obj\n<<\n  /Filter /Standard\n  /V 5\n  /R 6\n  /Length 256\n  \
         /CF << /StdCF << /Type /CryptFilter /CFM /AESV3 /AuthEvent /DocOpen /Length 32 >> >>\n  \
         /StmF /StdCF\n  /StrF /StdCF\n  /EncryptMetadata true\n  /O {}\n  /U {}\n  /OE {}\n  /UE {}\n  \
         /P {}\n  /Perms {}\n>>\nendobj\n\n",
        hex(&dict.o),
        hex(&dict.u),
        hex(&dict.oe),
        hex(&dict.ue),
        dict.p,
        hex(&dict.perms),
    );
    out.extend_from_slice(encrypt_obj.as_bytes());

    // Cross-reference table.
    offsets.sort_by_key(|o| o.0);
    let size = encrypt_id + 1;
    let xref_offset = out.len();
    let mut xref = format!("xref\n0 {size}\n0000000000 65535 f\r\n");
    let mut next = 1u32;
    for &(num, off) in &offsets {
        while next < num {
            xref.push_str("0000000000 65535 f\r\n");
            next += 1;
        }
        let _ = write!(xref, "{off:010} 00000 n\r\n");
        next = num + 1;
    }
    out.extend_from_slice(xref.as_bytes());

    let id = hex(&random_bytes::<16>()?);
    let mut trailer_out = format!("trailer\n<<\n  /Size {size}\n  /Root {root}\n");
    if let Some(info) = info {
        let _ = writeln!(trailer_out, "  /Info {info}");
    }
    let _ = write!(
        trailer_out,
        "  /Encrypt {encrypt_id} 0 R\n  /ID [{id} {id}]\n>>\nstartxref\n{xref_offset}\n%%EOF"
    );
    out.extend_from_slice(trailer_out.as_bytes());
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aes::cipher::BlockDecryptMut;

    /// Recovers the file key from `/U` + `/UE` using the user password (Algorithm 2.A).
    pub(crate) fn file_key_from_user(u: &[u8], ue: &[u8], pw: &str) -> Option<[u8; 32]> {
        let pw = password_bytes(pw);
        if hash_r6(pw, &u[32..40], &[]) != u[..32] {
            return None;
        }
        let k = hash_r6(pw, &u[40..48], &[]);
        let key = cbc::Decryptor::<Aes256>::new_from_slices(&k, &[0u8; 16])
            .ok()?
            .decrypt_padded_vec_mut::<NoPadding>(ue)
            .ok()?;
        key.try_into().ok()
    }

    pub(crate) fn decrypt_data(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
        let (iv, body) = data.split_at(16);
        cbc::Decryptor::<Aes256>::new_from_slices(key, iv)
            .ok()?
            .decrypt_padded_vec_mut::<Pkcs7>(body)
            .ok()
    }

    #[test]
    fn permission_flags_match_pdfkit() {
        assert_eq!(permission_flags(None), 0xFFFF_F0C0u32 as i32);
        let p = PdfPermissions {
            printing: Some("highResolution".into()),
            copying: Some(true),
            ..Default::default()
        };
        assert_eq!(
            permission_flags(Some(&p)) as u32,
            0xFFFF_F0C0 | 0x804 | 0x10
        );
    }

    #[test]
    fn user_password_unlocks_file_key() {
        let settings = EncryptionSettings {
            user_password: "secret".into(),
            owner_password: "owner".into(),
            permissions: permission_flags(None),
        };
        let key = [7u8; 32];
        let d = build_encrypt_dict(&settings, &key).unwrap();
        assert_eq!(file_key_from_user(&d.u, &d.ue, "secret"), Some(key));
        assert_eq!(file_key_from_user(&d.u, &d.ue, "wrong"), None);
    }

    fn hex_after(pdf: &[u8], key: &str) -> Vec<u8> {
        let s = String::from_utf8_lossy(pdf);
        let i = s.find(&format!("/{key} <")).expect(key) + key.len() + 3;
        let end = s[i..].find('>').unwrap() + i;
        (i..end)
            .step_by(2)
            .map(|j| u8::from_str_radix(&s[j..j + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn encrypted_pdf_round_trips_with_user_password() {
        let doc: crate::DocumentDefinition = serde_json::from_str(
            r#"{ "compress": false, "userPassword": "pw", "ownerPassword": "own",
                 "info": { "title": "Top Secret Title" }, "content": ["Hello"] }"#,
        )
        .unwrap();
        let out = crate::PdfMake::new()
            .create_pdf(
                &doc,
                &crate::CreatePdfOptions::default(),
                &crate::NoopCallbackResolver,
            )
            .unwrap();
        let pdf = out.as_bytes();
        let text = String::from_utf8_lossy(pdf);
        assert!(text.contains("/Encrypt "), "trailer references /Encrypt");
        assert!(text.contains("/R 6") && text.contains("/AESV3"));
        assert!(text.contains("/ExtensionLevel 8"));
        assert!(!text.contains("Top Secret Title"), "strings are encrypted");
        assert!(!text.contains("(Hello)"), "content is encrypted");

        let key = file_key_from_user(&hex_after(pdf, "U"), &hex_after(pdf, "UE"), "pw")
            .expect("user password opens the document");
        // Decrypt every stream; the page content must contain the text operator.
        let mut found = false;
        let mut rest = pdf;
        while let Some(i) = rest.windows(10).position(|w| w == b">>\nstream\n") {
            let dict = String::from_utf8_lossy(&rest[..i]);
            let len_at = dict.rfind("/Length ").unwrap() + 8;
            let len: usize = dict[len_at..]
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let start = i + 10;
            let plain = decrypt_data(&key, &rest[start..start + len]).expect("stream decrypts");
            if plain.windows(2).any(|w| w == b"BT") && plain.windows(2).any(|w| w == b"Tj") {
                found = true;
            }
            rest = &rest[start + len..];
        }
        assert!(found, "decrypted page content stream");
    }

    #[test]
    fn literal_strings_are_decoded() {
        let mut rw = Rewriter {
            src: br"(a\(b\)\n\101)",
            pos: 0,
            key: [0; 32],
        };
        assert_eq!(rw.read_literal_string().unwrap(), b"a(b)\nA");
    }
}
