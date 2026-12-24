//! A file of the certificate authorities the system trusts for TLS, for mpv to verify HTTPS
//! streams, where its libmpv cannot ask the system: macOS and Android.
//!
//! On Android, the app lists the authorities itself and [`write`] puts them in the file.
//!
//! The libmpv of the macOS package verifies with OpenSSL, which reads files and not the
//! Keychain. The bundle holds the roots the trust settings of the Keychain trust for TLS,
//! decided per certificate by the user, then the admin, then the system domain, followed by
//! `/etc/ssl/cert.pem` without the certificates those settings deny. OpenSSL cannot express
//! trust limited to an application or a host, partial distrust or revocation, so such
//! settings only count when they deny.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[cfg(target_os = "macos")]
const SYSTEM_BUNDLE: &str = "/etc/ssl/cert.pem";

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

#[cfg(any(target_os = "macos", test))]
const RESULT_TRUST_ROOT: i64 = 1;
#[cfg(any(target_os = "macos", test))]
const RESULT_TRUST_AS_ROOT: i64 = 2;
#[cfg(any(target_os = "macos", test))]
const RESULT_DENY: i64 = 3;

/// Exports the bundle to `path` the first time it is called in this process, and returns
/// whether `path` holds a bundle to give mpv. When the export fails, a bundle left there by an
/// earlier launch is removed, so that FFmpeg keeps its defaults.
#[cfg(target_os = "macos")]
pub fn prepare(path: &Path) -> bool {
    static EXPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EXPORTED.get_or_init(|| match export(path) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("cannot export the certificates the Keychain trusts: {error}");
            if let Err(error) = fs::remove_file(path)
                && error.kind() != io::ErrorKind::NotFound
            {
                log::warn!("cannot remove {}: {error}", path.display());
            }
            false
        }
    })
}

/// Exports the bundle to `path`, whatever is there.
#[cfg(target_os = "macos")]
pub fn export(path: &Path) -> io::Result<()> {
    let keychain = keychain::load()?;
    let system = fs::read_to_string(SYSTEM_BUNDLE).unwrap_or_else(|error| {
        log::warn!("cannot read {SYSTEM_BUNDLE}: {error}");
        String::new()
    });
    let bundle = merge(&keychain.trusted, &keychain.denied, &system);
    write_atomically(path, &bundle)?;
    log::info!(
        "{} certificates trusted by the Keychain, {} denied, exported to {}",
        keychain.trusted.len(),
        keychain.denied.len(),
        path.display()
    );
    Ok(())
}

/// What trust settings decide for a certificate.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trust {
    Root,
    Deny,
}

/// The `kSecTrustSettingsResult` of an entry.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy)]
enum Outcome {
    /// No result, which means trusting as a root.
    Missing,
    Value(i64),
    /// A result that is not a number fitting an `i64`.
    Malformed,
}

/// One entry of the trust settings of a certificate in one domain.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// Whether the entry is for the SSL policy or for no policy at all.
    tls: bool,
    /// Whether the entry only holds for an application, a host name or a key usage.
    limited: bool,
    result: Outcome,
}

#[cfg(any(target_os = "macos", test))]
fn malformed(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("malformed trust settings: {what}"),
    )
}

/// The decision of the trust settings of a certificate in one domain, if they make one for TLS.
/// `entries` is `None` when the settings came without their array, which fails like any
/// malformed entry.
#[cfg(any(target_os = "macos", test))]
fn decide(entries: Option<&[Entry]>) -> io::Result<Option<Trust>> {
    let entries = entries.ok_or_else(|| malformed("no settings array"))?;
    if entries
        .iter()
        .any(|entry| matches!(entry.result, Outcome::Malformed))
    {
        return Err(malformed("a result that is not a number"));
    }
    if entries.is_empty() {
        return Ok(Some(Trust::Root));
    }
    for entry in entries.iter().filter(|entry| entry.tls) {
        let result = match entry.result {
            Outcome::Value(result) => result,
            Outcome::Missing => RESULT_TRUST_ROOT,
            Outcome::Malformed => return Err(malformed("a result that is not a number")),
        };
        match result {
            RESULT_DENY => return Ok(Some(Trust::Deny)),
            RESULT_TRUST_ROOT | RESULT_TRUST_AS_ROOT if !entry.limited => {
                return Ok(Some(Trust::Root));
            }
            _ => {}
        }
    }
    Ok(None)
}

