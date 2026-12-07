use super::*;

fn plan(
    timeline: &mut Timeline,
    frames: u64,
    position: u64,
    available: u32,
    ms: u64,
    now: Instant,
) -> Result<PacketPlan> {
    timeline.plan(
        frames,
        position,
        available,
        ms * 10_000,
        false,
        false,
        Duration::from_millis(ms),
        now,
    )
}

#[test]
fn idle_silence_has_delivery_margin_block_limit_and_target_cap() {
    let timeline = Timeline::new(48000, 1000, true, 0);
    assert_eq!(timeline.idle_target(Duration::from_millis(39)), 0);
    assert_eq!(
        timeline.idle_frames(0, Duration::from_secs(1), Duration::from_millis(39)),
        0
    );
    assert_eq!(
        timeline.idle_frames(0, Duration::from_secs(1), Duration::from_secs(1)),
        480
    );
    assert_eq!(
        timeline.idle_frames(950, Duration::from_secs(1), Duration::from_secs(1)),
        50
    );
    assert_eq!(
        Timeline::new(48000, 1000, false, 0).idle_frames(
            0,
            Duration::from_secs(1),
            Duration::from_secs(1)
        ),
        0
    );
}

#[test]
fn resume_trims_overlap_and_fills_only_uncovered_time() {
    let now = Instant::now();
    let mut timeline = Timeline::new(48000, u64::MAX, true, 0);
    timeline.mark_silence();
    let packet = plan(&mut timeline, 4800, 0, 960, 90, now).unwrap();
    assert_eq!(
        (
            packet.prefix_silence,
            packet.skip,
            packet.used,
            packet.repaired_gap
        ),
        (0, 480, 480, 0)
    );
    timeline.mark_silence();
    let packet = plan(&mut timeline, 5280, 960, 480, 120, now).unwrap();
    assert_eq!(
        (packet.prefix_silence, packet.skip, packet.used),
        (480, 0, 480)
    );
}

#[test]
fn fully_overlapped_packets_preserve_silence_alignment() {
    let now = Instant::now();
    let mut timeline = Timeline::new(48000, u64::MAX, true, 0);
    timeline.mark_silence();
    assert_eq!(plan(&mut timeline, 4800, 0, 480, 80, now).unwrap().used, 0);
    let packet = plan(&mut timeline, 4800, 480, 960, 90, now).unwrap();
    assert_eq!((packet.skip, packet.used), (480, 480));
    // 位置不连续时的时间戳回退仍停止；位置连续的引擎重新锚定可继续。
    // Regression with a position jump still stops; a contiguous engine re-anchor continues.
    assert!(plan(&mut timeline, 5280, 1920, 480, 89, now).is_err());
    let rebased = plan(&mut timeline, 5280, 1440, 480, 89, now).unwrap();
    assert_eq!((rebased.rebased_100ns, rebased.used), (Some(10_000), 480));
    timeline.mark_silence();
    assert!(
        timeline
            .plan(
                5280,
                1440,
                480,
                10_000_000,
                false,
                false,
                Duration::ZERO,
                now
            )
            .is_err()
    );
}

#[test]
fn gap_repair_count_expires_after_sixty_seconds() {
    let now = Instant::now();
    for expire in [false, true] {
        let mut timeline = Timeline::new(48000, u64::MAX, false, 0);
        plan(&mut timeline, 0, 0, 480, 0, now).unwrap();
        for index in 1..=5 {
            let packet = plan(
                &mut timeline,
                index * 960,
                index * 960,
                480,
                index * 20,
                now,
            )
            .unwrap();
            assert_eq!(packet.repaired_gap, 480);
        }
        let packet = plan(
            &mut timeline,
            5760,
            5760,
            480,
            120,
            now + Duration::from_secs(if expire { 61 } else { 60 }),
        );
        assert_eq!(packet.is_ok(), expire);
    }
}

#[test]
fn gap_duration_budget_and_final_target_are_enforced() {
    let now = Instant::now();
    let mut timeline = Timeline::new(48000, u64::MAX, false, 0);
    plan(&mut timeline, 0, 0, 480, 0, now).unwrap();
    plan(&mut timeline, 480, 12480, 480, 260, now).unwrap();
    plan(&mut timeline, 12960, 24960, 480, 520, now).unwrap();
    assert!(plan(&mut timeline, 25440, 25920, 480, 540, now).is_err());
    let mut timeline = Timeline::new(48000, 1000, false, 0);
    plan(&mut timeline, 0, 0, 480, 0, now).unwrap();
    let packet = plan(&mut timeline, 480, 1440, 480, 30, now).unwrap();
    assert_eq!((packet.prefix_silence, packet.used), (520, 0));
}

