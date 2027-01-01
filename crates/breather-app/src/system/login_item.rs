use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Whether macOS opens the app at login, or will once the user approves it in
/// System Settings.
pub fn is_enabled() -> bool {
    // SAFETY: both calls only read the registration of this app.
    let status = unsafe { SMAppService::mainAppService().status() };
    status == SMAppServiceStatus::Enabled || status == SMAppServiceStatus::RequiresApproval
}

/// Works only for the app bundle, not for a bare binary.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if is_enabled() == enabled {
        return Ok(());
    }
    // SAFETY: the calls register or unregister this app and nothing else.
    let changed = unsafe {
        let service = SMAppService::mainAppService();
        if enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    changed.map_err(|error| error.localizedDescription().to_string())
}