/// The decision for a certificate from its settings in the user, admin and system domains,
/// each `None` where the certificate has no settings. The first domain that decides wins; a
/// certificate of the system domain that nothing decides on is a system root, so trusted.
#[cfg(any(target_os = "macos", test))]
fn resolve([user, admin, system]: [Option<Option<Trust>>; 3]) -> Option<Trust> {
    user.flatten()
        .or(admin.flatten())
        .or_else(|| system.map(|decision| decision.unwrap_or(Trust::Root)))
}

/// Writes the certificates `ders` to `path`, one after the other. Without any, nothing is written.
pub fn write(path: &Path, ders: &[Vec<u8>]) -> io::Result<()> {
    write_atomically(path, &merge(ders, &[], ""))
}

fn write_atomically(path: &Path, contents: &str) -> io::Result<()> {
    if !contents.contains(BEGIN) {
        return Err(io::Error::other("the bundle holds no certificate"));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension(format!("{}.partial", std::process::id()));
    let written = fs::File::create(&partial).and_then(|mut file| {
        file.write_all(contents.as_bytes())?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&partial, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&partial);
            Err(error)
        }
    }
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
#[allow(unsafe_code)]
mod keychain {
    use std::collections::HashSet;
    use std::io;
    use std::ptr;

    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use std::ffi::c_void;

    use core_foundation_sys::array::{
        CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFArrayRef,
    };
    use core_foundation_sys::base::{CFGetTypeID, CFRelease, OSStatus};
    use core_foundation_sys::dictionary::{CFDictionaryGetTypeID, CFDictionaryRef};
    use core_foundation_sys::string::CFStringRef;
    use security_framework::certificate::SecCertificate;
    use security_framework_sys::base::{
        SecCertificateRef, SecPolicyRef, errSecItemNotFound, errSecNoTrustSettings, errSecSuccess,
    };
    use security_framework_sys::certificate::{SecCertificateGetTypeID, kSecPolicyAppleSSL};
    use security_framework_sys::policy::SecPolicyGetTypeID;
    use security_framework_sys::trust_settings::{
        SecTrustSettingsCopyCertificates, SecTrustSettingsCopyTrustSettings,
        SecTrustSettingsDomain, kSecTrustSettingsDomainAdmin, kSecTrustSettingsDomainSystem,
        kSecTrustSettingsDomainUser,
    };

    use super::{Entry, Outcome, Trust, malformed};

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecPolicyCopyProperties(policy: SecPolicyRef) -> CFDictionaryRef;
        static kSecPolicyOid: CFStringRef;
    }

    const SUCCESS: OSStatus = errSecSuccess;
    const NOT_FOUND: OSStatus = errSecItemNotFound;
    const NO_TRUST_SETTINGS: OSStatus = errSecNoTrustSettings;

    const DOMAINS: [SecTrustSettingsDomain; 3] = [
        kSecTrustSettingsDomainUser,
        kSecTrustSettingsDomainAdmin,
        kSecTrustSettingsDomainSystem,
    ];

    #[derive(Default)]
    pub(super) struct Keychain {
        pub(super) trusted: Vec<Vec<u8>>,
        pub(super) denied: Vec<Vec<u8>>,
    }

    /// The certificates the trust settings trust and deny for TLS. Fails when a domain or the
    /// settings of a certificate cannot be read, so that no partial view is exported.
    pub(super) fn load() -> io::Result<Keychain> {
        let mut seen = HashSet::new();
        let mut keychain = Keychain::default();
        for domain in DOMAINS {
            for certificate in certificates(domain)? {
                let der = certificate.to_der();
                if !seen.insert(der.clone()) {
                    continue;
                }
                let mut found = [None; 3];
                for (slot, domain) in found.iter_mut().zip(DOMAINS) {
                    *slot = settings(&certificate, domain)?;
                }
                match super::resolve(found) {
                    Some(Trust::Root) => keychain.trusted.push(der),
                    Some(Trust::Deny) => keychain.denied.push(der),
                    None => {}
                }
            }
        }
        keychain.trusted.sort();
        Ok(keychain)
    }

    fn failure(status: OSStatus, what: &str) -> io::Error {
        io::Error::other(format!("{what} (OSStatus {status})"))
    }

    /// The items of `array`, a CF array the caller owns and gives up here.
    fn take_items(array: CFArrayRef) -> io::Result<Vec<CFType>> {
        // SAFETY: `array` is a live CF array owned by the caller; each item is retained before
        // the array is released.
        unsafe {
            if CFGetTypeID(array.cast()) != CFArrayGetTypeID() {
                CFRelease(array.cast());
                return Err(malformed("an array that is not one"));
            }
            let items: Vec<*const c_void> = (0..CFArrayGetCount(array))
                .map(|index| CFArrayGetValueAtIndex(array, index))
                .collect();
            let items = if items.iter().any(|item| item.is_null()) {
                Err(malformed("a null item"))
            } else {
                Ok(items
                    .into_iter()
                    .map(|item| CFType::wrap_under_get_rule(item))
                    .collect())
            };
            CFRelease(array.cast());
            items
        }
    }

    fn certificates(domain: SecTrustSettingsDomain) -> io::Result<Vec<SecCertificate>> {
        let mut array: CFArrayRef = ptr::null();
        // SAFETY: `array` is a valid out pointer for the call.
        let status = unsafe { SecTrustSettingsCopyCertificates(domain, &mut array) };
        match status {
            NO_TRUST_SETTINGS => return Ok(Vec::new()),
            SUCCESS if !array.is_null() => {}
            status => {
                return Err(failure(
                    status,
                    &format!("cannot list the trust settings of domain {domain}"),
                ));
            }
        }
        // SAFETY: a plain type identifier query.
        let certificate_type = unsafe { SecCertificateGetTypeID() };
        take_items(array)?
            .into_iter()
            .map(|item| {
                if item.type_of() != certificate_type {
                    return Err(malformed("a listed item that is not a certificate"));
                }
                // SAFETY: the item was just checked to be a SecCertificate.
                Ok(unsafe {
                    SecCertificate::wrap_under_get_rule(item.as_CFTypeRef() as SecCertificateRef)
                })
            })
            .collect()
    }

    /// The decision of `domain` for `certificate`, `None` when it has no settings there.
    fn settings(
        certificate: &SecCertificate,
        domain: SecTrustSettingsDomain,
    ) -> io::Result<Option<Option<Trust>>> {
        let mut array: CFArrayRef = ptr::null();
        // SAFETY: the certificate is a live SecCertificate and `array` a valid out pointer.
        let status = unsafe {
            SecTrustSettingsCopyTrustSettings(certificate.as_concrete_TypeRef(), domain, &mut array)
        };
        match status {
            NOT_FOUND | NO_TRUST_SETTINGS => return Ok(None),
            SUCCESS => {}
            status => {
                return Err(failure(
                    status,
                    "cannot read the trust settings of a certificate",
                ));
            }
        }
        if array.is_null() {
            return super::decide(None).map(Some);
        }
        // SAFETY: a plain type identifier query.
        let dictionary_type = unsafe { CFDictionaryGetTypeID() };
        let entries = take_items(array)?
            .into_iter()
            .map(|item| {
                if item.type_of() != dictionary_type {
                    return Err(malformed("an entry that is not a dictionary"));
                }
                // SAFETY: the item was just checked to be a CFDictionary.
                let settings: CFDictionary = unsafe {
                    CFDictionary::wrap_under_get_rule(item.as_CFTypeRef() as CFDictionaryRef)
                };
                entry(&settings)
            })
            .collect::<io::Result<Vec<Entry>>>()?;
        super::decide(Some(&entries)).map(Some)
    }

    fn entry(settings: &CFDictionary) -> io::Result<Entry> {
        let tls = match value(settings, "kSecTrustSettingsPolicy") {
            None => true,
            Some(policy) => is_ssl(&policy)?,
        };
        let limited = [
            "kSecTrustSettingsApplication",
            "kSecTrustSettingsPolicyString",
            "kSecTrustSettingsKeyUsage",
        ]
        .into_iter()
        .any(|key| value(settings, key).is_some());
        let result = match value(settings, "kSecTrustSettingsResult") {
            None => Outcome::Missing,
            Some(result) => result
                .downcast::<CFNumber>()
                .and_then(|result| result.to_i64())
                .map_or(Outcome::Malformed, Outcome::Value),
        };
        Ok(Entry {
            tls,
            limited,
            result,
        })
    }

    fn value(dictionary: &CFDictionary, key: &'static str) -> Option<CFType> {
        let key = CFString::from_static_string(key);
        dictionary.find(key.as_CFTypeRef()).map(|value| {
            // SAFETY: the dictionary holds CF objects; this one is retained for as long as needed.
            unsafe { CFType::wrap_under_get_rule(*value) }
        })
    }

    fn is_ssl(policy: &CFType) -> io::Result<bool> {
        // SAFETY: a plain type identifier query.
        if policy.type_of() != unsafe { SecPolicyGetTypeID() } {
            return Err(malformed("a policy that is not a SecPolicy"));
        }
        // SAFETY: the value was just checked to be a SecPolicy; the call returns an owned
        // dictionary or null.
        let properties = unsafe { SecPolicyCopyProperties(policy.as_CFTypeRef() as SecPolicyRef) };
        if properties.is_null() {
            return Err(malformed("a policy without properties"));
        }
        // SAFETY: the dictionary was just returned under the create rule.
        let properties: CFDictionary = unsafe { CFDictionary::wrap_under_create_rule(properties) };
        // SAFETY: both constants are CFStrings the Security framework defines.
        let (oid_key, ssl) = unsafe {
            (
                CFString::wrap_under_get_rule(kSecPolicyOid),
                CFString::wrap_under_get_rule(kSecPolicyAppleSSL),
            )
        };
        let oid = properties
            .find(oid_key.as_CFTypeRef())
            .map(|oid| {
                // SAFETY: the dictionary holds CF objects; this one is retained for as long as needed.
                unsafe { CFType::wrap_under_get_rule(*oid) }
            })
            .and_then(|oid| oid.downcast::<CFString>())
            .ok_or_else(|| malformed("a policy without an identifier"))?;
        Ok(oid == ssl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pem(body: &str) -> String {
        format!("{BEGIN}\n{body}\n{END}\n")
    }

    fn entry(tls: bool, limited: bool, result: Option<i64>) -> Entry {
        Entry {
            tls,
            limited,
            result: result.map_or(Outcome::Missing, Outcome::Value),
        }
    }

    fn decision(entries: &[Entry]) -> Option<Trust> {
        decide(Some(entries)).unwrap()
    }

    #[test]
    fn empty_settings_trust_as_a_root() {
        assert_eq!(decision(&[]), Some(Trust::Root));
    }

    #[test]
    fn settings_for_other_policies_decide_nothing() {
        assert_eq!(
            decision(&[entry(false, false, Some(RESULT_TRUST_ROOT))]),
            None
        );
        assert_eq!(decision(&[entry(false, false, Some(RESULT_DENY))]), None);
    }

    #[test]
    fn the_first_tls_entry_that_decides_wins() {
        let entries = [
            entry(false, false, Some(RESULT_DENY)),
            entry(true, false, Some(4)),
            entry(true, false, None),
            entry(true, false, Some(RESULT_DENY)),
        ];
        assert_eq!(decision(&entries), Some(Trust::Root));
        let entries = [
            entry(true, false, Some(RESULT_DENY)),
            entry(true, false, None),
        ];
        assert_eq!(decision(&entries), Some(Trust::Deny));
        let entries = [entry(true, false, Some(RESULT_TRUST_AS_ROOT))];
        assert_eq!(decision(&entries), Some(Trust::Root));
        let entries = [entry(true, false, Some(4)), entry(true, false, Some(0))];
        assert_eq!(decision(&entries), None);
    }

    #[test]
    fn limited_trust_is_skipped_but_limited_distrust_counts() {
        assert_eq!(decision(&[entry(true, true, None)]), None);
        assert_eq!(
            decision(&[entry(true, true, Some(RESULT_TRUST_ROOT))]),
            None
        );
        assert_eq!(
            decision(&[entry(true, true, Some(RESULT_DENY))]),
            Some(Trust::Deny)
        );
    }

    #[test]
    fn a_missing_settings_array_fails() {
        assert!(decide(None).is_err());
    }

    #[test]
    fn a_malformed_result_fails_and_never_trusts() {
        let malformed = Entry {
            tls: true,
            limited: false,
            result: Outcome::Malformed,
        };
        assert!(decide(Some(&[malformed])).is_err());
        let other_policy = Entry {
            tls: false,
            ..malformed
        };
        assert!(decide(Some(&[entry(true, false, None), other_policy])).is_err());
    }

    #[test]
    fn only_a_missing_result_trusts_as_a_root() {
        assert_eq!(decision(&[entry(true, false, None)]), Some(Trust::Root));
        assert_eq!(decision(&[entry(true, false, Some(0))]), None);
        assert_eq!(decision(&[entry(true, false, Some(99))]), None);
    }

    #[test]
    fn trust_limited_to_a_key_usage_is_skipped_but_its_distrust_counts() {
        assert_eq!(
            decision(&[entry(true, true, Some(RESULT_TRUST_AS_ROOT))]),
            None
        );
        let entries = [
            entry(true, true, Some(RESULT_DENY)),
            entry(true, false, None),
        ];
        assert_eq!(decision(&entries), Some(Trust::Deny));
    }

    #[test]
    fn the_first_domain_that_decides_wins() {
        let deny = Some(Some(Trust::Deny));
        let root = Some(Some(Trust::Root));
        assert_eq!(resolve([deny, root, root]), Some(Trust::Deny));
        assert_eq!(resolve([Some(None), deny, root]), Some(Trust::Deny));
        assert_eq!(resolve([None, None, deny]), Some(Trust::Deny));
        assert_eq!(resolve([Some(None), root, None]), Some(Trust::Root));
    }

    #[test]
    fn only_system_certificates_are_trusted_without_a_decision() {
        assert_eq!(resolve([None, None, Some(None)]), Some(Trust::Root));
        assert_eq!(resolve([Some(None), Some(None), None]), None);
        assert_eq!(resolve([None, None, None]), None);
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

    #[test]
    fn written_certificates_read_back_the_same() {
        let dir = std::env::temp_dir().join(format!("oxyfin-ca-write-{}", std::process::id()));
        let path = dir.join("tls-ca.pem");
        assert!(write(&path, &[]).is_err());
        assert!(!path.exists());
        write(&path, &[b"foo".to_vec(), b"bar".to_vec()]).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert_eq!(pem_bodies(&written).collect::<Vec<_>>(), ["Zm9v", "YmFy"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bundle_without_certificates_is_not_written() {
        let dir = std::env::temp_dir().join(format!("oxyfin-ca-bundle-{}", std::process::id()));
        let path = dir.join("tls-ca.pem");
        assert!(write_atomically(&path, "").is_err());
        assert!(!path.exists());
        write_atomically(&path, &pem("Zm9v")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), pem("Zm9v"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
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
}
