//! Verify the project's detached OpenPGP signatures with Windows CNG.
//! Only accept yt-dlp's v4 binary-document RSA/SHA-512 signature profile.
//! An upstream key or format change requires a reviewed Kitclip update.
use std::{
    fs::File,
    io::Read,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::Security::Cryptography::*;

// https://github.com/yt-dlp/yt-dlp/blob/master/public.key
// Fingerprint AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581
// Primary 4096-bit modulus and exponent in BCRYPT_RSAPUBLIC_BLOB format.
const PUBLIC: &[u8] = include_bytes!("yt-dlp-rsa.pub");
const BAD: &str = "Update signature or checksum invalid. Kept your current version.";

struct Hash(BCRYPT_HASH_HANDLE);
impl Drop for Hash {
    fn drop(&mut self) {
        unsafe {
            BCryptDestroyHash(self.0);
        }
    }
}
fn hash<const N: usize>(mut data: impl Read) -> Result<[u8; N], String> {
    let alg = match N {
        32 => BCRYPT_SHA256_ALG_HANDLE,
        64 => BCRYPT_SHA512_ALG_HANDLE,
        _ => return Err(BAD.into()),
    };
    let mut raw = null_mut();
    // CNG owns the hash object's backing storage. The pseudo-handles need no closing.
    unsafe {
        if BCryptCreateHash(alg, &mut raw, null_mut(), 0, null(), 0, 0) < 0 {
            return Err(BAD.into());
        }
        let h = Hash(raw);
        let mut buf = [0u8; 32768];
        loop {
            let n = data.read(&mut buf).map_err(|_| BAD)?;
            if n == 0 {
                break;
            }
            if BCryptHashData(h.0, buf.as_ptr(), n as u32, 0) < 0 {
                return Err(BAD.into());
            }
        }
        let mut out = [0u8; N];
        if BCryptFinishHash(h.0, out.as_mut_ptr(), N as u32, 0) < 0 {
            return Err(BAD.into());
        }
        Ok(out)
    }
}
pub(crate) fn digest(path: &Path) -> Result<String, String> {
    let bytes = hash::<32>(File::open(path).map_err(|_| BAD)?)?;
    Ok(bytes.iter().map(|x| format!("{x:02x}")).collect())
}
pub(super) fn windows_update(tag: &str, checksum: &str, signature: &[u8]) -> Result<(), String> {
    if signature.len() != 384 {
        return Err(BAD.into());
    }
    let message = format!("Kitclip Windows x64\n{tag}\n{checksum}\n");
    let digest = hash::<32>(message.as_bytes())?;
    verify_rsa(
        include_bytes!("kitclip-rsa.pub"),
        BCRYPT_SHA256_ALGORITHM,
        &digest,
        signature,
    )
}
fn verify_rsa(
    public: &[u8],
    algorithm: *const u16,
    digest: &[u8],
    signature: &[u8],
) -> Result<(), String> {
    let mut key = null_mut();
    let pad = BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: algorithm,
    };
    unsafe {
        if BCryptImportKeyPair(
            BCRYPT_RSA_ALG_HANDLE,
            null_mut(),
            BCRYPT_RSAPUBLIC_BLOB,
            &mut key,
            public.as_ptr(),
            public.len() as u32,
            0,
        ) < 0
        {
            return Err(BAD.into());
        }
        let result = BCryptVerifySignature(
            key,
            (&raw const pad).cast(),
            digest.as_ptr(),
            digest.len() as u32,
            signature.as_ptr(),
            signature.len() as u32,
            BCRYPT_PAD_PKCS1,
        );
        BCryptDestroyKey(key);
        if result < 0 {
            return Err(BAD.into());
        }
    }
    Ok(())
}
pub(super) fn expected(sums: &[u8], packet: &[u8]) -> Result<String, String> {
    // Old-format tag 2, two-byte packet length. Restrict subpackets to the
    // expected issuer fingerprint, creation time and unhashed issuer ID.
    if packet.len() < 55
        || !packet.starts_with(&[0x89])
        || u16::from_be_bytes([packet[1], packet[2]]) as usize + 3 != packet.len()
        || packet[3..12] != [4, 0, 1, 10, 0, 29, 22, 33, 4]
        || packet[32..34] != [5, 2]
        || packet[38..42] != [0, 10, 9, 16]
        || packet[42..50] != packet[24..32]
    {
        return Err(BAD.into());
    }
    let bits = u16::from_be_bytes([packet[52], packet[53]]) as usize;
    let mpi = &packet[54..];
    if !(1..=4096).contains(&bits)
        || mpi.len() != bits.div_ceil(8)
        || mpi.len() * 8 - mpi[0].leading_zeros() as usize != bits
    {
        return Err(BAD.into());
    }
    // RFC 9580 section 5.2.4. The signed fields are 6 header + 29 subpacket bytes.
    let signed = sums.chain(&packet[3..38]).chain(&[4, 255, 0, 0, 0, 35][..]);
    let digest = hash::<64>(signed)?;
    if digest[..2] != packet[50..52] {
        return Err(BAD.into());
    }
    let mut signature = [0u8; 512];
    signature[512 - mpi.len()..].copy_from_slice(mpi);
    verify_rsa(PUBLIC, BCRYPT_SHA512_ALGORITHM, &digest, &signature)?;
    let mut lines = std::str::from_utf8(sums)
        .map_err(|_| BAD)?
        .lines()
        .filter_map(|s| s.strip_suffix("  yt-dlp.exe"));
    let text = lines.next().ok_or(BAD)?;
    if lines.next().is_some() || text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD.into());
    }
    Ok(text.to_ascii_lowercase())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authentic_release_and_tamper_rejection() {
        let sums = include_bytes!("../../tests/signatures/SHA2-256SUMS");
        let sig = include_bytes!("../../tests/signatures/SHA2-256SUMS.sig");
        assert_eq!(
            expected(sums, sig).unwrap(),
            "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6"
        );
        let mut altered = *sums;
        altered[0] ^= 1;
        assert!(expected(&altered, sig).is_err());
        for i in [0, 1, 3, 6, 10, 15, 34, 48, 52, 55, 565] {
            let mut changed = *sig;
            changed[i] ^= 1;
            assert!(expected(sums, &changed).is_err());
        }
        assert!(expected(sums, &sig[..50]).is_err());
    }
}
