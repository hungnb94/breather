use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const BUNDLE_NAME: &str = "Breather.app";
const EXECUTABLE: &str = "Breather";
const BUNDLE_ID: &str = "io.github.hungnb94.breather";
const URL_SCHEME: &str = "breather";
const MINIMUM_MACOS: &str = "26.0";

/// Builds the release binary and wraps it into `Breather.app` next to it.
pub fn release() -> Result<PathBuf, Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask has no parent directory")?;
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    run(Command::new(cargo)
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--package",
            "breather-app",
            "--target-dir",
        ])
        .arg(&target))?;
    let release = target.join("release");
    bundle(&release.join("breather"), &release)
}

pub fn bundle(binary: &Path, directory: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let app = directory.join(BUNDLE_NAME);
    if app.exists() {
        fs::remove_dir_all(&app)?;
    }
    let contents = app.join("Contents");
    let executables = contents.join("MacOS");
    fs::create_dir_all(&executables)?;
    fs::copy(binary, executables.join(EXECUTABLE))?;
    fs::write(contents.join("Info.plist"), info_plist())?;
    for (language, reason) in CALENDAR_REASONS {
        let folder = contents.join(format!("Resources/{language}.lproj"));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("InfoPlist.strings"), info_strings(reason))?;
    }
    run(Command::new("codesign")
        .args([OsStr::new("--force"), OsStr::new("--sign"), OsStr::new("-")])
        .arg(&app))?;
    Ok(app)
}

/// Why the calendars are read, as macOS shows it when it asks the user. The
/// first is the one of the development region.
const CALENDAR_REASONS: [(&str, &str); 3] = [
    (
        "en",
        "Breather reads your calendar events to time breaks around them. Nothing is changed or stored.",
    ),
    (
        "vi",
        "Breather đọc sự kiện trong lịch để sắp xếp giờ nghỉ theo đó. Không thay đổi hay lưu lại gì.",
    ),
    (
        "zh-Hans",
        "Breather 读取日历事件，以便据此安排休息。不会更改或保存任何内容。",
    ),
];

fn info_strings(calendar_reason: &str) -> String {
    format!("\"NSCalendarsFullAccessUsageDescription\" = \"{calendar_reason}\";\n")
}

fn info_plist() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let calendar_reason = CALENDAR_REASONS[0].1;
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>{EXECUTABLE}</string>
    <key>CFBundleIdentifier</key>
    <string>{BUNDLE_ID}</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>vi</string>
        <string>zh-Hans</string>
    </array>
    <key>CFBundleName</key>
    <string>Breather</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>{BUNDLE_ID}</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>{URL_SCHEME}</string>
            </array>
        </dict>
    </array>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>{MINIMUM_MACOS}</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSAppleEventsUsageDescription</key>
    <string>Breather runs the scripts you add to a break, which may control other apps.</string>
    <key>NSCalendarsFullAccessUsageDescription</key>
    <string>{calendar_reason}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#
    )
}

fn run(command: &mut Command) -> Result<(), Box<dyn Error>> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed: {status}").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_claims_its_url_scheme() {
        let claimed = "<key>CFBundleURLSchemes</key>\n            <array>\n                <string>breather</string>";

        assert!(info_plist().contains(claimed));
    }

    #[test]
    fn the_app_says_why_its_scripts_control_other_apps() {
        assert!(info_plist().contains("<key>NSAppleEventsUsageDescription</key>"));
    }

    #[test]
    fn the_app_says_why_it_reads_calendars_in_every_language() {
        let dir = tempfile::tempdir().unwrap();

        let app = bundle(&std::env::current_exe().unwrap(), dir.path()).unwrap();

        assert!(info_plist().contains("<key>NSCalendarsFullAccessUsageDescription</key>"));
        for language in ["en", "vi", "zh-Hans"] {
            let strings = app.join(format!(
                "Contents/Resources/{language}.lproj/InfoPlist.strings"
            ));
            let written = fs::read_to_string(&strings).unwrap();
            assert!(written.contains("NSCalendarsFullAccessUsageDescription"));
            run(Command::new("plutil").args(["-lint", "-s"]).arg(strings)).unwrap();
        }
    }

    #[test]
    fn the_bundle_is_complete_and_its_signature_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let binary = std::env::current_exe().unwrap();

        let app = bundle(&binary, dir.path()).unwrap();
        // A second run replaces the first one.
        bundle(&binary, dir.path()).unwrap();

        assert!(app.join("Contents/MacOS/Breather").is_file());
        run(Command::new("codesign")
            .args(["--verify", "--strict"])
            .arg(&app))
        .unwrap();
        run(Command::new("plutil")
            .args(["-lint", "-s"])
            .arg(app.join("Contents/Info.plist")))
        .unwrap();
    }
}
