//! Embedded files, the way pdfmake (`embedFiles`, `provideAttachment`) and pdfkit (`file`,
//! `fileAnnotation`) write them: an `EmbeddedFile` stream per distinct file, a `Filespec` per
//! use, the visible ones in the catalog's `EmbeddedFiles` name tree and all of them in its `AF`
//! array.

use std::collections::BTreeMap;

use md5::{Digest, Md5};
use pdf_writer::types::AnnotationType;
use pdf_writer::{Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use super::maybe_compress;
use crate::images::decode_data_url;
use crate::layout::{LayoutResult, PositionedAttachment};
use crate::model::{AttachmentRef, DocumentDefinition, FileSpec};
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// A resolved use of a file (one `Filespec`).
struct FileUse {
    name: String,
    data: Vec<u8>,
    description: Option<String>,
    relationship: String,
    hidden: bool,
    spec: Ref,
    /// Index into `EmbeddedFiles::streams`.
    stream: usize,
}

struct Stream {
    name: String,
    subtype: Option<String>,
    checksum: String,
    size: usize,
    id: Ref,
    /// Index of the use whose data the stream holds.
    data_from: usize,
}

/// All files of a document, with their object ids allocated.
pub(super) struct EmbeddedFiles {
    uses: Vec<FileUse>,
    streams: Vec<Stream>,
    /// Per page: the `Filespec` of each attachment annotation, in item order.
    pub page_specs: Vec<Vec<Ref>>,
}

impl EmbeddedFiles {
    pub fn collect(
        doc: &DocumentDefinition,
        layout: &LayoutResult,
        vfs: &VirtualFileSystem,
        alloc: &mut impl FnMut() -> Ref,
    ) -> Result<Self, PdfMakeError> {
        let mut files = EmbeddedFiles {
            uses: Vec::new(),
            streams: Vec::new(),
            page_specs: Vec::new(),
        };
        // pdfmake `embedFiles`: `name` defaults to the key; a file without `src` ends the list.
        for (key, file) in doc.files.iter().flat_map(|f| f.0.iter()) {
            let Some(src) = file.src.as_ref().map(|s| s.url()) else {
                break;
            };
            files.add(file, src, key, file.hidden.unwrap_or(false), vfs, alloc)?;
        }
        for page in &layout.pages {
            let mut specs = Vec::new();
            for a in page.attachments() {
                let file = match &a.file {
                    AttachmentRef::File(f) => f.as_ref(),
                    AttachmentRef::Name(name) => doc
                        .attachments
                        .as_ref()
                        .and_then(|list| list.get(name))
                        .ok_or_else(|| {
                            PdfMakeError::InvalidDocument(format!("No attachment: {name}"))
                        })?,
                };
                let src = file.src.as_ref().map(|s| s.url()).ok_or_else(|| {
                    PdfMakeError::InvalidDocument(
                        "The \"src\" key is required for attachments".into(),
                    )
                })?;
                // pdfkit `fileAnnotation`: hidden unless the file says otherwise.
                let hidden = file.hidden.unwrap_or(true);
                specs.push(files.add(file, src, src, hidden, vfs, alloc)?);
            }
            files.page_specs.push(specs);
        }
        Ok(files)
    }

    /// pdfkit `file`: a stream is reused for the same name and content.
    fn add(
        &mut self,
        file: &FileSpec,
        src: &str,
        default_name: &str,
        hidden: bool,
        vfs: &VirtualFileSystem,
        alloc: &mut impl FnMut() -> Ref,
    ) -> Result<Ref, PdfMakeError> {
        let (data, mut subtype) = load(src, vfs)?;
        if let Some(ref t) = file.mime_type {
            subtype = Some(t.clone());
        }
        let name = file
            .name
            .clone()
            .unwrap_or_else(|| default_name.to_string());
        let checksum = Md5::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let index = self.uses.len();
        let stream = match self.streams.iter().position(|s| {
            s.name == name && s.subtype == subtype && s.checksum == checksum && s.size == data.len()
        }) {
            Some(i) => i,
            None => {
                self.streams.push(Stream {
                    name: name.clone(),
                    subtype: subtype.clone(),
                    checksum,
                    size: data.len(),
                    id: alloc(),
                    data_from: index,
                });
                self.streams.len() - 1
            }
        };
        let spec = alloc();
        self.uses.push(FileUse {
            name,
            data,
            description: file.description.clone(),
            relationship: file
                .relationship
                .clone()
                .unwrap_or_else(|| "Unspecified".into()),
            hidden,
            spec,
            stream,
        });
        Ok(spec)
    }

    /// `EmbeddedFiles` name tree entries (a later file with the same name replaces an earlier
    /// one) and the `AF` array.
    pub fn catalog_entries(&self) -> (BTreeMap<&str, Ref>, Vec<Ref>) {
        let mut tree = BTreeMap::new();
        for u in self.uses.iter().filter(|u| !u.hidden) {
            tree.insert(u.name.as_str(), u.spec);
        }
        (tree, self.uses.iter().map(|u| u.spec).collect())
    }

    pub fn write(&self, pdf: &mut Pdf, compress: bool) {
        for s in &self.streams {
            let (bytes, compressed) = maybe_compress(&self.uses[s.data_from].data, compress);
            let mut stream = pdf.stream(s.id, &bytes);
            if compressed {
                stream.filter(Filter::FlateDecode);
            }
            stream.pair(Name(b"Type"), Name(b"EmbeddedFile"));
            if let Some(ref t) = s.subtype {
                stream.pair(Name(b"Subtype"), Name(t.as_bytes()));
            }
            stream
                .insert(Name(b"Params"))
                .dict()
                .pair(Name(b"CheckSum"), Str(s.checksum.as_bytes()))
                .pair(Name(b"Size"), s.size as i32);
        }
        for u in &self.uses {
            let mut spec = pdf.indirect(u.spec).dict();
            spec.pair(Name(b"Type"), Name(b"Filespec"));
            spec.pair(Name(b"AFRelationship"), Name(u.relationship.as_bytes()));
            spec.pair(Name(b"F"), TextStr(&u.name));
            spec.insert(Name(b"EF"))
                .dict()
                .pair(Name(b"F"), self.streams[u.stream].id);
            spec.pair(Name(b"UF"), TextStr(&u.name));
            if let Some(ref d) = u.description {
                spec.pair(Name(b"Desc"), TextStr(d));
            }
            spec.finish();
        }
    }

    /// pdfkit `fileAnnotation`: no border, black, the file's description as `Contents`.
    pub fn write_annotation(
        &self,
        pdf: &mut Pdf,
        id: Ref,
        a: &PositionedAttachment,
        spec: Ref,
        page_h: f32,
    ) {
        let [x, y, w, h] = a.rect;
        let description = self
            .uses
            .iter()
            .find(|u| u.spec == spec)
            .and_then(|u| u.description.as_deref());
        let mut annotation = pdf.annotation(id);
        annotation
            .subtype(AnnotationType::FileAttachment)
            .rect(Rect::new(x, page_h - y - h, x + w, page_h - y))
            .border(0.0, 0.0, 0.0, None);
        annotation
            .insert(Name(b"C"))
            .array()
            .items([0.0f32, 0.0, 0.0]);
        annotation.pair(Name(b"FS"), spec);
        if let Some(ref icon) = a.icon {
            annotation.pair(Name(b"Name"), Name(icon.as_bytes()));
        }
        if let Some(d) = description {
            annotation.pair(Name(b"Contents"), TextStr(d));
        }
        if let Some(bbox) = a.appearance_bbox {
            annotation
                .insert(Name(b"AP"))
                .dict()
                .insert(Name(b"N"))
                .dict()
                .pair(Name(b"Type"), Name(b"XObject"))
                .pair(Name(b"Subtype"), Name(b"Form"))
                .pair(Name(b"FormType"), 1)
                .insert(Name(b"BBox"))
                .array()
                .items(bbox);
        }
    }
}

/// The bytes of `src` and the MIME type of a base64 data URL (pdfkit reads only those
/// and files; pdfmake loads VFS entries and URLs into bytes first).
fn load(src: &str, vfs: &VirtualFileSystem) -> Result<(Vec<u8>, Option<String>), PdfMakeError> {
    if let Some(rest) = src.strip_prefix("data:") {
        let mime = rest
            .split_once(";base64,")
            .map(|(m, _)| m)
            .filter(|m| !m.is_empty());
        let data = decode_data_url(src)?.unwrap_or_default();
        return Ok((data, mime.map(str::to_string)));
    }
    vfs.get(src)
        .map(|b| (b.to_vec(), None))
        .ok_or_else(|| PdfMakeError::VfsFileNotFound(format!("attachment '{src}'")))
}
