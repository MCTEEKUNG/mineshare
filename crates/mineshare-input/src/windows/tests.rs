use super::*;
use crate::{InputEvent, InputInject, KeyCode};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSOR_SUPPRESSED, CURSORINFO, GetCursorInfo, GetForegroundWindow, HC_ACTION,
    KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_KEYUP,
};

#[test]
fn hidden_terminal_cursor_needs_motion_without_a_click() {
    assert!(cursor_flags_need_motion_packet(0));
    assert!(cursor_flags_need_motion_packet(CURSOR_SUPPRESSED.0));
    assert!(!cursor_flags_need_motion_packet(CURSOR_SHOWING.0));
}

#[test]
fn pointer_visibility_notice_is_scoped_to_hidden_windows_terminal() {
    assert!(terminal_needs_pointer_notification(
        0,
        "CASCADIA_HOSTING_WINDOW_CLASS"
    ));
    assert!(!terminal_needs_pointer_notification(
        CURSOR_SHOWING.0,
        "CASCADIA_HOSTING_WINDOW_CLASS"
    ));
    assert!(!terminal_needs_pointer_notification(
        CURSOR_SUPPRESSED.0,
        "CASCADIA_HOSTING_WINDOW_CLASS"
    ));
    assert!(!terminal_needs_pointer_notification(
        0,
        "ConsoleWindowClass"
    ));
    assert!(!terminal_needs_pointer_notification(0, "Roblox"));
}

#[test]
#[ignore = "live Windows desktop: reopen OpenCode to hide cursor; moves cursor one pixel"]
fn live_peer_motion_restores_terminal_hidden_cursor() {
    let inject = EnigoInject::new().unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(180);
    loop {
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetCursorInfo(&mut ci) }.unwrap();
        if ci.flags.0 == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "precondition: terminal-hidden cursor not reproduced"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!game_foreground(), "test requires a non-game foreground");
    let foreground = unsafe { GetForegroundWindow() };
    inject.mouse_move_rel(1, 0).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let mut ci = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetCursorInfo(&mut ci) }.unwrap();
    assert_ne!(
        ci.flags.0 & CURSOR_SHOWING.0,
        0,
        "peer movement left terminal cursor hidden"
    );
    use windows::Win32::UI::WindowsAndMessaging::{
        IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW,
    };
    for resize in [IDC_SIZEWE, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZENESW] {
        assert_ne!(
            ci.hCursor,
            unsafe { LoadCursorW(None, resize) }.unwrap(),
            "recovery left a resize cursor; reproduce over terminal content"
        );
    }
    assert_eq!(
        unsafe { GetForegroundWindow() },
        foreground,
        "motion stole foreground"
    );
}

#[test]
#[ignore = "live Windows desktop: touch the screen first; moves cursor one pixel"]
fn live_peer_motion_restores_touch_suppressed_cursor() {
    let inject = EnigoInject::new().unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(90);
    loop {
        let mut ci = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetCursorInfo(&mut ci) }.unwrap();
        if ci.flags.0 & CURSOR_SUPPRESSED.0 != 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "precondition: touch suppression was not reproduced"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    inject.mouse_move_rel(1, 0).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let mut ci = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetCursorInfo(&mut ci) }.unwrap();
    assert_ne!(
        ci.flags.0 & CURSOR_SHOWING.0,
        0,
        "peer movement left cursor invisible: flags={}",
        ci.flags.0
    );
}

