//! What can be wrong with a file.

use std::fmt;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotAProgram,
    NoPeHeader,
    UnknownKind(u16),
    TooShort,
    /// A memory address that is in no section of the file.
    BadAddress(u32),
    TooManyImports,
    EndlessName,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::NotAProgram => write!(out, "not a program file (it does not start with MZ)"),
            Error::NoPeHeader => write!(out, "there is no PE header where the file says it is"),
            Error::UnknownKind(kind) => write!(out, "unknown kind of PE file: {kind:#x}"),
            Error::TooShort => write!(out, "the file ends too early"),
            Error::BadAddress(address) => {
                write!(out, "the address {address:#x} is outside of the file")
            }
            Error::TooManyImports => write!(out, "the import list is too long to be real"),
            Error::EndlessName => write!(out, "a name in the import list does not end"),
        }
    }
}

impl std::error::Error for Error {}
