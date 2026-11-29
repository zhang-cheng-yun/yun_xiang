//! 偏好用例。

pub mod services;

pub use services::{
    DeletePreference, GetPreference, GetUserPreferencesForAgent, GrantPreference, ListGrants,
    ListPreferences, RevokePreference, SetPreference,
};
