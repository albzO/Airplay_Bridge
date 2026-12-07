use super::*;
use std::path::Path;

#[test]
fn autostart_command_includes_delay_argument_and_legacy_quotes_match() {
    let exe = Path::new(r"C:\Program Files\Airplay Bridge\airplay-bridge.exe");
    assert_eq!(
        legacy_command(exe),
        r#""C:\Program Files\Airplay Bridge\airplay-bridge.exe""#
    );
    assert_eq!(
        command_for(exe),
        r#""C:\Program Files\Airplay Bridge\airplay-bridge.exe" --autostart"#
    );
    assert!(!is_preview_executable(exe));
    assert!(is_preview_executable(Path::new(
        r"D:\build\airplay-bridge-gpui.exe"
    )));
}
