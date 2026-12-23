//! Checks the OpenPGP signature that Jagex puts inside its AppImage.
//!
//! What is signed is the file's SHA-256, as lowercase hex text, taken with
//! the signature and key sections zeroed. The key in the file is ignored:
//! only Jagex's key below counts. Anything unexpected is a refusal.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::{BoxedUint, Pkcs1v15Sign, PublicKey};
use sha2::{Digest, Sha256};

/// "RuneScape Linux <noreply@jagex.com>", 2048-bit RSA, created 2015-10-13,
/// fingerprint AAC9 2643 09E4 D717 441D B952 7373 B12C E03B EB4B.
/// The body of its OpenPGP public key packet.
const JAGEX_KEY: &[u8] = include_bytes!("../../../assets/keys/runescape-linux.key");

const SIGNATURE_SECTION: &[u8] = b".sha256_sig";
const KEY_SECTION: &[u8] = b".sig_key";

/// How a SHA-256 is wrapped in an RSA signature (RFC 8017, section 9.2).
const SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

pub fn verify(file: &[u8]) -> Result<(), &'static str> {
    let (text, signature) = signed_text(file)?;
    verify_text(text.as_bytes(), signature)
}

/// The text that must be signed, and the signature section.
fn signed_text(file: &[u8]) -> Result<(String, &[u8]), &'static str> {
    let signature = section(file, SIGNATURE_SECTION).ok_or("no signature in the file")?;
    let key = section(file, KEY_SECTION).ok_or("no key section in the file")?;
    let (first, second) = if signature.start <= key.start {
        (signature.clone(), key)
    } else {
        (key, signature.clone())
    };
    let between = file
        .get(first.end..second.start)
        .ok_or("overlapping sections")?;

    let mut hash = Sha256::new();
    hash.update(&file[..first.start]);
    zeros(&mut hash, first.len());
    hash.update(between);
    zeros(&mut hash, second.len());
    hash.update(&file[second.end..]);
    Ok((crate::hex(&hash.finalize()), &file[signature]))
}

fn zeros(hash: &mut Sha256, mut count: usize) {
    let block = [0; 4096];
    while count > 0 {
        let n = count.min(block.len());
        hash.update(&block[..n]);
        count -= n;
    }
}

fn number<const N: usize>(data: &[u8], at: usize) -> Option<usize> {
    let bytes: [u8; N] = data.get(at..at.checked_add(N)?)?.try_into().ok()?;
    let value = bytes
        .iter()
        .rev()
        .fold(0u64, |n, b| (n << 8) | u64::from(*b));
    usize::try_from(value).ok()
}

/// Where a named section of a 64-bit little-endian ELF file is.
fn section(file: &[u8], name: &[u8]) -> Option<std::ops::Range<usize>> {
    if !file.starts_with(b"\x7fELF\x02\x01") {
        return None;
    }
    let table = number::<8>(file, 0x28)?;
    let entry_size = number::<2>(file, 0x3a)?;
    let count = number::<2>(file, 0x3c)?;
    let names_index = number::<2>(file, 0x3e)?;
    let entry = |i: usize| table.checked_add(i.checked_mul(entry_size)?);
    let range = |i: usize| {
        let start = number::<8>(file, entry(i)?.checked_add(24)?)?;
        let end = start.checked_add(number::<8>(file, entry(i)?.checked_add(32)?)?)?;
        (end <= file.len()).then_some(start..end)
    };
    let names = &file[range(names_index)?];
    (0..count).find_map(|i| {
        let found = names.get(number::<4>(file, entry(i)?)?..)?;
        let found = &found[..found.iter().position(|b| *b == 0)?];
        (found == name).then(|| range(i)).flatten()
    })
}

/// The base64 body of an ASCII-armored signature, padded with zero bytes.
fn dearmor(section: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(section).ok()?.trim_end_matches('\0');
    let body = text
        .trim()
        .strip_prefix("-----BEGIN PGP SIGNATURE-----")?
        .strip_suffix("-----END PGP SIGNATURE-----")?;
    let body: String = body
        .lines()
        .map(str::trim)
        // Leaves out headers such as "Version: 1" and the checksum line.
        .filter(|l| !l.contains(": ") && !l.starts_with('='))
        .collect();
    STANDARD.decode(body).ok()
}

