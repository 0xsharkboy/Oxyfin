//! The parts of Seerr's JSON answers that are read.

use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct Status {
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicSettings {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub media_server_type: u32,
    #[serde(default)]
    pub partial_requests_enabled: bool,
    #[serde(default)]
    pub enable_special_episodes: bool,
    #[serde(default)]
    pub cache_images: bool,
}