#[test]
#[ignore = "isolated end-to-end lock state probe; briefly displays native target feedback"]
fn focused_lock_routes_to_target_and_disconnect_releases() {
    use crate::RemoteEvent;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    crate::set_remote_event_sender(tx);
    crate::publish_local_control(false, || CURSOR_MODE.store(MODE_REMOTE, Ordering::Release));
    let RemoteEvent::Entered { epoch } = rx.try_recv().unwrap() else {
        panic!("missing handoff");
    };
    MOD_CTRL.store(true, Ordering::Relaxed);
    MOD_ALT.store(true, Ordering::Relaxed);
    let key = KBDLLHOOKSTRUCT {
        scanCode: SCAN_HOTKEY_LOCK,
        ..Default::default()
    };
    let press_lock = || unsafe {
        let ptr = LPARAM(&key as *const KBDLLHOOKSTRUCT as isize);
        assert_eq!(
            low_kb_hook(HC_ACTION as i32, WPARAM(WM_KEYDOWN as usize), ptr),
            LRESULT(1)
        );
        // Auto-repeat must not toggle twice or leak L to the foreground app.
        assert_eq!(
            low_kb_hook(HC_ACTION as i32, WPARAM(WM_KEYDOWN as usize), ptr),
            LRESULT(1)
        );
        assert_eq!(
            low_kb_hook(HC_ACTION as i32, WPARAM(WM_KEYUP as usize), ptr),
            LRESULT(1)
        );
    };
    press_lock();
    let RemoteEvent::InputLockRequest(request) = rx.try_recv().unwrap() else {
        panic!("hotkey did not address peer");
    };
    assert_eq!(request.epoch, epoch);
    assert!(crate::remote_input_locked());
    assert!(
        !crate::is_input_locked(),
        "source desktop must not lock or show feedback"
    );
    crate::set_keyboard_target(crate::KeyboardTarget::ForceLocal);
    assert!(
        crate::should_forward_keys(true),
        "lock pins keyboard to the actual target"
    );
    VIRT_X.store(0, Ordering::Relaxed);
    assert!(
        !track_raw_remote_motion(-10000, 0),
        "locked pointer escaped the peer"
    );
    assert!(VIRT_X.load(Ordering::Relaxed) >= 0);
    press_lock();
    assert!(matches!(rx.try_recv().unwrap(), RemoteEvent::InputLockRequest(r) if !r.locked));
    assert!(!crate::remote_input_locked());

    // Target half: replay the captured request on a receiving desktop.
    CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
    crate::set_peer_in_remote(true);
    crate::note_peer_control(epoch);
    let reply = crate::receive_lock_request(request);
    assert!(reply.locked);
    assert!(crate::is_input_locked());
    crate::set_keyboard_target(crate::KeyboardTarget::ForcePeer);
    assert!(!crate::should_forward_keys(false));
    assert!(
        !crate::reclaim_from_peer_hardware(),
        "local touch must not kick the locked source out"
    );
    let old = crate::receive_lock_request(crate::LockRequest {
        epoch: epoch + 1,
        ..request
    });
    assert!(!old.locked);
    assert!(
        crate::is_input_locked(),
        "stale request changed the current lock"
    );
    crate::clear_remote_event_sender();
    assert!(!crate::is_input_locked());
    assert!(!crate::remote_input_locked());
    assert!(!crate::should_forward_keys(false));
    assert!(
        !crate::route_keystroke(37, true, false),
        "offline K must stay local"
    );
    crate::set_peer_in_remote(false);
}

#[test]
fn touchpad_capture_worker_is_isolated_from_hook_dispatch() {
    let hook_thread_id = thread::current().id();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);

    launch_touchpad_capture_worker(move || {
        tx.send((
            thread::current().id(),
            thread::current().name().map(str::to_owned),
        ))
        .expect("report touchpad worker identity");
    })
    .expect("launch touchpad capture worker");

    let (capture_thread_id, capture_thread_name) = rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("touchpad worker should start");
    assert_ne!(
        capture_thread_id, hook_thread_id,
        "touchpad window traffic must not share the low-level keyboard hook thread"
    );
    assert_eq!(capture_thread_name.as_deref(), Some("win-touchpad-capture"));
}

#[test]
fn keyboard_and_mouse_hooks_use_isolated_dispatch_threads() {
    let test_thread_id = thread::current().id();
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let mouse_tx = tx.clone();

    launch_isolated_hook_workers(
        move || {
            mouse_tx
                .send((
                    "mouse",
                    thread::current().id(),
                    thread::current().name().map(str::to_owned),
                ))
                .expect("report mouse hook worker identity");
        },
        move || {
            tx.send((
                "keyboard",
                thread::current().id(),
                thread::current().name().map(str::to_owned),
            ))
            .expect("report keyboard hook worker identity");
        },
    )
    .expect("launch isolated hook workers");

    let first = rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("first hook worker should start");
    let second = rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("second hook worker should start");
    assert_ne!(first.1, test_thread_id);
    assert_ne!(second.1, test_thread_id);
    assert_ne!(
        first.1, second.1,
        "mouse traffic must not share the low-level keyboard hook thread"
    );

    let workers = [first, second]
        .into_iter()
        .map(|(role, _, name)| (role, name))
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(
        workers["mouse"].as_deref(),
        Some("win-mouse-hook"),
        "mouse hook worker should be identifiable in diagnostics"
    );
    assert_eq!(
        workers["keyboard"].as_deref(),
        Some("win-keyboard-hook"),
        "keyboard hook worker should be identifiable in diagnostics"
    );
}

