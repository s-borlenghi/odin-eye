//! Who signed the file, as the file says it.
//!
//! This does not check the signature. Anyone can copy one from another file or invent a name, so
//! it is only a hint. Windows checks it under "Properties", "Digital Signatures".
//!
//! A signature holds certificates, one for each name, and says which of them signed. It is written
//! as parts inside of parts (ASN.1 DER): each has a tag, its size and its content.

use super::Header;
use super::bytes::{read_u16, read_u32};

// Distances from the start of the signature's entry, and the only kind that Windows uses.
const KIND: usize = 6;
const CONTENT: usize = 8;
const SIGNED_DATA: u16 = 2;

// Tags.
const NUMBER: u8 = 0x02;
const OBJECT_NAME: u8 = 0x06;
const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const FIRST_OPTION: u8 = 0xA0;
const WIDE_TEXT: u8 = 0x1E;

// The kinds of names in a certificate.
const COMMON_NAME: &[u8] = &[0x55, 4, 3];
const ORGANIZATION: &[u8] = &[0x55, 4, 10];

const LONGEST_NAME: usize = 200;

#[derive(Debug, PartialEq)]
pub struct Signature {
    /// Safe to print. `None` if the signature is damaged or written in an unusual way.
    pub signer: Option<String>,
}

/// `None` if the file has no signature. Many files of Windows have theirs in a separate catalog.
pub fn read_signature(bytes: &[u8], header: &Header) -> Option<Signature> {
    let directory = header.signature?;
    // Unlike all other directories, this one has a position in the file.
    let start = directory.address as usize;
    let signer = || {
        let size = read_u32(bytes, start)? as usize;
        if read_u16(bytes, start + KIND)? != SIGNED_DATA {
            return None;
        }
        read_signer(bytes.get(start + CONTENT..start.checked_add(size)?)?)
    };
    Some(Signature { signer: signer() })
}

/// The name in the certificate that the first signer points to. Each part is read at most twice.
fn read_signer(content: &[u8]) -> Option<String> {
    let mut outer = Parts(Parts(content).expect(SEQUENCE)?);
    outer.expect(OBJECT_NAME)?;
    let mut data = Parts(Parts(outer.expect(FIRST_OPTION)?).expect(SEQUENCE)?);
    data.expect(NUMBER)?;
    data.expect(SET)?;
    data.expect(SEQUENCE)?;
    let certificates = data.expect(FIRST_OPTION)?;
    let signers = data.find(|part| part.tag == SET)?;

    let mut signer = Parts(Parts(signers.content).expect(SEQUENCE)?);
    signer.expect(NUMBER)?;
    // A certificate is known by who made it and its number.
    let mut wanted = Parts(signer.expect(SEQUENCE)?);
    let wanted = (wanted.expect(SEQUENCE)?, wanted.expect(NUMBER)?);

    Parts(certificates)
        .filter_map(|certificate| read_certificate(certificate.content))
        .find(|certificate| (certificate.maker, certificate.number) == wanted)
        .and_then(|certificate| read_name(certificate.owner))
}

struct Certificate<'a> {
    maker: &'a [u8],
    number: &'a [u8],
    owner: &'a [u8],
}

fn read_certificate(content: &[u8]) -> Option<Certificate<'_>> {
    let mut parts = Parts(Parts(content).expect(SEQUENCE)?);
    // The version stands first, but may be missing.
    let number = parts.find(|part| part.tag == NUMBER)?.content;
    parts.expect(SEQUENCE)?; // how it is signed
    let maker = parts.expect(SEQUENCE)?;
    parts.expect(SEQUENCE)?; // from when until when
    Some(Certificate {
        maker,
        number,
        owner: parts.expect(SEQUENCE)?,
    })
}

fn read_name(owner: &[u8]) -> Option<String> {
    let find = |wanted: &[u8]| {
        Parts(owner).find_map(|set| {
            let mut pair = Parts(Parts(set.content).expect(SEQUENCE)?);
            let is_wanted = pair.expect(OBJECT_NAME)? == wanted;
            pair.next().filter(|_| is_wanted).map(|part| text(&part))
        })
    };
    find(COMMON_NAME).or_else(|| find(ORGANIZATION))
}

/// Letters of all languages stay. Everything else, such as commands for the terminal or signs that
/// turn the direction of a text, is written as `\u{1b}`.
fn text(part: &Part) -> String {
    let text = match part.tag {
        WIDE_TEXT => {
            let units = part.content.as_chunks::<2>().0.iter();
            let units =
                units.map(|unit| unit.iter().fold(0, |sum, &byte| sum << 8 | u16::from(byte)));
            String::from_utf16_lossy(&units.collect::<Vec<_>>())
        }
        _ => String::from_utf8_lossy(part.content).into_owned(),
    };
    let mut safe = String::new();
    for letter in text.chars().take(LONGEST_NAME) {
        if letter.is_alphanumeric() || (' '..='~').contains(&letter) {
            safe.push(letter);
        } else {
            safe.extend(letter.escape_unicode());
        }
    }
    safe
}

struct Part<'a> {
    tag: u8,
    content: &'a [u8],
}

/// Reads one part after the other. Ends at the first damaged one.
struct Parts<'a>(&'a [u8]);

