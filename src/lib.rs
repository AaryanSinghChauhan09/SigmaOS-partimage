//! SigmaOS-partimage — partition/disk image backup and restore.
//!
//! Writes a self-describing image file: a fixed header (magic, source
//! size, MD5 digest of the payload) followed by the raw bytes. Restore
//! verifies the digest before writing, and `verify` re-checks an image
//! against a device without modifying it.

#![forbid(unsafe_code)]

use md5::Digest;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

/// Magic bytes identifying a SigmaOS partimage file, followed by a
/// format version nibble-packed into the last byte.
pub const MAGIC: &[u8; 8] = b"SIGPIMG\x01";

/// Bytes of header preceding the payload.
pub const HEADER_LEN: u64 = 40;

/// Metadata stored in an image file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    /// Total payload bytes (the source device/file size at save time).
    pub size: u64,
    /// MD5 digest of the payload, hex-encoded.
    pub md5: String,
}

#[derive(Debug)]
pub enum ImageError {
    Io(io::Error),
    /// File is too small to contain a header.
    TooSmall,
    /// Magic bytes do not match [`MAGIC`].
    BadMagic,
    /// Payload digest does not match the header.
    DigestMismatch {
        expected: String,
        actual: String,
    },
    /// Image is truncated: fewer payload bytes than the header declares.
    Truncated {
        expected: u64,
        actual: u64,
    },
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "i/o error: {e}"),
            Self::TooSmall => write!(f, "file too small for image header"),
            Self::BadMagic => write!(f, "not a SigmaOS partimage file"),
            Self::DigestMismatch { expected, actual } => {
                write!(f, "checksum mismatch: header {expected}, data {actual}")
            }
            Self::Truncated { expected, actual } => {
                write!(
                    f,
                    "truncated image: expected {expected} bytes, found {actual}"
                )
            }
        }
    }
}
impl std::error::Error for ImageError {}
impl From<io::Error> for ImageError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn hash_reader(hasher: &mut md5::Md5, mut reader: impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok(total)
}

fn write_header(w: &mut impl Write, size: u64, md5: &[u8; 16]) -> io::Result<()> {
    w.write_all(MAGIC)?;
    w.write_all(&size.to_le_bytes())?;
    w.write_all(md5)?;
    w.write_all(&[0u8; 8])?; // reserved
    Ok(())
}

fn read_header(r: &mut impl Read) -> Result<(u64, [u8; 16]), ImageError> {
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            ImageError::TooSmall
        } else {
            ImageError::Io(e)
        }
    })?;
    if &magic != MAGIC {
        return Err(ImageError::BadMagic);
    }
    let mut size_b = [0u8; 8];
    let mut md5_b = [0u8; 16];
    let mut reserved = [0u8; 8];
    r.read_exact(&mut size_b)?;
    r.read_exact(&mut md5_b)?;
    r.read_exact(&mut reserved)?;
    Ok((u64::from_le_bytes(size_b), md5_b))
}

/// Stream `src` into a partimage file at `dst`, recording size and MD5.
pub fn save_image(src: &Path, dst: &Path) -> Result<ImageInfo, ImageError> {
    let mut reader = BufReader::new(File::open(src)?);
    // First pass computes the digest while counting bytes.
    // Hash the source once into a temp spool is wasteful for large
    // devices; instead hash while copying is impossible (header precedes
    // payload). Two-pass over the source is the standard approach.
    let mut hasher = md5::Md5::new();
    let size = hash_reader(&mut hasher, &mut reader)?;
    let digest: [u8; 16] = hasher.finalize().into();
    drop(reader);

    // Second pass copies payload bytes after the header.
    let mut w = BufWriter::new(File::create(dst)?);
    write_header(&mut w, size, &digest)?;
    let mut reader = BufReader::new(File::open(src)?);
    io::copy(&mut reader, &mut w)?;
    w.flush()?;
    Ok(ImageInfo {
        size,
        md5: hex_bytes(&digest),
    })
}

/// Write the payload of `img` to `dst` after verifying its digest.
/// Returns the number of bytes written.
pub fn restore_image(img: &Path, dst: &Path) -> Result<u64, ImageError> {
    verify_payload(img)?;
    let mut r = BufReader::new(File::open(img)?);
    // read_header leaves the cursor at HEADER_LEN — payload start.
    let (size, _) = read_header(&mut r)?;
    let mut w = BufWriter::new(File::create(dst)?);
    let written = io::copy(&mut r.take(size), &mut w)?;
    w.flush()?;
    if written != size {
        return Err(ImageError::Truncated {
            expected: size,
            actual: written,
        });
    }
    Ok(written)
}

