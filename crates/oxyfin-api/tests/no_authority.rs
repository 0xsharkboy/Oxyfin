//! Without any authority, nothing is trusted, and plain HTTP still works.

#[path = "tls/mod.rs"]
mod tls;

use tls::{get, serve};

#[tokio::test]
async fn without_any_authority_https_is_refused_and_http_works() {
    let trusted = oxyfin_api::set_trusted_authorities(Vec::new());
    assert_eq!((trusted.kept, trusted.skipped), (Vec::new(), 0));

    let refused = get(&serve(true)).await.expect_err("no authority");
    assert!(refused.is_connect(), "{refused:?}");
    assert_eq!(get(&serve(false)).await.unwrap(), 200);
}