#[test]
fn contiguous_timestamp_reanchor_keeps_capturing_without_gap_repair() {
    let now = Instant::now();
    let mut timeline = Timeline::new(48000, u64::MAX, true, 0);
    plan(&mut timeline, 0, 0, 480, 100, now).unwrap();
    let rebased = plan(&mut timeline, 480, 480, 480, 92, now).unwrap();
    assert_eq!(rebased.rebased_100ns, Some(80_000));
    assert_eq!((rebased.used, rebased.repaired_gap), (480, 0));
    let next = plan(&mut timeline, 960, 960, 480, 102, now).unwrap();
    assert_eq!((next.rebased_100ns, next.used), (None, 480));
}

#[test]
fn loopback_discontinuity_reanchor_repairs_bounded_gap_and_enforces_limits() {
    let now = Instant::now();
    let mut timeline = Timeline::new(48000, u64::MAX, true, 0);
    // 2026-12-07 日志实测：892320+480 后出现 flags=DATA_DISCONTINUITY，位置跳到 893217（+417 帧），时间戳回退 56.84 ms。
    // Observed in 2026-12-07 log: after 892320+480, DATA_DISCONTINUITY jumped +417 frames and regressed QPC by 56.84 ms.
    timeline
        .plan(
            0,
            892_320,
            480,
            700_398_587,
            false,
            false,
            Duration::from_secs(18),
            now,
        )
        .unwrap();
    let rebased = timeline
        .plan(
            480,
            893_217,
            480,
            699_830_142,
            false,
            true,
            Duration::from_secs(18),
            now,
        )
        .unwrap();
    assert_eq!(rebased.rebased_100ns, Some(568_445));
    assert_eq!(
        (rebased.repaired_gap, rebased.prefix_silence, rebased.used),
        (417, 417, 480)
    );
    let next = timeline
        .plan(
            1377,
            893_697,
            480,
            699_930_142,
            false,
            false,
            Duration::from_secs(18),
            now,
        )
        .unwrap();
    assert_eq!(
        (next.rebased_100ns, next.repaired_gap, next.used),
        (None, 0, 480)
    );

    // 位置倒退、缺口超过 250 ms、回退超过 250 ms、带时间戳错误标志，或非 loopback 采集仍然停止。
    // Backward position, gap > 250 ms, regression > 250 ms, timestamp error flag, or non-loopback still stop.
    assert!(
        timeline
            .plan(
                1857,
                894_100,
                480,
                699_900_000,
                false,
                true,
                Duration::from_secs(19),
                now
            )
            .is_err()
    );
    assert!(
        timeline
            .plan(
                1857,
                894_177 + 12_001,
                480,
                699_900_000,
                false,
                true,
                Duration::from_secs(19),
                now
            )
            .is_err()
    );
    assert!(
        timeline
            .plan(
                1857,
                894_177 + 480,
                480,
                699_930_142 - 2_500_001,
                false,
                true,
                Duration::from_secs(19),
                now
            )
            .is_err()
    );
    assert!(
        timeline
            .plan(
                1857,
                894_177 + 480,
                480,
                699_900_000,
                true,
                true,
                Duration::from_secs(19),
                now
            )
            .is_err()
    );
    let mut mic = Timeline::new(48000, u64::MAX, false, 0);
    mic.plan(0, 0, 480, 2_000_000, false, false, Duration::ZERO, now)
        .unwrap();
    assert!(
        mic.plan(480, 960, 480, 1_900_000, false, true, Duration::ZERO, now)
            .is_err()
    );

    // 反复不连续重锚定仍受 60 秒内最多 5 次缺口修复限制。
    // Repeated discontinuity rebases still obey the 5-per-60s gap repair budget.
    let mut budgeted = Timeline::new(48000, u64::MAX, true, 0);
    budgeted
        .plan(0, 0, 480, 10_000_000, false, false, Duration::ZERO, now)
        .unwrap();
    let mut pos = 480u64;
    let mut delivered = 480u64;
    let mut qpc = 10_000_000u64;
    for _ in 0..5 {
        pos += 480;
        qpc -= 100_000;
        let step = budgeted
            .plan(
                delivered,
                pos,
                480,
                qpc,
                false,
                true,
                Duration::from_secs(1),
                now,
            )
            .unwrap();
        assert_eq!(step.repaired_gap, 480);
        pos += 480;
        delivered += 960;
    }
    assert!(
        budgeted
            .plan(
                delivered,
                pos + 480,
                480,
                qpc - 100_000,
                false,
                true,
                Duration::from_secs(1),
                now
            )
            .is_err()
    );
}
