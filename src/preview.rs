use iced::widget::{image, svg};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

pub(crate) const EDIT_LIMIT: u64 = 8 * 1024 * 1024;
const PAGE: u64 = 4096;
const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum Preview {
    Image(image::Handle, u32, u32),
    Svg(svg::Handle),
    Page {
        offset: u64,
        size: u64,
        text: bool,
        content: String,
    },
}

impl Preview {
    pub(crate) fn open(path: &Path) -> io::Result<Option<Self>> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::other("Choose a regular file."));
        }
        let size = metadata.len();
        if Self::is_svg(path) && size <= EDIT_LIMIT {
            let bytes = read_at(&mut file, 0, EDIT_LIMIT + 1)?;
            // Broken SVG markup still opens as source so it can be inspected and fixed.
            if let Ok(preview) = Self::svg(bytes) {
                return Ok(Some(preview));
            }
        } else if size <= IMAGE_LIMIT {
            // Detect images by signature so preview works even without an extension.
            let reader =
                ::image::ImageReader::new(BufReader::new(&mut file)).with_guessed_format()?;
            if reader.format().is_some() {
                let mut reader = reader;
                let mut limits = ::image::Limits::default();
                limits.max_image_width = Some(8192);
                limits.max_image_height = Some(8192);
                limits.max_alloc = Some(128 * 1024 * 1024);
                reader.limits(limits);
                if let Ok(decoded) = reader.decode() {
                    let pixels = decoded.into_rgba8();
                    let (width, height) = pixels.dimensions();
                    return Ok(Some(Self::Image(
                        image::Handle::from_rgba(width, height, pixels.into_raw()),
                        width,
                        height,
                    )));
                }
                return Self::page(path, 0, false).map(Some);
            }
        }
        let text = looks_like_text(&read_at(&mut file, 0, PAGE)?);
        if text && size <= EDIT_LIMIT {
            Ok(None)
        } else {
            Self::page(path, 0, text).map(Some)
        }
    }

    pub(crate) fn is_svg(path: &Path) -> bool {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    }

    pub(crate) fn svg(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() as u64 > EDIT_LIMIT {
            return Err(io::Error::other(
                "SVG exceeds the image preview size limit.",
            ));
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|_| io::Error::other("SVG image preview requires UTF-8 source."))?;
        usvg::Tree::from_str(
            source.trim_start_matches('\u{feff}'),
            &usvg::Options::default(),
        )
        .map_err(|error| io::Error::other(format!("Cannot preview SVG: {error}")))?;
        Ok(Self::Svg(svg::Handle::from_memory(bytes)))
    }

    pub(crate) fn text_on_disk(path: &Path) -> io::Result<bool> {
        Ok(looks_like_text(&read_at(&mut File::open(path)?, 0, PAGE)?))
    }

    pub(crate) fn page_mode(&self) -> Option<(u64, bool)> {
        match self {
            Self::Page { offset, text, .. } => Some((*offset, *text)),
            _ => None,
        }
    }

    pub(crate) fn page(path: &Path, offset: u64, text: bool) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let offset = offset.min(size.saturating_sub(1) / PAGE * PAGE);
        // Read up to three extra bytes to finish a UTF-8 character at the page edge.
        let bytes = read_at(&mut file, offset, if text { PAGE + 3 } else { PAGE })?;
        let content = if text {
            let first = bytes
                .iter()
                .take_while(|&&byte| byte & 0xc0 == 0x80)
                .count()
                .min(3);
            let mut end = bytes.len().min(PAGE as usize);
            while bytes.get(end).is_some_and(|byte| byte & 0xc0 == 0x80) {
                end += 1;
            }
            String::from_utf8_lossy(&bytes[first.min(end)..end]).into_owned()
        } else {
            hex_dump(&bytes, offset)
        };
        Ok(Self::Page {
            offset,
            size,
            text,
            content,
        })
    }

    pub(crate) fn step(&self, next: bool) -> Option<(u64, bool)> {
        let Self::Page {
            offset, size, text, ..
        } = self
        else {
            return None;
        };
        if next && offset + PAGE < *size {
            Some((offset + PAGE, *text))
        } else if !next && *offset > 0 {
            Some((offset - PAGE, *text))
        } else {
            None
        }
    }

    pub(crate) fn range(offset: u64, size: u64) -> String {
        if size == 0 {
            "Empty file".into()
        } else {
            format!(
                "Bytes {}–{} of {}",
                offset + 1,
                (offset + PAGE).min(size),
                size
            )
        }
    }
}

fn read_at(file: &mut File, offset: u64, count: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(count).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn looks_like_text(bytes: &[u8]) -> bool {
    !bytes
        .iter()
        .any(|byte| matches!(byte, 0..=8 | 11 | 14..=31 | 127))
        && std::str::from_utf8(bytes)
            .err()
            .is_none_or(|error| error.error_len().is_none())
}

fn hex_dump(bytes: &[u8], offset: u64) -> String {
    let mut output = String::new();
    for (line, chunk) in bytes.chunks(16).enumerate() {
        let _ = write!(output, "{:08X}  ", offset + line as u64 * 16);
        for index in 0..16 {
            if let Some(byte) = chunk.get(index) {
                let _ = write!(output, "{byte:02X} ");
            } else {
                output.push_str("   ");
            }
        }
        output.push(' ');
        for &byte in chunk {
            output.push(if byte.is_ascii_graphic() || byte == b' ' {
                char::from(byte)
            } else {
                '.'
            });
        }
        output.push('\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_large_text_and_binary_in_bounded_pages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample");
        std::fs::write(&path, vec![b'x'; (2 * 1024 * 1024) + 1]).unwrap();
        assert!(Preview::open(&path).unwrap().is_none());
        std::fs::write(&path, vec![b'x'; EDIT_LIMIT as usize + 1]).unwrap();
        let preview = Preview::open(&path).unwrap().unwrap();
        assert_eq!(preview.step(true), Some((PAGE, true)));
        std::fs::write(&path, [0, 0xff, b'A']).unwrap();
        assert!(matches!(Preview::open(&path).unwrap(), Some(Preview::Page {
            text: false, content, ..
        }) if content.contains("00 FF 41") && content.contains("..A")));
    }

    #[test]
    fn text_pages_keep_multibyte_characters_at_boundaries() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sample.txt");
        let first = "a".repeat(PAGE as usize - 1);
        std::fs::write(&path, format!("{first}éz")).unwrap();
        assert!(
            matches!(Preview::page(&path, 0, true).unwrap(), Preview::Page {
            content, ..
        } if content.ends_with('é'))
        );
        assert!(
            matches!(Preview::page(&path, PAGE, true).unwrap(), Preview::Page {
            content, ..
        } if content == "z")
        );
    }

    #[test]
    fn recognizes_raster_images_by_content() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("logo");
        std::fs::write(&path, include_bytes!("../assets/kestrel.png")).unwrap();
        assert!(matches!(
            Preview::open(&path).unwrap(),
            Some(Preview::Image(..))
        ));
    }

    #[test]
    fn broken_svg_falls_back_to_text_and_broken_png_falls_back_to_hex() {
        let directory = tempfile::tempdir().unwrap();
        let svg = directory.path().join("broken.SVG");
        std::fs::write(&svg, "<svg><unfinished").unwrap();
        assert!(Preview::open(&svg).unwrap().is_none());
        assert!(Preview::svg(b"<svg><unfinished".to_vec()).is_err());

        let png = directory.path().join("broken");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
        assert!(matches!(
            Preview::open(&png).unwrap(),
            Some(Preview::Page { text: false, .. })
        ));
    }
}
