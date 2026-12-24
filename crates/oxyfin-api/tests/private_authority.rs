//! The authorities given to the client are trusted, without the ones it cannot read.

#[path = "tls/mod.rs"]
mod tls;

use tls::{CA, get, serve};

#[tokio::test]
async fn a_private_authority_is_trusted_once_given_and_a_broken_one_is_skipped() {
    let url = serve(true);
    let refused = get(&url).await.expect_err("an unknown authority");
    assert!(refused.is_connect(), "{refused:?}");

    let trusted =
        oxyfin_api::set_trusted_authorities(vec![b"not a certificate".to_vec(), CA.to_vec()]);
    assert_eq!((trusted.kept, trusted.skipped), (vec![CA.to_vec()], 1));
    assert_eq!(get(&url).await.unwrap(), 200);
}