#[test]
fn passive_handoff_preserves_foreground_and_focus_assist_is_opt_in() {
    let handoff = FocusHandoff::new();
    handoff.arm(false);
    assert!(!handoff.try_begin_key());
    handoff.arm(true);
    assert!(handoff.try_begin_key());
    handoff.finish_key(false);
    assert!(handoff.try_begin_key());
    handoff.finish_key(true);
    assert!(!handoff.try_begin_key());
}

#[test]
fn real_click_cancels_pending_keyboard_focus_assist() {
    let handoff = FocusHandoff::new();
    handoff.arm(true);
    handoff.arm(false);
    assert!(!handoff.try_begin_key());
}

#[test]
fn focus_handoff_waits_until_cursor_leaves_warped_edge() {
    let screen = (0, 0, 1919, 1079);
    assert!(!focus_point_is_safe((0, 539), screen));
    assert!(!focus_point_is_safe((7, 539), screen));
    assert!(focus_point_is_safe((8, 539), screen));
    assert!(!focus_point_is_safe((1919, 539), screen));
    assert!(focus_point_is_safe((1911, 539), screen));
    assert!(!focus_point_is_safe((960, 0), screen));
    assert!(focus_point_is_safe((960, 8), screen));
}

#[test]
fn raw_input_edge_detection_preserves_every_layout_direction() {
    let desktop = (0, 0, 99, 99);
    assert!(crossed_peer_edge(
        super::super::PeerSide::Right,
        desktop,
        (98, 50),
        (99, 50),
    ));
    assert!(crossed_peer_edge(
        super::super::PeerSide::Left,
        desktop,
        (1, 50),
        (0, 50),
    ));
    assert!(crossed_peer_edge(
        super::super::PeerSide::Top,
        desktop,
        (50, 1),
        (50, 0),
    ));
    assert!(crossed_peer_edge(
        super::super::PeerSide::Bottom,
        desktop,
        (50, 98),
        (50, 99),
    ));
    assert!(!crossed_peer_edge(
        super::super::PeerSide::Right,
        desktop,
        (50, 50),
        (51, 50),
    ));
}

#[test]
fn direct_key_specs_preserve_meta_and_numpad_identity() {
    assert_eq!(
        key_injection_spec(KeyCode(125)),
        Some(KeyInjectionSpec {
            scan: 0x5B,
            extended: true,
        }),
        "left Win must be injected as an extended scan code"
    );
    assert_eq!(
        key_injection_spec(KeyCode(96)),
        Some(KeyInjectionSpec {
            scan: 0x1C,
            extended: true,
        }),
        "keypad Enter must not collapse into the main Enter key"
    );
    assert_eq!(
        key_injection_spec(KeyCode(79)),
        Some(KeyInjectionSpec {
            scan: 0x4F,
            extended: false,
        }),
        "keypad 1 must remain the non-extended keypad key"
    );
    assert_eq!(
        captured_keycode(0x1C, 0x0D, true),
        96,
        "capturing keypad Enter must retain its E0 identity"
    );
}

#[test]
fn snipping_shortcut_preserves_win_shift_s_identity() {
    assert_eq!(captured_keycode(0x5B, 0x5B, true), 125);
    assert_eq!(captured_keycode(0x2A, 0xA0, false), 42);
    assert_eq!(captured_keycode(0x1F, 0x53, false), 31);
    assert_eq!(
        key_injection_spec(KeyCode(125)),
        Some(KeyInjectionSpec {
            scan: 0x5B,
            extended: true,
        })
    );
    assert_eq!(
        key_injection_spec(KeyCode(42)),
        Some(KeyInjectionSpec {
            scan: 0x2A,
            extended: false,
        })
    );
    assert_eq!(
        key_injection_spec(KeyCode(31)),
        Some(KeyInjectionSpec {
            scan: 0x1F,
            extended: false,
        })
    );
}

