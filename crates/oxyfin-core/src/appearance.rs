//! How the interface looks.

use serde::{Deserialize, Serialize};

/// Theme of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Light text on dark pages.
    #[default]
    Dark,
    /// Dark text on light pages.
    Light,
}

impl ThemeChoice {
    /// Every choice, in menu order.
    pub const ALL: [Self; 2] = [Self::Dark, Self::Light];
}
