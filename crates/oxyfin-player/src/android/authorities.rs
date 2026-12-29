//! The certificate authorities the user of the device trusts.

use std::time::Instant;

use jni::errors::Result as JniResult;
use jni::objects::{JByteArray, JObject};
use jni::{Env, JValue, jni_sig, jni_str};

use super::{AndroidError, activity, text, with_activity};

/// Local references each certificate needs, released before the next one.
const REFERENCES: usize = 16;

/// The certificate authorities Android trusts, in DER: those of the system that the user did not
/// turn off, and those the user installed.
///
/// Only RSA and EC keys are kept: mpv cannot read the others, and a server behind one had better
/// fail at the sign-in than at the first video.
pub fn trusted_authorities() -> Result<Vec<Vec<u8>>, AndroidError> {
    let started = Instant::now();
    let found = with_activity(activity()?, |env, _| read(env))?;
    let (mut system, mut user) = (0, 0);
    let mut kept = Vec::with_capacity(found.len());
    for authority in found {
        if authority.alias.starts_with("user:") {
            user += 1;
        } else {
            system += 1;
        }
        if matches!(authority.algorithm.as_str(), "RSA" | "EC") {
            kept.push(authority.der);
        } else {
            log::warn!(
                "leaving out an authority with a key of type {}",
                authority.algorithm
            );
        }
    }
    log::info!(
        "{system} system and {user} user authorities read in {} ms",
        started.elapsed().as_millis()
    );
    Ok(kept)
}

struct Authority {
    alias: String,
    algorithm: String,
    der: Vec<u8>,
}

fn read(env: &mut Env<'_>) -> JniResult<Vec<Authority>> {
    let name = env.new_string("AndroidCAStore")?;
    let store = env
        .call_static_method(
            jni_str!("java/security/KeyStore"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    env.call_method(
        &store,
        jni_str!("load"),
        jni_sig!("(Ljava/security/KeyStore$LoadStoreParameter;)V"),
        &[JValue::Object(&JObject::null())],
    )?;
    let aliases = env
        .call_method(
            &store,
            jni_str!("aliases"),
            jni_sig!("()Ljava/util/Enumeration;"),
            &[],
        )?
        .l()?;
    let mut found = Vec::new();
    while env
        .call_method(&aliases, jni_str!("hasMoreElements"), jni_sig!("()Z"), &[])?
        .z()?
    {
        let next = env.with_local_frame(REFERENCES, |env| next_authority(env, &store, &aliases))?;
        found.extend(next);
    }
    Ok(found)
}

/// The next authority, or `None` when it left the store since its alias was listed.
fn next_authority(
    env: &mut Env<'_>,
    store: &JObject<'_>,
    aliases: &JObject<'_>,
) -> JniResult<Option<Authority>> {
    let alias = env
        .call_method(
            aliases,
            jni_str!("nextElement"),
            jni_sig!("()Ljava/lang/Object;"),
            &[],
        )?
        .l()?;
    let certificate = env
        .call_method(
            store,
            jni_str!("getCertificate"),
            jni_sig!("(Ljava/lang/String;)Ljava/security/cert/Certificate;"),
            &[JValue::Object(&alias)],
        )?
        .l()?;
    if certificate.is_null() {
        return Ok(None);
    }
    let key = env
        .call_method(
            &certificate,
            jni_str!("getPublicKey"),
            jni_sig!("()Ljava/security/PublicKey;"),
            &[],
        )?
        .l()?;
    let algorithm = env
        .call_method(
            &key,
            jni_str!("getAlgorithm"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let der = env
        .call_method(&certificate, jni_str!("getEncoded"), jni_sig!("()[B"), &[])?
        .l()?;
    let der = env.cast_local::<JByteArray>(der)?;
    Ok(Some(Authority {
        alias: text(env, alias)?,
        algorithm: text(env, algorithm)?,
        der: env.convert_byte_array(&der)?,
    }))
}
