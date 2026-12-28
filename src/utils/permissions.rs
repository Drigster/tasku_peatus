//! The Android permissions the app asks for, and where the user changes them.

/// A permission the user can allow or refuse in Android's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Location,
    /// Only in builds that install their own updates.
    #[cfg(feature = "self-update")]
    InstallUpdates,
}

/// Whether a permission is allowed. Only Android reads permissions, so the
/// other platforms never make one, and only builds that install updates read
/// one that is just allowed or not.
#[cfg_attr(
    not(all(target_os = "android", feature = "self-update")),
    allow(dead_code)
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Location, to within a few metres.
    Precise,
    /// Location, only roughly.
    Approximate,
    Allowed,
    NotAllowed,
}

impl Permission {
    /// The permissions this build asks for. None outside Android.
    pub fn all() -> Vec<Self> {
        if !cfg!(target_os = "android") {
            return Vec::new();
        }
        vec![
            Self::Location,
            #[cfg(feature = "self-update")]
            Self::InstallUpdates,
        ]
    }

    /// Whether it is allowed, or `None` if Android can't say.
    pub fn status(self) -> Option<Status> {
        #[cfg(target_os = "android")]
        {
            use super::jni_utils;

            let status = match self {
                Self::Location => jni_utils::location_permission().map(location_status),
                #[cfg(feature = "self-update")]
                Self::InstallUpdates => jni_utils::can_install_updates().map(allowed_status),
            };
            status
                .inspect_err(|e| log::warn!("Could not read the {self:?} permission: {e}"))
                .ok()
        }
        #[cfg(not(target_os = "android"))]
        {
            None
        }
    }

    /// Opens the screen in Android's settings where the user changes it.
    pub fn open_settings(self) {
        #[cfg(target_os = "android")]
        {
            use super::jni_utils;

            let opened = match self {
                Self::Location => jni_utils::open_app_settings(),
                #[cfg(feature = "self-update")]
                Self::InstallUpdates => jni_utils::open_install_permission_settings(),
            };
            if let Err(e) = opened {
                log::error!("Could not open the settings for the {self:?} permission: {e}");
            }
        }
    }
}

/// The location permission from the level Android's helper reports: 2 for
/// precise, 1 for approximate, anything else for neither.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn location_status(level: i32) -> Status {
    match level {
        2 => Status::Precise,
        1 => Status::Approximate,
        _ => Status::NotAllowed,
    }
}

#[cfg_attr(
    not(all(target_os = "android", feature = "self-update")),
    allow(dead_code)
)]
fn allowed_status(allowed: bool) -> Status {
    if allowed {
        Status::Allowed
    } else {
        Status::NotAllowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_location_level() {
        assert_eq!(location_status(2), Status::Precise);
        assert_eq!(location_status(1), Status::Approximate);
        assert_eq!(location_status(0), Status::NotAllowed);
        assert_eq!(location_status(-1), Status::NotAllowed);
    }

    #[test]
    fn reads_whether_it_is_allowed() {
        assert_eq!(allowed_status(true), Status::Allowed);
        assert_eq!(allowed_status(false), Status::NotAllowed);
    }

    #[test]
    fn lists_no_permissions_outside_android() {
        assert!(Permission::all().is_empty());
    }
}
