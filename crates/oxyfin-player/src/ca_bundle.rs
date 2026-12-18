//! A file of the certificate authorities macOS trusts for TLS, for mpv to verify HTTPS streams.
//!
//! The libmpv of the macOS package verifies with OpenSSL, which reads files and not the
//! Keychain. The bundle holds the roots the Keychain trusts for TLS in its user, admin and
//! system trust settings, the first of them that decides winning as in macOS, followed by
//! `/etc/ssl/cert.pem` without the certificates those settings deny.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// How long an exported bundle serves before it is exported again.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[cfg(target_os = "macos")]
const SYSTEM_BUNDLE: &str = "/etc/ssl/cert.pem";

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// Exports the bundle to `path`, unless a bundle there is younger than [`MAX_AGE`].
///
/// The file is replaced in one step, so a reader sees the previous bundle or the new one.
#[cfg(target_os = "macos")]
pub fn refresh(path: &Path) -> io::Result<()> {
    if is_fresh(path, SystemTime::now()) {
        return Ok(());
    }
    let keychain = keychain::load()?;
    let system = fs::read_to_string(SYSTEM_BUNDLE).unwrap_or_else(|error| {
        log::warn!("cannot read {SYSTEM_BUNDLE}: {error}");
        String::new()
    });
    let bundle = merge(&keychain.trusted, &keychain.denied, &system);
    log::info!(
        "{} certificates trusted by the Keychain, {} denied, exported to {}",
        keychain.trusted.len(),
        keychain.denied.len(),
        path.display()
    );
    write_atomically(path, &bundle)
}

fn is_fresh(path: &Path, now: SystemTime) -> bool {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age < MAX_AGE)
}

fn write_atomically(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("partial");
    fs::write(&partial, contents)?;
    fs::rename(&partial, path)
}

/// The PEM file of `trusted`, then of the certificates of `system`, a PEM file, that are
/// neither in `denied` nor already written.
fn merge(trusted: &[Vec<u8>], denied: &[Vec<u8>], system: &str) -> String {
    let denied: HashSet<String> = denied.iter().map(|der| base64(der)).collect();
    let mut written = HashSet::new();
    let mut bundle = String::new();
    let bodies = trusted
        .iter()
        .map(|der| base64(der))
        .chain(pem_bodies(system).filter(|body| !denied.contains(body)));
    for body in bodies {
        if written.insert(body.clone()) {
            bundle.push_str(BEGIN);
            bundle.push('\n');
            for line in body.as_bytes().chunks(64) {
                bundle.push_str(&String::from_utf8_lossy(line));
                bundle.push('\n');
            }
            bundle.push_str(END);
            bundle.push('\n');
        }
    }
    bundle
}

/// The base64 body of each certificate of a PEM file, without line breaks.
fn pem_bodies(pem: &str) -> impl Iterator<Item = String> + '_ {
    let mut lines = pem.lines().map(str::trim);
    std::iter::from_fn(move || {
        lines.by_ref().find(|line| *line == BEGIN)?;
        let mut body = String::new();
        for line in lines.by_ref() {
            if line == END {
                return Some(body);
            }
            body.push_str(line);
        }
        None
    })
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
mod keychain {
    use std::collections::HashMap;
    use std::io;

    use security_framework::trust_settings::{Domain, TrustSettings, TrustSettingsForCertificate};

    pub(super) struct Keychain {
        pub(super) trusted: Vec<Vec<u8>>,
        pub(super) denied: Vec<Vec<u8>>,
    }

    pub(super) fn load() -> io::Result<Keychain> {
        let mut decided: HashMap<Vec<u8>, TrustSettingsForCertificate> = HashMap::new();
        let mut read_any = false;
        for domain in [Domain::User, Domain::Admin, Domain::System] {
            let settings = TrustSettings::new(domain);
            let certificates = match settings.iter() {
                Ok(certificates) => certificates,
                Err(error) => {
                    log::warn!("cannot read the {domain:?} trust settings: {error}");
                    continue;
                }
            };
            read_any = true;
            for certificate in certificates {
                // No setting for TLS means the certificate is trusted as a root.
                let trust = match settings.tls_trust_settings_for_certificate(&certificate) {
                    Ok(trust) => trust.unwrap_or(TrustSettingsForCertificate::TrustRoot),
                    Err(_) => continue,
                };
                decided.entry(certificate.to_der()).or_insert(trust);
            }
        }
        if !read_any {
            return Err(io::Error::other("no trust settings could be read"));
        }
        let mut keychain = Keychain {
            trusted: Vec::new(),
            denied: Vec::new(),
        };
        for (der, trust) in decided {
            match trust {
                TrustSettingsForCertificate::TrustRoot
                | TrustSettingsForCertificate::TrustAsRoot => {
                    keychain.trusted.push(der);
                }
                TrustSettingsForCertificate::Deny => keychain.denied.push(der),
                _ => {}
            }
        }
        keychain.trusted.sort();
        Ok(keychain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pem(body: &str) -> String {
        format!("{BEGIN}\n{body}\n{END}\n")
    }

    #[test]
    fn base64_pads_like_rfc_4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn trusted_certificates_come_first_then_the_system_ones() {
        let system = format!("# a comment\n{}\n{}", pem("Zm9v"), pem("YmFy"));
        let bundle = merge(&[b"baz".to_vec()], &[], &system);
        assert_eq!(
            bundle,
            format!("{}{}{}", pem("YmF6"), pem("Zm9v"), pem("YmFy"))
        );
    }

    #[test]
    fn denied_and_repeated_certificates_are_left_out() {
        let system = format!("{}{}{}", pem("Zm9v"), pem("YmFy"), pem("YmF6"));
        let bundle = merge(&[b"baz".to_vec()], &[b"foo".to_vec()], &system);
        assert_eq!(bundle, format!("{}{}", pem("YmF6"), pem("YmFy")));
    }

    #[test]
    fn system_bodies_are_joined_and_rewrapped_at_64_columns() {
        let long = "A".repeat(100);
        let system = format!("{BEGIN}\n{}\n  {}\n{END}\n", &long[..60], &long[60..]);
        let bundle = merge(&[], &[], &system);
        assert_eq!(
            bundle,
            format!("{BEGIN}\n{}\n{}\n{END}\n", &long[..64], &long[64..])
        );
    }

    #[test]
    fn an_unterminated_certificate_is_dropped() {
        let system = format!("{}{BEGIN}\nYmFy\n", pem("Zm9v"));
        assert_eq!(merge(&[], &[], &system), pem("Zm9v"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_keychain_trusts_the_system_roots() {
        let keychain = keychain::load().unwrap();
        assert!(
            keychain.trusted.len() > 50,
            "{} roots",
            keychain.trusted.len()
        );
    }

    #[test]
    fn a_bundle_is_fresh_for_a_day() {
        let dir = std::env::temp_dir().join(format!("oxyfin-ca-bundle-{}", std::process::id()));
        let path = dir.join("tls-ca.pem");
        assert!(!is_fresh(&path, SystemTime::now()));
        write_atomically(&path, "bundle").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "bundle");
        let now = SystemTime::now();
        assert!(is_fresh(&path, now));
        assert!(!is_fresh(&path, now + MAX_AGE));
        fs::remove_dir_all(&dir).unwrap();
    }
}