#[test]
fn forwarded_modifier_release_clears_latch_after_cursor_returns_local() {
    assert!(should_sync_forwarded_key_latch(true, true));
    assert!(
        should_sync_forwarded_key_latch(false, false),
        "a routed Shift-up must clear the remote-down latch even after cursor handback"
    );
}

#[test]
fn injected_shift_release_requires_a_mineshare_owned_down() {
    let mut held = std::collections::HashSet::new();
    for code in [42, 54] {
        let shift = HeldKey::Key(code);
        assert!(should_inject_owned_edge(&held, shift, true));
        assert!(
            !should_inject_owned_edge(&held, shift, false),
            "unowned Shift-up code {code} could disturb the physical keyboard"
        );
        held.insert(shift);
        assert!(should_inject_owned_edge(&held, shift, false));
        held.remove(&shift);
    }
}

#[test]
fn touchpad_motion_is_only_ignored_while_the_peer_drives_a_game() {
    // Precision Touchpad motion has a NULL device handle too.
    assert!(!should_ignore_synthetic_raw_mouse(true, false, false));
    assert!(!should_ignore_synthetic_raw_mouse(true, false, true));
    assert!(!should_ignore_synthetic_raw_mouse(true, true, false));
    assert!(should_ignore_synthetic_raw_mouse(true, true, true));
    assert!(!should_ignore_synthetic_raw_mouse(false, true, true));
}

#[test]
fn failed_shift_cleanup_retains_ownership_for_retry() {
    let shift = HeldKey::Key(42);
    let mut held = std::collections::HashSet::new();

    record_owned_release_result(&mut held, shift, false);
    assert!(
        held.contains(&shift),
        "a failed cleanup must let the next heartbeat retry Shift-up"
    );

    held.clear();
    record_owned_release_result(&mut held, shift, true);
    assert!(
        held.is_empty(),
        "successful cleanup must not restore ownership"
    );
}

#[test]
fn anchor_cursor_only_when_game_foreground() {
    // Skip the edge warp only when a cursor-locked game owns the cursor.
    // The game-drive path no longer relies on this, so a peer-driven
    // session that is NOT a foreground game still warps (desktop crossing
    // needs the warp for its exit hysteresis).
    assert!(should_anchor_cursor(true, false)); // game foreground
    assert!(!should_anchor_cursor(false, true)); // peer driving, not game → warp
    assert!(should_anchor_cursor(true, true));
    assert!(!should_anchor_cursor(false, false)); // desktop crossing → warp
}

#[test]
fn take_control_skips_warp_when_game_foreground() {
    let bounds = (0, 0, 2880, 1800);
    // Normal desktop crossing from the right → warp to the right edge,
    // mid-height, so the peer's virt_x model matches reality.
    assert_eq!(
        take_control_action(false, crate::PeerSide::Right, bounds, (700, 700)),
        TakeControlAction::Warp(2880, 900),
    );
    // A cursor-locked / anti-cheat game owns the cursor (Roblox LockCenter):
    // warping to the edge starts a tug-of-war with the game's per-frame
    // recenter that flings the camera. Leave the cursor where it is.
    assert_eq!(
        take_control_action(true, crate::PeerSide::Right, bounds, (700, 700)),
        TakeControlAction::Anchor(700, 700),
    );
}

#[test]
fn local_restore_rearms_the_peer_edge_while_cursor_is_hidden() {
    let bounds = (0, 0, 1920, 1080);
    assert_eq!(
        local_restore_position(crate::PeerSide::Left, bounds, 106),
        (1, 106),
        "restoring on x=0 leaves no local-to-peer edge transition to detect"
    );
    assert_eq!(
        local_restore_position(crate::PeerSide::Right, bounds, 106),
        (1919, 106),
    );
}

