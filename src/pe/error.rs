//! What can be wrong with a file.

use std::fmt;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotAProgram,
    /// Not a program either, but its first bytes tell what it is.
    OtherFile(&'static str),
    NoPeHeader,
    UnknownKind(u16),
    TooShort,
    TooBig,
    /// A memory address that is in no section of the file.
    BadAddress(u32),
    ListTooLong,
    EndlessName,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::NotAProgram => write!(out, "not a program file (it does not start with MZ)"),
            Error::OtherFile(kind) => write!(out, "not a Windows program: {kind}"),
            Error::NoPeHeader => write!(out, "there is no PE header where the file says it is"),
            Error::UnknownKind(kind) => write!(out, "unknown kind of PE file: {kind:#x}"),
            Error::TooShort => write!(out, "the file ends too early"),
            Error::TooBig => write!(out, "the file is bigger than 4 GB"),
            Error::BadAddress(address) => {
                write!(out, "the address {address:#x} is outside of the file")
            }
            Error::ListTooLong => write!(out, "a list in the file is too long to be real"),
            Error::EndlessName => write!(out, "a name in the file does not end"),
        }
    }
}

impl std::error::Error for Error {}