/// Re-hash the payload of `img` and compare with the header digest.
pub fn verify_image(img: &Path) -> Result<ImageInfo, ImageError> {
    verify_payload(img)?;
    let mut r = BufReader::new(File::open(img)?);
    let (size, md5_b) = read_header(&mut r)?;
    Ok(ImageInfo {
        size,
        md5: hex_bytes(&md5_b),
    })
}

/// Compare the payload digest of `img` with `device`'s current bytes —
/// `verify` against a live device, like `partimage verify`.
pub fn verify_against(img: &Path, device: &Path) -> Result<bool, ImageError> {
    let info = verify_image(img)?;
    let mut hasher = md5::Md5::new();
    let mut f = BufReader::new(File::open(device)?);
    let n = hash_reader(&mut hasher, &mut f)?;
    if n != info.size {
        return Ok(false);
    }
    let digest: [u8; 16] = hasher.finalize().into();
    Ok(hex_bytes(&digest) == info.md5)
}

fn verify_payload(img: &Path) -> Result<(), ImageError> {
    let mut r = BufReader::new(File::open(img)?);
    let (size, expected) = read_header(&mut r)?;
    let mut hasher = md5::Md5::new();
    let mut limited = r.take(size);
    let mut buf = [0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = limited.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    if total != size {
        return Err(ImageError::Truncated {
            expected: size,
            actual: total,
        });
    }
    let actual = hasher.finalize();
    if actual[..] != expected[..] {
        return Err(ImageError::DigestMismatch {
            expected: hex_bytes(&expected),
            actual: hex_bytes(&actual),
        });
    }
    Ok(())
}

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("partimage-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn save_restore_roundtrip_aaa() {
        // Arrange
        let dir = tmpdir("rt");
        let src = dir.join("src.bin");
        let img = dir.join("img.pimg");
        let dst = dir.join("dst.bin");
        std::fs::write(&src, b"partition data here").unwrap();
        // Act
        let info = save_image(&src, &img).unwrap();
        let written = restore_image(&img, &dst).unwrap();
        // Assert
        assert_eq!(info.size, 19);
        assert_eq!(written, 19);
        assert_eq!(std::fs::read(&dst).unwrap(), b"partition data here");
    }

    #[test]
    fn verify_image_ok_aaa() {
        // Arrange
        let dir = tmpdir("ver");
        let src = dir.join("src.bin");
        let img = dir.join("img.pimg");
        std::fs::write(&src, vec![7u8; 100]).unwrap();
        save_image(&src, &img).unwrap();
        // Act / Assert
        assert_eq!(verify_image(&img).unwrap().size, 100);
    }

    #[test]
    fn verify_against_device_aaa() {
        // Arrange
        let dir = tmpdir("vs");
        let src = dir.join("src.bin");
        let img = dir.join("img.pimg");
        std::fs::write(&src, b"same bytes").unwrap();
        save_image(&src, &img).unwrap();
        // Act / Assert
        assert!(verify_against(&img, &src).unwrap());
        std::fs::write(&src, b"DIFFERENT!!").unwrap();
        assert!(!verify_against(&img, &src).unwrap());
    }

    #[test]
    fn rejects_bad_magic_aaa() {
        // Arrange
        let dir = tmpdir("magic");
        let f = dir.join("notimg.bin");
        std::fs::write(&f, b"not an image at all, just text").unwrap();
        // Act / Assert
        assert!(matches!(verify_image(&f), Err(ImageError::BadMagic)));
    }

    #[test]
    fn detects_payload_tampering_aaa() {
        // Arrange — flip a payload byte after the header.
        let dir = tmpdir("tamper");
        let src = dir.join("src.bin");
        let img = dir.join("img.pimg");
        std::fs::write(&src, vec![0xAAu8; 64]).unwrap();
        save_image(&src, &img).unwrap();
        let mut bytes = std::fs::read(&img).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        std::fs::write(&img, &bytes).unwrap();
        // Act / Assert
        assert!(matches!(
            verify_image(&img),
            Err(ImageError::DigestMismatch { .. })
        ));
        assert!(matches!(
            restore_image(&img, &dir.join("out.bin")),
            Err(ImageError::DigestMismatch { .. })
        ));
    }

    #[test]
    fn detects_truncated_image_aaa() {
        // Arrange — header claims 100 bytes, file has fewer.
        let dir = tmpdir("trunc");
        let img = dir.join("img.pimg");
        let mut w = Vec::new();
        write_header(&mut w, 100, &[0u8; 16]).unwrap();
        w.extend_from_slice(&[1u8; 10]);
        std::fs::write(&img, &w).unwrap();
        // Act / Assert
        assert!(matches!(
            verify_image(&img),
            Err(ImageError::Truncated { .. }) | Err(ImageError::DigestMismatch { .. })
        ));
    }
}