/// Checks a version 4 RSA/SHA-256 OpenPGP signature (RFC 4880, section 5.2)
/// by Jagex's key over `text`, which must be a single line.
fn verify_text(text: &[u8], section: &[u8]) -> Result<(), &'static str> {
    let packet = dearmor(section).ok_or("unreadable signature")?;
    let (hashed, number) = split_signature(&packet).ok_or("unsupported signature")?;
    let mut hash = Sha256::new();
    hash.update(text);
    hash.update(hashed);
    hash.update([4, 0xff]);
    hash.update((hashed.len() as u32).to_be_bytes());
    // A leading zero byte is left out of the number.
    let mut padded = [0; 256];
    let start = padded
        .len()
        .checked_sub(number.len())
        .ok_or("unsupported signature")?;
    padded[start..].copy_from_slice(number);
    let scheme = Pkcs1v15Sign {
        hash_len: Some(32),
        prefix: SHA256_PREFIX.into(),
    };
    jagex_key()
        .ok_or("unusable key")?
        .verify(scheme, &hash.finalize(), &padded)
        .map_err(|_| "not signed with Jagex's key")
}

/// The part of the signature packet that is itself signed, and the RSA number.
fn split_signature(packet: &[u8]) -> Option<(&[u8], &[u8])> {
    // Old-style header with a two-byte length: tag 2 is a signature.
    let [0x89, a, b, body @ ..] = packet else {
        return None;
    };
    if body.len() != usize::from(u16::from_be_bytes([*a, *b])) {
        return None;
    }
    let u16_at = |at: usize| {
        let bytes = body.get(at..at + 2)?;
        Some(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    };
    // Version 4, over a file or over text (the same for one line), RSA, SHA-256.
    if !matches!(body, [4, 0 | 1, 1, 8, ..]) {
        return None;
    }
    let hashed_end = 6 + u16_at(4)?;
    // Not signed: hints, then the hash's first two bytes, then the length.
    let bits_at = hashed_end + 2 + u16_at(hashed_end)? + 2;
    let number = body.get(bits_at + 2..)?;
    (number.len() == u16_at(bits_at)?.div_ceil(8)).then(|| (&body[..hashed_end], number))
}

/// Reads the modulus and exponent from the key packet: a six-byte header,
/// then two numbers with their length in bits in front.
fn jagex_key() -> Option<PublicKey> {
    let modulus = JAGEX_KEY.get(8..8 + 256)?;
    let exponent = JAGEX_KEY.get(8 + 256 + 2..)?;
    PublicKey::new(
        BoxedUint::from_be_slice(modulus, 2048).ok()?,
        BoxedUint::from_be_slice(exponent, 64).ok()?,
    )
    .ok()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// From Jagex's own AppImage of 2026-12-11.
    const SIGNATURE: &[u8] =
        include_bytes!("../../../tests/fixtures/rs3-linux/signature-2026-12-11.asc");
    const SIGNED_TEXT: &str = "8b1ede662a38a4d2510b01aaa5dcd6687ab8ca90cce52963fb1eaede2d4960ef";

    #[test]
    fn jagexs_signature_is_accepted_only_for_its_own_text() {
        verify_text(SIGNED_TEXT.as_bytes(), SIGNATURE).unwrap();
        let mut padded = SIGNATURE.to_vec();
        padded.resize(1024, 0);
        verify_text(SIGNED_TEXT.as_bytes(), &padded).unwrap();

        let other = format!("0{}", &SIGNED_TEXT[1..]);
        let upper = SIGNED_TEXT.to_uppercase();
        for text in [other.as_str(), &upper, "", &format!("{SIGNED_TEXT}\n")] {
            assert!(verify_text(text.as_bytes(), SIGNATURE).is_err(), "{text}");
        }
    }

    #[test]
    fn any_changed_signature_byte_that_counts_is_refused() {
        let packet = dearmor(SIGNATURE).unwrap();
        let armored = |p: &[u8]| {
            format!(
                "-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----",
                STANDARD.encode(p)
            )
        };
        let text = SIGNED_TEXT.as_bytes();
        verify_text(text, armored(&packet).as_bytes()).unwrap();
        let hashed_end = 3 + split_signature(&packet).unwrap().0.len();
        for i in (0..hashed_end).chain(packet.len() - 256..packet.len()) {
            let mut changed = packet.clone();
            changed[i] ^= 1;
            let result = verify_text(text, armored(&changed).as_bytes());
            // Byte 4 says "text" or "file"; it is signed, so it counts too.
            assert!(result.is_err(), "byte {i}");
        }
        for end in 0..packet.len() {
            assert!(verify_text(text, armored(&packet[..end]).as_bytes()).is_err());
        }
    }

    #[test]
    fn junk_signatures_are_refused_without_a_crash() {
        for junk in [
            &b""[..],
            b"\0\0",
            b"\xff\xfe",
            b"-----BEGIN PGP SIGNATURE-----",
        ] {
            assert!(verify_text(b"x", junk).is_err());
        }
    }

    /// A minimal ELF file with the two sections; returns where each starts.
    fn elf(signature: &[u8]) -> (Vec<u8>, usize, usize) {
        let names = b"\0.names\0.sha256_sig\0.sig_key\0";
        let mut file = vec![0; 64];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let names_at = file.len();
        file.extend_from_slice(names);
        let sig_at = file.len();
        file.extend_from_slice(signature);
        file.resize(sig_at + 1024, 0);
        file.extend_from_slice(b"between");
        let key_at = file.len();
        file.resize(key_at + 5000, 7);
        file.extend_from_slice(b"game");
        let table = file.len();
        for (name, start, len) in [
            (1, names_at, names.len()),
            (8, sig_at, 1024),
            (20, key_at, 5000),
        ] {
            let mut entry = [0; 64];
            entry[..4].copy_from_slice(&(name as u32).to_le_bytes());
            entry[24..32].copy_from_slice(&(start as u64).to_le_bytes());
            entry[32..40].copy_from_slice(&(len as u64).to_le_bytes());
            file.extend_from_slice(&entry);
        }
        file[0x28..0x30].copy_from_slice(&(table as u64).to_le_bytes());
        file[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        file[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
        (file, sig_at, key_at)
    }

    #[test]
    fn sections_are_found_by_name() {
        let (file, sig_at, key_at) = elf(b"");
        assert_eq!(
            section(&file, SIGNATURE_SECTION),
            Some(sig_at..sig_at + 1024)
        );
        assert_eq!(section(&file, KEY_SECTION), Some(key_at..key_at + 5000));
        assert_eq!(section(&file, b".other"), None);
    }

    #[test]
    fn everything_but_the_two_sections_counts() {
        let (file, sig_at, key_at) = elf(SIGNATURE);
        let mut zeroed = file.clone();
        zeroed[sig_at..sig_at + 1024].fill(0);
        zeroed[key_at..key_at + 5000].fill(0);
        let expected = crate::hex(&Sha256::digest(&zeroed));
        assert_eq!(signed_text(&file).unwrap().0, expected);
        for (at, counts) in [
            (sig_at - 1, true),
            (sig_at + 1023, false),
            (sig_at + 1024, true),
            (key_at, false),
            (key_at + 5000, true),
        ] {
            let mut changed = file.clone();
            changed[at] ^= 1;
            let same = signed_text(&changed).is_ok_and(|(text, _)| text == expected);
            assert_eq!(same, !counts, "byte {at}");
        }
    }

    #[test]
    fn overlapping_sections_are_refused() {
        let (mut file, sig_at, _) = elf(SIGNATURE);
        let key_entry = file.len() - 64;
        file[key_entry + 24..key_entry + 32].copy_from_slice(&(sig_at as u64 + 8).to_le_bytes());
        assert_eq!(verify(&file), Err("overlapping sections"));
    }

    #[test]
    fn a_real_signature_on_another_file_is_refused() {
        let (file, ..) = elf(SIGNATURE);
        assert_eq!(verify(&file), Err("not signed with Jagex's key"));
    }

    #[test]
    fn broken_files_are_refused_without_a_crash() {
        let (file, ..) = elf(SIGNATURE);
        for end in (0..file.len()).step_by(13) {
            assert!(verify(&file[..end]).is_err());
        }
        // Every header byte turned into its extremes.
        for i in (0..64).chain(file.len() - 192..file.len()) {
            for value in [0, 0xff] {
                let mut changed = file.clone();
                changed[i] = value;
                assert!(verify(&changed).is_err());
            }
        }
    }
}