#[test]
fn forced_exit_restore_backs_away_from_peer_edge() {
    let bounds = (0, 0, 2879, 1799);
    assert_eq!(
        local_restore_position_with_inset(
            crate::PeerSide::Right,
            bounds,
            899,
            FORCED_EXIT_EDGE_INSET_PX,
        ),
        (2879 - FORCED_EXIT_EDGE_INSET_PX, 899),
    );
    assert_eq!(
        local_restore_position_with_inset(
            crate::PeerSide::Left,
            bounds,
            899,
            FORCED_EXIT_EDGE_INSET_PX,
        ),
        (FORCED_EXIT_EDGE_INSET_PX, 899),
    );
    assert_eq!(
        local_restore_position_with_inset(
            crate::PeerSide::Top,
            bounds,
            1440,
            FORCED_EXIT_EDGE_INSET_PX,
        ),
        (1440, FORCED_EXIT_EDGE_INSET_PX),
    );
    assert_eq!(
        local_restore_position_with_inset(
            crate::PeerSide::Bottom,
            bounds,
            1440,
            FORCED_EXIT_EDGE_INSET_PX,
        ),
        (1440, 1799 - FORCED_EXIT_EDGE_INSET_PX),
    );
}

#[test]
fn hidden_cursor_alone_does_not_trigger_game_lock() {
    assert!(
        !should_avoid_game_cursor_warp(true, false, false, true),
        "Windows hides the pointer while typing; that alone is not evidence of a game"
    );
    assert!(should_avoid_game_cursor_warp(false, true, false, true));
    assert!(should_avoid_game_cursor_warp(false, false, true, true));
    assert!(!should_avoid_game_cursor_warp(false, true, false, false));
}

#[test]
fn true_relative_injection_is_scoped_to_game_receiving() {
    assert!(should_use_true_relative_injection(
        true,
        super::super::GameDrive::Off
    ));
    assert!(should_use_true_relative_injection(
        false,
        super::super::GameDrive::Receiving
    ));
    assert!(!should_use_true_relative_injection(
        false,
        super::super::GameDrive::Driving
    ));
    assert!(!should_use_true_relative_injection(
        false,
        super::super::GameDrive::Off
    ));
}

#[test]
fn desktop_drag_emits_mouse_motion_packets() {
    assert!(should_emit_mouse_motion_packet(
        false,
        super::super::GameDrive::Off,
        true,
        false
    ));
    assert!(!should_emit_mouse_motion_packet(
        false,
        super::super::GameDrive::Off,
        false,
        false
    ));
}

#[test]
fn touch_suppressed_peer_motion_emits_a_real_mouse_packet() {
    assert!(should_emit_mouse_motion_packet(
        false,
        super::super::GameDrive::Off,
        false,
        true
    ));
    assert!(!should_emit_mouse_motion_packet(
        false,
        super::super::GameDrive::Off,
        false,
        false
    ));
}

#[test]
fn wheel_capture_preserves_both_touchpad_scroll_axes() {
    super::super::set_invert_scroll(false, false);
    super::super::set_touchpad_scroll_speed(1.0);
    assert_eq!(
        windows_wheel_event(false, 1.25),
        InputEvent::Scroll { dx: 0.0, dy: 1.25 }
    );
    assert_eq!(
        windows_wheel_event(true, -0.5),
        InputEvent::Scroll { dx: -0.5, dy: 0.0 }
    );
    assert_eq!(wheel_units(1.0), 120);
    assert_eq!(wheel_units(1.0 / 120.0), 1);
    assert_eq!(wheel_units(-0.25), -30);
}

#[test]
fn raw_forwarded_motion_tracks_visible_peer_depth() {
    super::super::set_peer_side(super::super::PeerSide::Right);
    PEER_W.store(1_920, Ordering::Relaxed);
    VIRT_X.store(0, Ordering::Relaxed);
    VIRT_Y.store(500, Ordering::Relaxed);
    CURSOR_MODE.store(MODE_REMOTE, Ordering::Release);

    // The peer applies this exact desktop delta. If the source keeps
    // VIRT_X at the entry edge, a small reverse movement can incorrectly
    // satisfy the exit threshold even though the visible peer cursor is
    // still hundreds of pixels away from its edge.
    assert!(!track_raw_remote_motion(600, 20));

    assert_eq!(
        VIRT_X.load(Ordering::Relaxed),
        600,
        "source virtual depth must follow the delta visibly applied on the peer"
    );
    assert_eq!(VIRT_Y.load(Ordering::Relaxed), 520);

    assert!(!track_raw_remote_motion(-50, 0));
    assert_eq!(
        VIRT_X.load(Ordering::Relaxed),
        550,
        "a small reverse movement must not jump back to the laptop"
    );

    // Reaching the visible edge (550 px back) still keeps the 100 px
    // hysteresis buffer. Only the final 100 px requests the handoff.
    assert!(!track_raw_remote_motion(-600, 0));
    assert_eq!(VIRT_X.load(Ordering::Relaxed), -50);
    assert!(track_raw_remote_motion(-50, 0));
    assert_eq!(VIRT_X.load(Ordering::Relaxed), -EXIT_BUFFER_PX);
    CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
}

