//! Updates shared by the tests.

use std::time::Duration;

use oxyfin_api::ItemId;

use crate::watching::Watching;
use crate::{Title, Update};

pub(crate) fn loading() -> Update {
    Update::Loading {
        item: ItemId::from("0000000000000000000000000000000a"),
        title: Title {
            title: "The Pact".into(),
            series_name: Some("Les Veilleurs".into()),
            episode_label: Some("S02E05".into()),
            year: None,
        },
    }
}

pub(crate) fn ready() -> Update {
    Update::Ready {
        duration: Some(Duration::from_secs(2400)),
    }
}

pub(crate) fn playing() -> Watching {
    let mut watching = Watching::default();
    for update in [
        Update::Enabled(true),
        Update::Active(true),
        loading(),
        ready(),
    ] {
        watching.apply(&update);
    }
    watching
}
