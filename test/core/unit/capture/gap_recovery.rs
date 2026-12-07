use super::*;
#[test]
fn capture_ready_event_is_auto_reset_and_idle_wait_is_bounded() {
    let event = CaptureEvent::new().unwrap();
    assert!(!event.wait(0).unwrap());
    unsafe {
        windows::Win32::System::Threading::SetEvent(event.0).unwrap();
    }
    assert!(event.wait(20).unwrap());
    assert!(!event.wait(0).unwrap());
}
#[test]
fn short_gap_requires_consistent_clock_and_rejects_bad_timeline() {
    let previous = (0, 480, 1_000_000);
    assert_eq!(
        recoverable_gap(previous, 5760, 2_200_000, 48000, false).unwrap(),
        5280
    );
    assert_eq!(
        recoverable_gap(previous, 480, 1_100_000, 48000, false).unwrap(),
        0
    );
    assert!(recoverable_gap(previous, 5760, 1_100_000, 48000, false).is_err());
    assert!(recoverable_gap(previous, 5760, 2_200_000, 48000, true).is_err());
    assert!(recoverable_gap(previous, 0, 1_100_000, 48000, false).is_err());
    assert!(recoverable_gap(previous, 14400, 4_000_000, 48000, false).is_err());
}
#[test]
fn timestamp_regression_is_rejected_when_position_is_not_contiguous() {
    let previous = Some((0, 480, 2_000_000));
    let error = validate_packet_timestamp(previous, 960, 1_844_185, false, 0)
        .unwrap_err()
        .to_string();
    assert!(error.contains("previous_qpc_100ns=2000000"));
    assert!(error.contains("current_qpc_100ns=1844185"));
    assert_eq!(
        crate::failure::code_for(&error, "INTERNAL_ERROR"),
        "CAPTURE_TIMESTAMP_INVALID"
    );
    assert!(validate_packet_timestamp(previous, 0, 2_000_000, false, 0).is_err());
    assert!(validate_packet_timestamp(None, 0, 2_000_000, true, 0).is_err());
    assert_eq!(
        validate_packet_timestamp(previous, 480, 2_100_000, false, 0).unwrap(),
        None
    );
}
#[test]
fn contiguous_packet_accepts_engine_timestamp_reanchor() {
    // 2026-11-24 首次启动日志：位置 1766880+480 连续，时间戳回退 18 ms。
    // First-launch log, 2026-11-24: position contiguous, timestamp 18 ms earlier.
    let previous = Some((1_766_880, 480, 969_705_308));
    assert_eq!(
        validate_packet_timestamp(previous, 1_767_360, 969_525_111, false, 0).unwrap(),
        Some(180_197)
    );
    assert_eq!(
        validate_packet_timestamp(previous, 1_767_360, 969_705_308, false, 0).unwrap(),
        Some(0)
    );
    // 超过 250 ms 或带错误标志仍停止。 Over 250 ms or flagged still stops.
    assert!(validate_packet_timestamp(previous, 1_767_360, 966_000_000, false, 0).is_err());
    assert!(validate_packet_timestamp(previous, 1_767_360, 969_525_111, true, 0).is_err());
    // 2026-12-07 日志：不连续标志允许前跳 <= 250 ms（48 kHz 下 12000 帧），拒绝倒退或更大跳帧。
    // 2026-12-07 log: discontinuity mode accepts <= 250 ms forward gap (12000 frames at 48 kHz), rejects backward or larger jumps.
    let dec_prev = Some((892_320, 480, 700_398_587));
    assert_eq!(
        validate_packet_timestamp(dec_prev, 893_217, 699_830_142, false, 12_000).unwrap(),
        Some(568_445)
    );
    assert!(
        validate_packet_timestamp(dec_prev, 892_800 + 12_001, 699_830_142, false, 12_000).is_err()
    );
    assert!(validate_packet_timestamp(dec_prev, 892_799, 699_830_142, false, 12_000).is_err());
}