#[test]
fn remote_depth_axis_matches_every_layout_side() {
    assert_eq!(
        remote_motion_axes(super::super::PeerSide::Right, 7, 11),
        (7, 11)
    );
    assert_eq!(
        remote_motion_axes(super::super::PeerSide::Left, -7, 11),
        (7, 11)
    );
    assert_eq!(
        remote_motion_axes(super::super::PeerSide::Top, 11, -7),
        (7, 11)
    );
    assert_eq!(
        remote_motion_axes(super::super::PeerSide::Bottom, 11, 7),
        (7, 11)
    );
}

#[test]
fn snap_never_when_non_negative() {
    // virt_x >= 0 never snaps, even after a long idle period.
    assert!(!should_snap_virt_x(0, 1, 10_000));
    assert!(!should_snap_virt_x(5, 1, 10_000));
}

#[test]
fn snap_never_when_never_flushed() {
    // last_flush == 0 means "never flushed" and must not trigger.
    assert!(!should_snap_virt_x(-1, 0, 10_000));
}

#[test]
fn snap_not_when_recently_flushed() {
    // Negative drift but flushed < REMOTE_IDLE_SNAP_MS ago → no snap.
    let now = 5_000;
    let last_flush = now - (REMOTE_IDLE_SNAP_MS - 1);
    assert!(!should_snap_virt_x(-50, last_flush, now));
}

#[test]
fn snap_when_negative_and_idle_long() {
    // Negative drift and idle >= REMOTE_IDLE_SNAP_MS → snap.
    let now = 5_000;
    let last_flush = now - REMOTE_IDLE_SNAP_MS;
    assert!(should_snap_virt_x(-50, last_flush, now));
}

#[test]
#[ignore = "manual CPU regression gate; starts the process-lifetime watchdog"]
fn idle_motion_watchdog_is_event_driven() {
    super::super::set_game_drive(super::super::GameDrive::Off);
    CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
    super::super::set_mouse_rate_hz(1_000);
    start_motion_flush_watchdog();

    thread::sleep(std::time::Duration::from_millis(20));
    let before = FLUSH_WATCHDOG_WAKEUPS.load(Ordering::Relaxed);
    thread::sleep(std::time::Duration::from_millis(40));
    let wakeups = FLUSH_WATCHDOG_WAKEUPS
        .load(Ordering::Relaxed)
        .saturating_sub(before);

    assert!(
        wakeups <= 1,
        "idle watchdog polled {wakeups} times in 40 ms instead of parking"
    );
}

