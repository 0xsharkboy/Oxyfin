//! The certificate authorities every client trusts, where the system cannot be asked.

use std::sync::OnceLock;

use reqwest::Certificate;
use rustls::RootCertStore;
use rustls::pki_types::CertificateDer;

static AUTHORITIES: OnceLock<Vec<Certificate>> = OnceLock::new();

/// What [`set_trusted_authorities`] made of the certificates it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    /// The certificates clients trust, in DER.
    pub kept: Vec<Vec<u8>>,
    /// How many certificates cannot be used.
    pub skipped: usize,
}

/// Makes every client created from now on trust exactly the authorities of `ders`, in DER, in
/// place of those of the system. Without any, every HTTPS connection is refused. The first
/// call of the process counts, the next ones change nothing.
pub fn set_trusted_authorities(ders: Vec<Vec<u8>>) -> Trusted {
    let given = ders.len();
    // One certificate that rustls refuses would fail the whole client.
    let (kept, certificates): (Vec<_>, Vec<_>) = ders
        .into_iter()
        .filter_map(|der| {
            RootCertStore::empty()
                .add(CertificateDer::from(der.as_slice()))
                .ok()?;
            let certificate = Certificate::from_der(&der).ok()?;
            Some((der, certificate))
        })
        .unzip();
    let _ = AUTHORITIES.set(certificates);
    Trusted {
        skipped: given - kept.len(),
        kept,
    }
}

/// The authorities clients must trust, or `None` to ask the system.
pub(crate) fn trusted() -> Option<Vec<Certificate>> {
    let given = AUTHORITIES.get().cloned();
    // The system verifier of Android needs Java code that the app does not ship.
    if cfg!(target_os = "android") {
        return Some(given.unwrap_or_default());
    }
    given
}
