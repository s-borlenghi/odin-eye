//! Says what a file is that is no Windows program, so that the user knows why it cannot be opened.
//! A blocked or failed download is often a web page with the name of a program.

/// The first bytes of common files, and what they mean.
const KINDS: &[(&[u8], &str)] = &[
    (b"PK\x03\x04", ARCHIVE),
    (b"7z\xBC\xAF\x27\x1C", ARCHIVE),
    (b"Rar!\x1A\x07", ARCHIVE),
    (b"\x1F\x8B", ARCHIVE),
    (b"MSCF", ARCHIVE),
    (
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
        "it is an installer package (.msi) or an old Office document",
    ),
    (b"\x7FELF", "it is a program for Linux"),
    (b"\xCF\xFA\xED\xFE", "it is a program for macOS"),
    (b"\xCE\xFA\xED\xFE", "it is a program for macOS"),
    (b"%PDF-", "it is a PDF document"),
    (b"\x89PNG", PICTURE),
    (b"\xFF\xD8\xFF", PICTURE),
    (b"GIF8", PICTURE),
];
const ARCHIVE: &str = "it is an archive; the program may be inside of it";
const PICTURE: &str = "it is a picture";
const WEB_PAGE: &str = "it is a web page; the download probably failed or was blocked";

/// How many bytes are looked at to find the start of a web page.
const START: usize = 512;

/// What the file is, if its first bytes are known.
pub fn recognize(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() {
        return Some("it is empty");
    }
    if is_web_page(bytes) {
        return Some(WEB_PAGE);
    }
    KINDS
        .iter()
        .find(|(start, _)| bytes.starts_with(start))
        .map(|(_, kind)| *kind)
}

fn is_web_page(bytes: &[u8]) -> bool {
    let start = bytes.get(..START).unwrap_or(bytes);
    let start = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(start);
    let start = start.trim_ascii_start().to_ascii_lowercase();
    start.starts_with(b"<!doctype html") || start.starts_with(b"<html")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_download_is_a_web_page() {
        assert_eq!(
            recognize(b"\r\n\r\n<!DOCTYPE html>\r\n<html>"),
            Some(WEB_PAGE)
        );
        assert_eq!(recognize(b"\xEF\xBB\xBF<HTML lang=en>"), Some(WEB_PAGE));
    }

    #[test]
    fn knows_common_files() {
        assert_eq!(recognize(b"PK\x03\x04rest"), Some(ARCHIVE));
        assert_eq!(
            recognize(b"\x7FELF\x02\x01"),
            Some("it is a program for Linux")
        );
        assert_eq!(recognize(b""), Some("it is empty"));
    }

    #[test]
    fn does_not_guess() {
        assert_eq!(recognize(b"Hello"), None);
        assert_eq!(recognize(b"PK"), None);
        assert_eq!(recognize(b"a text about <html>"), None);
    }
}