/// Manual benchmark: `cargo test -p mineshare-input --release --lib --
/// --ignored --nocapture --test-threads=1 forward_flush_bench`. Feeds a
/// jittered hardware mouse into the real forward coalescer + watchdog and
/// prints the forwarded rate and per-sample age at flush; does not assert.
#[test]
#[ignore = "manual forward-pacing benchmark; prints, does not assert"]
fn forward_flush_bench() {
    let log: std::sync::Arc<Mutex<Vec<(std::time::Instant, i32)>>> =
        std::sync::Arc::new(Mutex::new(Vec::new()));
    let sink_log = log.clone();
    *EVENT_SINK.get_or_init(|| Mutex::new(None)).lock() =
        Some(std::sync::Arc::new(move |ev: InputEvent| {
            if let InputEvent::MouseMove { dx, .. } = ev {
                sink_log.lock().push((std::time::Instant::now(), dx));
            }
        }));
    super::super::set_game_drive(super::super::GameDrive::Off);
    start_motion_flush_watchdog();
    fn pct(v: &mut [u128], p: usize) -> u128 {
        v.sort_unstable();
        v[(v.len() - 1) * p / 100]
    }
    // (name, hardware period us, jitter span us)
    for hz in [500u32, 1000] {
        for (name, period, jitter) in [("mouse1k", 1_000u64, 300u64), ("mouse2k", 500, 150)] {
            for rep in 0..5 {
                super::super::set_mouse_rate_hz(hz);
                CURSOR_MODE.store(MODE_REMOTE, Ordering::Release);
                wake_motion_flush_watchdog();
                thread::sleep(std::time::Duration::from_millis(20));
                log.lock().clear();
                let total = 2_000usize;
                let mut sent = Vec::with_capacity(total);
                let start = std::time::Instant::now();
                for i in 0..total as u64 {
                    let jit = (i * 7_919) % jitter.max(1);
                    let at = start + std::time::Duration::from_micros(i * period + jit);
                    while std::time::Instant::now() < at {
                        std::hint::spin_loop();
                    }
                    sent.push(std::time::Instant::now());
                    queue_pending_motion(1, 0);
                }
                thread::sleep(std::time::Duration::from_millis(30));
                CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
                wake_motion_flush_watchdog();
                thread::sleep(std::time::Duration::from_millis(5));
                let log = log.lock().clone();
                let mut cum = 0usize;
                let (mut oldest, mut newest) = (Vec::new(), Vec::new());
                for (at, dx) in &log {
                    let first = cum;
                    cum += *dx as usize;
                    oldest.push(at.saturating_duration_since(sent[first]).as_micros());
                    newest.push(at.saturating_duration_since(sent[cum - 1]).as_micros());
                }
                let span = log.last().unwrap().0.duration_since(log[0].0).as_secs_f64();
                println!(
                    "FWD hz={hz} scen={name} rep={rep} flushes={} rate_hz={:.0} moved={cum} \
                         oldest_age_us p50={} p95={} p99={} newest_age_us p50={} p95={}",
                    log.len(),
                    (log.len() - 1) as f64 / span,
                    pct(&mut oldest, 50),
                    pct(&mut oldest, 95),
                    pct(&mut oldest, 99),
                    pct(&mut newest, 50),
                    pct(&mut newest, 95),
                );
            }
        }
    }
    *EVENT_SINK.get_or_init(|| Mutex::new(None)).lock() = None;
}

#[test]
#[ignore = "manual active-latency regression gate; starts the process-lifetime watchdog"]
fn active_motion_burst_does_not_unpark_per_hardware_event() {
    super::super::set_game_drive(super::super::GameDrive::Off);
    CURSOR_MODE.store(MODE_REMOTE, Ordering::Release);
    super::super::set_mouse_rate_hz(1_000);
    start_motion_flush_watchdog();
    thread::sleep(std::time::Duration::from_millis(10));

    let before = FLUSH_WATCHDOG_UNPARKS.load(Ordering::Relaxed);
    let distance_before = FLUSH_FWD_DISTANCE_X.load(Ordering::Relaxed);
    for _ in 0..1_000 {
        queue_pending_motion(1, 0);
    }
    thread::sleep(std::time::Duration::from_millis(10));
    let unparks = FLUSH_WATCHDOG_UNPARKS
        .load(Ordering::Relaxed)
        .saturating_sub(before);
    let distance = FLUSH_FWD_DISTANCE_X
        .load(Ordering::Relaxed)
        .saturating_sub(distance_before);
    CURSOR_MODE.store(MODE_LOCAL, Ordering::Release);
    wake_motion_flush_watchdog();

    assert!(
        unparks <= 4,
        "1,000-event burst caused {unparks} scheduler unparks"
    );
    assert_eq!(
        distance, 1_000,
        "scheduler lost {distance}/1,000 motion units"
    );
}