impl<'a> Parts<'a> {
    /// The content of the next part, if it has this tag.
    fn expect(&mut self, tag: u8) -> Option<&'a [u8]> {
        self.next()
            .filter(|part| part.tag == tag)
            .map(|part| part.content)
    }
}

impl<'a> Iterator for Parts<'a> {
    type Item = Part<'a>;

    fn next(&mut self) -> Option<Part<'a>> {
        let (&tag, rest) = self.0.split_first()?;
        let (&first, rest) = rest.split_first()?;
        // Up to 127 this is the size. Above, it says how many bytes the size has.
        let (size, rest) = match first {
            0..=0x7F => (usize::from(first), rest),
            0x81..=0x84 => {
                let (size, rest) = rest.split_at_checked(usize::from(first & 0x7F))?;
                let size = size
                    .iter()
                    .fold(0, |sum, &byte| sum << 8 | usize::from(byte));
                (size, rest)
            }
            _ => return None,
        };
        let (content, rest) = rest.split_at_checked(size)?;
        self.0 = rest;
        Some(Part { tag, content })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::Kind;
    use crate::pe::bytes::testing::{put, small_file};

    fn part(tag: u8, contents: &[&[u8]]) -> Vec<u8> {
        let content = contents.concat();
        let size = content.len() as u16;
        let mut part = vec![tag, 0x82];
        part.extend(size.to_be_bytes());
        part.extend(content);
        part
    }

    fn name(kind: &[u8], tag: u8, text: &[u8]) -> Vec<u8> {
        let pair = part(
            SEQUENCE,
            &[&part(OBJECT_NAME, &[kind]), &part(tag, &[text])],
        );
        part(SEQUENCE, &[&part(SET, &[&pair])])
    }

    fn certificate(number: u8, owner: &[u8]) -> Vec<u8> {
        let empty = part(SEQUENCE, &[]);
        let inside = [
            &part(FIRST_OPTION, &[&part(NUMBER, &[&[2]])])[..],
            &part(NUMBER, &[&[number]]),
            &empty,
            &name(COMMON_NAME, 0x0C, b"Maker"),
            &empty,
            owner,
        ];
        part(SEQUENCE, &[&part(SEQUENCE, &inside)])
    }

    /// Two certificates; the second one, with the number 9, signed.
    fn signed_file(owner: &[u8]) -> Vec<u8> {
        let maker = name(COMMON_NAME, 0x0C, b"Maker");
        let wanted = part(SEQUENCE, &[&maker, &part(NUMBER, &[&[9]])]);
        let signer = part(SEQUENCE, &[&part(NUMBER, &[&[1]]), &wanted]);
        let other = certificate(8, &name(COMMON_NAME, 0x0C, b"Other"));
        let data = [
            &part(NUMBER, &[&[1]])[..],
            &part(SET, &[]),
            &part(SEQUENCE, &[]),
            &part(FIRST_OPTION, &[&other, &certificate(9, owner)]),
            &part(SET, &[&signer]),
        ];
        let data = part(FIRST_OPTION, &[&part(SEQUENCE, &data)]);
        let content = part(SEQUENCE, &[&part(OBJECT_NAME, &[&[1]]), &data]);

        let mut bytes = small_file(Kind::Bits64);
        let start = bytes.len() as u32;
        let size = (CONTENT + content.len()) as u32;
        put(&mut bytes, 0x58 + 112 + 4 * 8, &start.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend([0, 2, 2, 0]);
        bytes.extend(content);
        bytes
    }

    fn signature(bytes: &[u8]) -> Option<Signature> {
        read_signature(bytes, &Header::read(bytes).ok()?)
    }

    fn signer(owner: &[u8]) -> Option<String> {
        signature(&signed_file(owner)).unwrap().signer
    }

    #[test]
    fn finds_the_certificate_that_signed() {
        let owner = name(COMMON_NAME, 0x0C, b"Test Company");
        assert_eq!(signer(&owner).as_deref(), Some("Test Company"));
        let owner = name(ORGANIZATION, WIDE_TEXT, &[0, b'A', 0x4E, 0x2D]);
        assert_eq!(signer(&owner).as_deref(), Some("A中"));
    }

    #[test]
    fn a_file_without_signature_is_fine() {
        assert_eq!(signature(&small_file(Kind::Bits64)), None);
    }

    #[test]
    fn a_name_cannot_command_the_terminal_or_turn_around() {
        let owner = name(COMMON_NAME, 0x0C, "\x1b[2J\u{202e}é".as_bytes());
        assert_eq!(signer(&owner).as_deref(), Some("\\u{1b}[2J\\u{202e}é"));
    }

    #[test]
    fn damaged_signatures_never_crash() {
        let good = signed_file(&name(COMMON_NAME, 0x0C, b"Test"));
        for place in 0..good.len() {
            for value in [0x00, 0x01, 0x7F, 0x80, 0x84, 0xFF] {
                let mut bytes = good.clone();
                bytes[place] = value;
                let _ = signature(&bytes);
            }
            let _ = signature(&good[..place]);
        }
        let cut = signature(&good[..good.len() - 1]);
        assert_eq!(cut, Some(Signature { signer: None }));
    }
}