/// Manual: `cargo test -p mineshare-input --release --lib -- --ignored
/// --nocapture --test-threads=1 relative_sendinput_cadence_bench`.
/// The pointer-lock game path calls `SendInput` (which walks the
/// machine-wide low-level-hook chain) once per injected move. Alternating
/// +1/-1 px keeps the net movement zero. Prints call latency at 500 Hz and
/// 1,000 Hz so the cost of a faster receive rate can be judged.
#[test]
#[ignore = "manual live benchmark; briefly sends net-zero relative mouse moves"]
fn relative_sendinput_cadence_bench() {
    for (hz, period_us) in [
        (500u32, 2_000u64),
        (1_000, 1_000),
        (500, 2_000),
        (1_000, 1_000),
    ] {
        let mut samples = Vec::with_capacity(3_000);
        let start = std::time::Instant::now();
        for i in 0u64..3_000 {
            let at = start + std::time::Duration::from_micros(i * period_us);
            while std::time::Instant::now() < at {
                std::hint::spin_loop();
            }
            let dx = if i % 2 == 0 { 1 } else { -1 };
            let began = std::time::Instant::now();
            send_relative_mouse_input(dx, 0).expect("SendInput relative move");
            samples.push(began.elapsed().as_micros());
        }
        samples.sort_unstable();
        let q = |p: usize| samples[(samples.len() - 1) * p / 100];
        println!(
            "SENDINPUT hz={hz} p50={} p90={} p99={} p99.9={} max={}",
            q(50),
            q(90),
            q(99),
            samples[(samples.len() - 1) * 999 / 1000],
            samples[samples.len() - 1]
        );
    }
}

#[test]
#[ignore = "manual live latency gate; briefly moves the real Windows cursor"]
fn desktop_inject_path_has_no_user_visible_stalls() {
    super::super::set_game_drive(super::super::GameDrive::Off);
    let inject = EnigoInject::new().expect("create Windows input injector");
    let mut samples = Vec::with_capacity(1_000);

    for i in 0usize..1_000 {
        let dx = if i.is_multiple_of(2) { 1 } else { -1 };
        // Match the fastest supported production cadence. A tight
        // unpaced loop measures Windows queue saturation rather than the
        // MineShare dispatcher, which now uses the same 1,000 Hz ceiling.
        thread::sleep(std::time::Duration::from_millis(1));
        let started = std::time::Instant::now();
        inject
            .mouse_move_rel(dx, 0)
            .expect("inject desktop-relative mouse move");
        samples.push(started.elapsed());
    }

    samples.sort_unstable();
    let p99 = samples[samples.len() * 99 / 100];
    let max = *samples.last().expect("latency sample");
    eprintln!("desktop inject latency: p99={p99:?} max={max:?}");

    assert!(
        p99 <= std::time::Duration::from_millis(8),
        "desktop inject p99 {p99:?} exceeds one 120 Hz display frame"
    );
    assert!(
        max <= std::time::Duration::from_millis(50),
        "desktop inject stalled for {max:?}, which is user-visible"
    );
}

#[test]
fn uipi_access_denied_is_non_fatal_so_session_does_not_bounce_cursor() {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER};

    assert!(
        handle_set_cursor_pos_result(Ok(()), "set desktop cursor position").unwrap(),
        "successful SetCursorPos must report applied=true"
    );
    let access_denied = windows::core::Error::from(ERROR_ACCESS_DENIED.to_hresult());
    assert!(
        !handle_set_cursor_pos_result(Err(access_denied), "set desktop cursor position").unwrap(),
        "UIPI ERROR_ACCESS_DENIED must not tear down the inject queue"
    );
    let other_err = windows::core::Error::from(ERROR_INVALID_PARAMETER.to_hresult());
    assert!(
        handle_set_cursor_pos_result(Err(other_err), "set desktop cursor position").is_err(),
        "non-UIPI SetCursorPos errors must still propagate"
    );

    assert!(
        handle_send_input_result(1, ERROR_ACCESS_DENIED, "SendInput").unwrap(),
        "sent == 1 must report applied=true"
    );
    assert!(
        !handle_send_input_result(0, ERROR_ACCESS_DENIED, "SendInput").unwrap(),
        "UIPI ERROR_ACCESS_DENIED on SendInput must not tear down the inject queue"
    );
    assert!(
        handle_send_input_result(0, ERROR_INVALID_PARAMETER, "SendInput").is_err(),
        "non-UIPI SendInput rejection must still propagate"
    );
}
