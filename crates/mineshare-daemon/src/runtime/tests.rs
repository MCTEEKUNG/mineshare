use super::*;
#[allow(unused_imports)]
use super::{handshake::*, inject_dispatch::*, reconnect::*, session::*, stats::*};

#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    #[test]
    fn selected_display_keeps_offline_saved_identity_instead_of_a_nearby_namesake() {
        let selected_id = mineshare_core::DeviceId(uuid::Uuid::from_u128(1));
        let other_id = mineshare_core::DeviceId(uuid::Uuid::from_u128(2));
        let trusted = vec![crate::trust::TrustedPeer {
            device_id: selected_id.to_string(),
            display_name: "Tee".into(),
            noise_static_hex: "saved-key".into(),
            paired_at: 0,
        }];
        let mut nearby = std::collections::HashMap::from([(
            other_id,
            mineshare_net::PeerAdvert {
                device_id: other_id,
                display_name: "Tee".into(),
                os: "windows".into(),
                control_port: 1234,
                addresses: vec![],
                pairing_protocol: 5,
            },
        )]);
        let selected = selected_id.to_string();
        let offline = super::selected_peer_info(Some(&selected), &trusted, &nearby).unwrap();
        assert_eq!(offline.device_id, selected);
        assert_eq!(offline.display_name, "Tee");
        assert_eq!(
            offline.os, None,
            "another installation's OS must not be borrowed"
        );
        assert!(super::selected_peer_info(None, &trusted, &nearby).is_none());
        assert!(super::selected_peer_info(Some("unknown"), &trusted, &nearby).is_none());
        nearby.insert(
            selected_id,
            mineshare_net::PeerAdvert {
                device_id: selected_id,
                display_name: "Unverified new name".into(),
                os: "linux".into(),
                control_port: 1234,
                addresses: vec![],
                pairing_protocol: 5,
            },
        );
        let online = super::selected_peer_info(Some(&selected), &trusted, &nearby).unwrap();
        assert_eq!(online.display_name, "Tee");
        assert_eq!(online.os.as_deref(), Some("linux"));
    }

    #[test]
    fn connection_hello_is_bound_to_the_selected_device_and_protocol() {
        let id = mineshare_core::DeviceId::new();
        let mut hello = super::ConnectionHello {
            magic: super::CONNECTION_MAGIC,
            device_id: id,
            display_name: "Chosen PC".into(),
            trusts_peer: false,
            requested: true,
        };
        assert!(hello.validate_for(Some(id)).is_ok());
        assert!(
            hello
                .validate_for(Some(mineshare_core::DeviceId::new()))
                .is_err()
        );
        hello.magic = *b"MSPAIR02";
        assert!(hello.validate_for(Some(id)).is_err());
    }

    #[tokio::test]
    async fn encrypted_pairing_request_waits_for_human_approval_and_honors_decline() {
        let _serial = crate::pairing::TEST_LOCK.lock().await;
        use crate::pairing::{self, PairingPhase};
        let _serial = pairing::TEST_GUARD.lock().await;
        for answer in [Some(true), Some(false), None] {
            let init_key = mineshare_net::pairing::generate_static_key().unwrap();
            let resp_key = mineshare_net::pairing::generate_static_key().unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let session = mineshare_net::Responder::new(&resp_key.private)
                    .unwrap()
                    .handshake(&mut stream)
                    .await
                    .unwrap();
                let aead = mineshare_net::EncryptedSession::from(session);
                let _attempt = pairing::Attempt::begin();
                let hello = super::ConnectionHello {
                    magic: super::CONNECTION_MAGIC,
                    device_id: mineshare_core::DeviceId::new(),
                    display_name: "Requested PC".into(),
                    trusts_peer: false,
                    requested: true,
                };
                super::request_consent(&mut stream, &aead, &hello, address, false)
                    .await
                    .unwrap()
            });
            let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
            let session = mineshare_net::Initiator::new(&init_key.private)
                .unwrap()
                .handshake(&mut client)
                .await
                .unwrap();
            let aead = mineshare_net::EncryptedSession::from(session);
            let snapshot = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let snapshot = pairing::snapshot();
                    if matches!(snapshot.phase, PairingPhase::IncomingRequest { .. }) {
                        break snapshot;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            if let Some(accept) = answer {
                let mut decision = Box::pin(super::read_encrypted::<_, super::ControlMsg>(
                    &mut client,
                    &aead,
                ));
                assert!(
                    tokio::time::timeout(std::time::Duration::from_millis(30), &mut decision)
                        .await
                        .is_err(),
                    "peer advanced before user approval"
                );
                assert!(
                    pairing::respond_to_request(true, snapshot.attempt_id.wrapping_sub(1)).is_err()
                );
                pairing::respond_to_request(accept, snapshot.attempt_id).unwrap();
                let message = tokio::time::timeout(std::time::Duration::from_secs(2), decision)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(
                    matches!(message, super::ControlMsg::PairingDecision { accepted, .. } if accepted == accept)
                );
            } else {
                drop(client);
            }
            let accepted = tokio::time::timeout(std::time::Duration::from_secs(2), server)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(accepted, answer.unwrap_or(false));
            assert!(matches!(pairing::current_phase(), PairingPhase::None));
        }
    }

    #[test]
    fn trusted_peer_keeps_a_reconnect_target_after_discovery_expires() {
        let id = mineshare_core::DeviceId::new();
        let peer = mineshare_net::PeerAdvert {
            device_id: id,
            display_name: "paired PC".into(),
            pairing_protocol: 5,
            os: "test".into(),
            control_port: 5000,
            addresses: vec!["192.168.1.2".parse().unwrap()],
        };
        let mut peers = std::collections::HashMap::from([(id, peer)]);
        super::forget_offline_peer(&mut peers, id, true);
        assert!(
            peers.contains_key(&id),
            "LAN loss removed the only reconnect target"
        );
        super::forget_offline_peer(&mut peers, id, false);
        assert!(!peers.contains_key(&id));
    }
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
    use std::time::Duration;

    use anyhow::Result;
    use mineshare_core::DeviceId;
    use mineshare_input::{
        Button, InputEvent, InputInject, KeyCode, TouchpadAction, TouchpadContact, TouchpadEvent,
    };
    use mineshare_net::{
        EncryptedSession, Initiator, Responder, TransportDomain, pairing::generate_static_key,
    };
    use tokio::net::{TcpListener, TcpStream};

    use super::{
        ControlCollisionAction, ECHO_TRIGGER_MIN_BYTES, InjectDispatcher, InjectQueue,
        InjectSender, InputReceiveOrdering, MAX_WIRE_MOTION_MERGE, STANDBY_RECONNECT_DELAY,
        SessionStats, SnapshotPressDeduper, WireFrame, can_merge_wire_motion,
        control_collision_action, legacy_echo_guard_policy, motion_pacing_step,
        reconnect_initial_delay, retry_stale_owned_input, should_send_input_state,
    };
    /// Manual probe: `cargo test -p mineshare-daemon -- --ignored --nocapture
    /// pacer_wait_resolution`. Runs from a window-less process, which is the
    /// tray-hidden case Windows 11 may throttle.
    #[test]
    #[ignore = "manual timer-resolution probe; prints, does not assert"]
    fn pacer_wait_resolution_probe() {
        fn sample() -> (u128, u128, u128) {
            let lock = parking_lot::Mutex::new(());
            let cv = parking_lot::Condvar::new();
            let mut waits: Vec<u128> = (0..200)
                .map(|_| {
                    let mut guard = lock.lock();
                    let start = std::time::Instant::now();
                    cv.wait_for(&mut guard, Duration::from_millis(1));
                    start.elapsed().as_micros()
                })
                .collect();
            waits.sort_unstable();
            (waits[100], waits[190], waits[199])
        }
        let before = sample();
        let timer = mineshare_input::HighResTimer::acquire();
        let during = sample();
        drop(timer);
        println!("1 ms Condvar wait (p50/p95/max us): default={before:?} high_res={during:?}");
    }

    /// Manual benchmark: `cargo test -p mineshare-daemon --release --
    /// --ignored --nocapture --test-threads=1 pacer_burst_bench`. Drives the
    /// real inject queue + motion pacer with a recording no-op inject and
    /// prints raw microsecond latencies; does not assert.
    #[test]
    #[ignore = "manual pacing benchmark; prints, does not assert"]
    fn pacer_burst_bench() {
        struct Recorder {
            log: parking_lot::Mutex<Vec<(std::time::Instant, i32)>>,
            cpu: parking_lot::Mutex<Vec<u64>>,
        }
        fn thread_cpu_100ns() -> u64 {
            // Thread cycle count (precise); GetThreadTimes ticks at 15.6 ms.
            #[cfg(target_os = "windows")]
            unsafe {
                use windows_sys::Win32::System::Threading::GetCurrentThread;
                use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;
                let mut cycles = 0u64;
                QueryThreadCycleTime(GetCurrentThread(), &mut cycles);
                cycles
            }
            #[cfg(not(target_os = "windows"))]
            0
        }
        impl InputInject for Recorder {
            fn mouse_move_rel(&self, dx: i32, _dy: i32) -> Result<()> {
                self.log.lock().push((std::time::Instant::now(), dx));
                self.cpu.lock().push(thread_cpu_100ns());
                Ok(())
            }
            fn mouse_button(&self, _b: Button, _d: bool) -> Result<()> {
                Ok(())
            }
            fn key(&self, _c: KeyCode, _d: bool) -> Result<()> {
                Ok(())
            }
            fn scroll(&self, _x: f32, _y: f32) -> Result<()> {
                Ok(())
            }
        }
        fn pct(v: &mut [u128], p: usize) -> u128 {
            v.sort_unstable();
            v[(v.len() - 1) * p / 100]
        }
        // (name, burst size, burst period us): steady 2 kHz, 1 kHz and 500 Hz input,
        // and 1 kHz arriving in Wi-Fi-style 8-sample clumps.
        let scenarios = [
            ("steady2k", 1usize, 500u64),
            ("steady1k", 1, 1_000),
            ("steady500", 1, 2_000),
            ("burst8x8ms", 8, 8_000),
        ];
        for hz in [500u32, 1000] {
            mineshare_input::set_mouse_rate_hz(hz);
            for (name, burst, period_us) in scenarios {
                for rep in 0..5 {
                    let rec = Arc::new(Recorder {
                        log: parking_lot::Mutex::new(Vec::new()),
                        cpu: parking_lot::Mutex::new(Vec::new()),
                    });
                    let dispatcher =
                        InjectDispatcher::start(rec.clone(), Arc::new(SessionStats::default()))
                            .unwrap();
                    let tx = dispatcher.sender();
                    let total = 2_000usize * burst.max(1);
                    let mut sent_at = Vec::with_capacity(total);
                    let t0 = std::time::Instant::now();
                    let mut next = t0;
                    while sent_at.len() < total {
                        while std::time::Instant::now() < next {
                            std::hint::spin_loop();
                        }
                        for _ in 0..burst {
                            sent_at.push(std::time::Instant::now());
                            tx.send(InputEvent::MouseMove { dx: 1, dy: 0 }).unwrap();
                        }
                        next += Duration::from_micros(period_us);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    dispatcher.stop();
                    let log = rec.log.lock();
                    let cpu = rec.cpu.lock();
                    let mut cum = 0usize;
                    let mut oldest = Vec::new();
                    let mut newest = Vec::new();
                    for (at, dx) in log.iter() {
                        let first = cum;
                        cum += *dx as usize;
                        oldest.push(at.duration_since(sent_at[first]).as_micros());
                        newest.push(at.duration_since(sent_at[cum - 1]).as_micros());
                    }
                    assert_eq!(cum, total, "lost motion");
                    let span = log.last().unwrap().0.duration_since(log[0].0).as_secs_f64();
                    let cpu_mcyc = (cpu.last().unwrap() - cpu[0]) as f64 / 1e6;
                    println!(
                        "BENCH hz={hz} scen={name} rep={rep} injects={} rate_hz={:.0} \
                         oldest_age_us p50={} p95={} p99={} max={} newest_age_us p50={} p95={} \
                         worker_mcycles={cpu_mcyc:.1}",
                        log.len(),
                        (log.len() - 1) as f64 / span,
                        pct(&mut oldest, 50),
                        pct(&mut oldest, 95),
                        pct(&mut oldest, 99),
                        pct(&mut oldest, 100),
                        pct(&mut newest, 50),
                        pct(&mut newest, 95),
                    );
                }
            }
        }
    }

    #[test]
    fn reconnect_backoff_stays_fast_for_blips_and_caps_for_an_offline_peer() {
        use super::{RECONNECT_MAX_DELAY, RECONNECT_MIN_DELAY, reconnect_backoff};
        assert_eq!(reconnect_backoff(0), RECONNECT_MIN_DELAY);
        assert_eq!(reconnect_backoff(2), RECONNECT_MIN_DELAY);
        assert_eq!(reconnect_backoff(3), Duration::from_secs(1));
        assert_eq!(reconnect_backoff(4), Duration::from_secs(2));
        assert_eq!(reconnect_backoff(5), RECONNECT_MAX_DELAY);
        assert!(RECONNECT_MAX_DELAY <= Duration::from_secs(4));
        assert_eq!(reconnect_backoff(u32::MAX), RECONNECT_MAX_DELAY);
        let mut previous = Duration::ZERO;
        for failures in 0..40 {
            let delay = reconnect_backoff(failures);
            assert!(delay >= previous, "backoff must never shrink while failing");
            previous = delay;
        }
    }

    #[test]
    fn a_discrete_edge_interrupts_mouse_pacing_without_overtaking_motion() {
        let queue = Arc::new(InjectQueue {
            pending: parking_lot::Mutex::new(std::collections::VecDeque::new()),
            wake: parking_lot::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut pacer = super::MotionPacer {
                next_deadline: Some(std::time::Instant::now() + Duration::from_secs(1)),
            };
            started_tx.send(()).unwrap();
            pacer.wait_before_motion(&queue);
            done_tx.send(()).unwrap();
        });
        started_rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(10));
        sender
            .send(InputEvent::Key {
                code: KeyCode(30),
                down: true,
            })
            .unwrap();
        done_rx
            .recv_timeout(Duration::from_millis(500))
            .expect("key edge remained trapped behind the mouse pacing sleep");
        worker.join().unwrap();
    }
    #[test]
    fn injection_backlog_is_bounded_and_overload_stops_the_queue() {
        let queue = Arc::new(InjectQueue {
            pending: parking_lot::Mutex::new(std::collections::VecDeque::new()),
            wake: parking_lot::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };
        for i in 0..super::MAX_INJECT_QUEUE {
            sender
                .send(InputEvent::Key {
                    code: KeyCode(30),
                    down: i % 2 == 0,
                })
                .unwrap();
        }
        assert!(
            sender
                .send(InputEvent::Key {
                    code: KeyCode(30),
                    down: false
                })
                .is_err()
        );
        assert!(queue.stopped.load(Ordering::Acquire));
        assert!(queue.pending.lock().is_empty());
    }
    #[cfg(target_os = "windows")]
    use super::{should_arm_sysout_echo_guard, should_suppress_outbound_sysout};

    #[cfg(target_os = "windows")]
    #[test]
    fn process_isolated_sysout_never_uses_the_legacy_echo_guard() {
        assert!(!should_arm_sysout_echo_guard(
            mineshare_audio::StreamKind::SysOut,
            ECHO_TRIGGER_MIN_BYTES,
            true,
            true
        ));
        assert!(!should_suppress_outbound_sysout(1_000, 1_001));
    }

    #[test]
    fn legacy_echo_guard_arms_only_after_enabled_route_accepts_sysout() {
        let stream = mineshare_audio::StreamKind::SysOut;
        assert!(!legacy_echo_guard_policy(
            false,
            stream,
            ECHO_TRIGGER_MIN_BYTES,
            false,
            true
        ));
        assert!(!legacy_echo_guard_policy(
            false,
            stream,
            ECHO_TRIGGER_MIN_BYTES,
            true,
            false
        ));
        assert!(legacy_echo_guard_policy(
            false,
            stream,
            ECHO_TRIGGER_MIN_BYTES,
            true,
            true
        ));
    }

    struct RecordingRoutePlayback {
        ended: AtomicU64,
    }

    impl mineshare_audio::AudioPlayback for RecordingRoutePlayback {
        fn end_session(&self, _session: &mineshare_audio::PlaybackSession) {
            self.ended.fetch_add(1, Ordering::Relaxed);
        }

        fn enqueue(
            &self,
            _session: &mineshare_audio::PlaybackSession,
            _frame: mineshare_audio::AudioFrame,
        ) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn disabling_playback_route_retires_its_session() {
        let backend = Arc::new(RecordingRoutePlayback {
            ended: AtomicU64::new(0),
        });
        let mut route = super::PlaybackRoute::new(backend.clone());

        route.sync(false);

        assert_eq!(backend.ended.load(Ordering::Relaxed), 1);
    }

    struct SlowMouseInject {
        mouse_calls: AtomicU64,
        mouse_distance: AtomicI64,
        key_seen: std::sync::mpsc::Sender<(u64, i64)>,
    }

    impl InputInject for SlowMouseInject {
        fn mouse_move_rel(&self, dx: i32, _dy: i32) -> Result<()> {
            std::thread::sleep(Duration::from_millis(10));
            self.mouse_calls.fetch_add(1, Ordering::Relaxed);
            self.mouse_distance.fetch_add(dx as i64, Ordering::Relaxed);
            Ok(())
        }

        fn mouse_button(&self, _btn: Button, _down: bool) -> Result<()> {
            Ok(())
        }

        fn key(&self, _code: KeyCode, _down: bool) -> Result<()> {
            let _ = self.key_seen.send((
                self.mouse_calls.load(Ordering::Relaxed),
                self.mouse_distance.load(Ordering::Relaxed),
            ));
            Ok(())
        }

        fn scroll(&self, _dx: f32, _dy: f32) -> Result<()> {
            Ok(())
        }
    }

    struct ReleaseTrackingInject {
        releases: AtomicU64,
    }

    impl InputInject for ReleaseTrackingInject {
        fn mouse_move_rel(&self, _dx: i32, _dy: i32) -> Result<()> {
            Ok(())
        }

        fn mouse_button(&self, _btn: Button, _down: bool) -> Result<()> {
            Ok(())
        }

        fn key(&self, _code: KeyCode, _down: bool) -> Result<()> {
            Ok(())
        }

        fn scroll(&self, _dx: f32, _dy: f32) -> Result<()> {
            Ok(())
        }

        fn release_all_held(&self) -> Result<()> {
            self.releases.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    #[test]
    fn new_session_retries_stale_owned_releases_before_receiving() {
        let inject = ReleaseTrackingInject {
            releases: AtomicU64::new(0),
        };
        retry_stale_owned_input(&inject).unwrap();
        assert_eq!(
            inject.releases.load(Ordering::Relaxed),
            1,
            "reconnect must retry ownership retained by a failed prior cleanup"
        );
    }

    #[test]
    fn mouse_burst_does_not_trap_keyboard_input() {
        let (key_seen_tx, key_seen_rx) = std::sync::mpsc::channel();
        let inject = Arc::new(SlowMouseInject {
            mouse_calls: AtomicU64::new(0),
            mouse_distance: AtomicI64::new(0),
            key_seen: key_seen_tx,
        });
        let dispatcher =
            InjectDispatcher::start(inject, Arc::new(SessionStats::default())).unwrap();
        let tx = dispatcher.sender();

        for _ in 0..100 {
            tx.send(InputEvent::MouseMove { dx: 1, dy: 0 }).unwrap();
        }
        tx.send(InputEvent::Key {
            code: KeyCode(30),
            down: true,
        })
        .unwrap();

        let (mouse_calls_before_key, mouse_distance_before_key) = key_seen_rx
            .recv_timeout(Duration::from_millis(100))
            .expect("keyboard event was trapped behind stale mouse moves");
        assert!(
            mouse_calls_before_key <= 2,
            "keyboard waited behind {mouse_calls_before_key} mouse injections"
        );
        assert_eq!(
            mouse_distance_before_key, 100,
            "coalescing lost remote cursor distance"
        );
        dispatcher.stop();
    }

    #[test]
    fn wire_motion_merge_is_bounded_for_smooth_cursor_delivery() {
        assert!(can_merge_wire_motion(1));
        assert!(can_merge_wire_motion(MAX_WIRE_MOTION_MERGE - 1));
        assert!(
            !can_merge_wire_motion(MAX_WIRE_MOTION_MERGE),
            "an unlimited backlog becomes a user-visible cursor jump"
        );
    }

    fn touchpad_frame(stream_id: u32, x: u16) -> InputEvent {
        InputEvent::Touchpad(
            TouchpadEvent::frame(stream_id, &[TouchpadContact { id: 1, x, y: 20 }], false).unwrap(),
        )
    }

    #[test]
    fn inject_queue_preserves_finger_count_changes_within_a_stream() {
        let queue = Arc::new(InjectQueue {
            pending: Default::default(),
            wake: Default::default(),
            stopped: Default::default(),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };
        let single = touchpad_frame(77, 100);
        let three = InputEvent::Touchpad(
            TouchpadEvent::frame(
                77,
                &[
                    TouchpadContact {
                        id: 1,
                        x: 100,
                        y: 20,
                    },
                    TouchpadContact {
                        id: 2,
                        x: 200,
                        y: 20,
                    },
                    TouchpadContact {
                        id: 3,
                        x: 300,
                        y: 20,
                    },
                ],
                false,
            )
            .unwrap(),
        );
        for event in [single, three, single] {
            sender.send(event).unwrap();
        }
        assert_eq!(
            queue
                .pending
                .lock()
                .iter()
                .map(|entry| entry.event)
                .collect::<Vec<_>>(),
            vec![single, three, single]
        );
    }

    #[test]
    fn inject_queue_keeps_latest_touchpad_update_and_preserves_terminal() {
        let queue = Arc::new(InjectQueue {
            pending: parking_lot::Mutex::new(std::collections::VecDeque::new()),
            wake: parking_lot::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };
        sender.send(touchpad_frame(77, 100)).unwrap();
        sender.send(touchpad_frame(77, 200)).unwrap();
        sender
            .send(InputEvent::Touchpad(TouchpadEvent::terminal(77)))
            .unwrap();

        let pending = queue.pending.lock();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].event, touchpad_frame(77, 200));
        assert_eq!(
            pending[1].event,
            InputEvent::Touchpad(TouchpadEvent::terminal(77))
        );
    }

    #[test]
    fn mixed_pointer_burst_cannot_queue_keyboard_behind_one_second_of_motion() {
        let queue = Arc::new(InjectQueue {
            pending: parking_lot::Mutex::new(std::collections::VecDeque::new()),
            wake: parking_lot::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };

        // A Precision Touchpad can make the legacy mouse path and the native
        // contact path alternate. At 10 ms per Windows dispatch, leaving all
        // 100 pairs ahead of the first key reproduces the reported ~1 s focus
        // lag even though network RTT is only 1 ms.
        for x in 0..100u16 {
            sender.send(InputEvent::MouseMove { dx: 1, dy: 0 }).unwrap();
            sender.send(touchpad_frame(91, x)).unwrap();
        }
        sender
            .send(InputEvent::Key {
                code: KeyCode(30),
                down: true,
            })
            .unwrap();

        let pending = queue.pending.lock();
        let key_index = pending
            .iter()
            .position(|entry| matches!(entry.event, InputEvent::Key { .. }))
            .expect("keyboard edge missing from inject queue");
        assert!(
            key_index <= 2,
            "keyboard waited behind {key_index} stale pointer updates"
        );
        assert_eq!(pending.len(), 3, "continuous lanes must stay bounded");
        assert!(pending.iter().any(|entry| {
            matches!(entry.event, InputEvent::MouseMove { dx: 100, dy: 0 }) && entry.merged_motion
        }));
        assert!(
            pending
                .iter()
                .any(|entry| entry.event == touchpad_frame(91, 99)),
            "touchpad lane must retain its latest authoritative frame"
        );
    }

    #[test]
    fn pointer_coalescing_never_crosses_a_keyboard_barrier() {
        let queue = Arc::new(InjectQueue {
            pending: parking_lot::Mutex::new(std::collections::VecDeque::new()),
            wake: parking_lot::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
        });
        let sender = InjectSender {
            queue: queue.clone(),
        };
        sender.send(InputEvent::MouseMove { dx: 3, dy: 0 }).unwrap();
        sender
            .send(InputEvent::Key {
                code: KeyCode(30),
                down: true,
            })
            .unwrap();
        sender.send(InputEvent::MouseMove { dx: 5, dy: 0 }).unwrap();

        let pending = queue.pending.lock();
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0].event, InputEvent::MouseMove { dx: 3, dy: 0 });
        assert!(matches!(pending[1].event, InputEvent::Key { .. }));
        assert_eq!(pending[2].event, InputEvent::MouseMove { dx: 5, dy: 0 });
    }

    #[tokio::test]
    async fn touchpad_event_serializes_encrypts_and_decrypts() {
        let init_kp = generate_static_key().unwrap();
        let resp_kp = generate_static_key().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let resp_private = resp_kp.private.clone();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut responder = Responder::new(&resp_private).unwrap();
            responder.handshake(&mut stream).await.unwrap()
        });
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let mut initiator = Initiator::new(&init_kp.private).unwrap();
        let init_session = initiator.handshake(&mut stream).await.unwrap();
        let resp_session = server.await.unwrap();
        let sender = EncryptedSession::from(init_session);
        let receiver = EncryptedSession::from(resp_session);

        let event = InputEvent::Touchpad(TouchpadEvent::Action {
            fingers: 4,
            action: TouchpadAction::Press,
        });
        let plaintext = bincode::serde::encode_to_vec(
            &WireFrame::Input { seq: 42, event },
            bincode::config::standard(),
        )
        .unwrap();
        let encrypted = sender
            .seal_for(TransportDomain::Datagram, &plaintext)
            .unwrap();
        let decrypted = receiver
            .open_for(TransportDomain::Datagram, &encrypted)
            .unwrap();
        let (decoded, _) = bincode::serde::decode_from_slice::<WireFrame, _>(
            &decrypted,
            bincode::config::standard(),
        )
        .unwrap();
        match decoded {
            WireFrame::Input {
                seq,
                event: decoded_event,
            } => {
                assert_eq!(seq, 42);
                assert_eq!(decoded_event, event);
            }
            other => panic!("unexpected decoded frame: {other:?}"),
        }

        // The actual framed/encrypted control path must survive large valid
        // clipboard traffic and reject an unauthenticated oversized length
        // before allocating or waiting for a payload that never arrives.
        let (mut write, mut read) = tokio::io::duplex(70_000);
        let text = "x".repeat(60 * 1024);
        super::write_encrypted(
            &mut write,
            &sender,
            &super::ControlMsg::ClipboardText(text.clone()),
        )
        .await
        .unwrap();
        let received: super::ControlMsg =
            super::read_encrypted(&mut read, &receiver).await.unwrap();
        assert!(matches!(received, super::ControlMsg::ClipboardText(got) if got == text));
        let request = mineshare_input::LockRequest {
            epoch: 9,
            request: 3,
            locked: true,
        };
        super::write_encrypted(
            &mut write,
            &sender,
            &super::ControlMsg::InputLockRequest(request),
        )
        .await
        .unwrap();
        let received: super::ControlMsg =
            super::read_encrypted(&mut read, &receiver).await.unwrap();
        assert!(matches!(received, super::ControlMsg::InputLockRequest(got) if got == request));
        assert!(crate::compatible_control_build(&crate::build_id()));
        assert!(!crate::compatible_control_build("0.0.12 · 71049ab-dirty"));
        tokio::io::AsyncWriteExt::write_all(&mut write, &u32::MAX.to_be_bytes())
            .await
            .unwrap();
        assert!(
            super::read_encrypted::<_, super::ControlMsg>(&mut read, &receiver)
                .await
                .is_err()
        );
    }

    #[test]
    fn motion_pacing_uses_absolute_deadlines_without_idle_debt() {
        let start = std::time::Instant::now();
        let interval = Duration::from_millis(1);

        let (wait0, next0) = motion_pacing_step(start, None, interval);
        assert_eq!(
            wait0,
            Duration::ZERO,
            "first motion must inject immediately"
        );
        assert_eq!(next0, start + interval);

        // One sample of burst tolerance: an early sample goes out at once…
        let half_tick = start + Duration::from_micros(500);
        let (wait1, next1) = motion_pacing_step(half_tick, Some(next0), interval);
        assert_eq!(wait1, Duration::ZERO);
        assert_eq!(
            next1,
            start + Duration::from_millis(2),
            "deadline must advance absolutely instead of drifting from wake time"
        );

        // …but a second one in the same tick is paced to the configured rate.
        let (wait2, next2) = motion_pacing_step(half_tick, Some(next1), interval);
        assert_eq!(wait2, Duration::from_micros(500));
        assert_eq!(next2, start + Duration::from_millis(3));

        let after_idle = start + Duration::from_millis(20);
        let (idle_wait, idle_next) = motion_pacing_step(after_idle, Some(next2), interval);
        assert_eq!(idle_wait, Duration::ZERO);
        assert_eq!(idle_next, after_idle + interval);
    }

    #[test]
    fn on_rate_jittered_motion_is_never_delayed_by_the_pacer() {
        // A sender flushing at the same rate the receiver paces at must not
        // phase-lock into waiting up to a full interval on every sample.
        let interval = Duration::from_millis(2);
        let start = std::time::Instant::now();
        let mut deadline = None;
        for i in 0..1_000u64 {
            let jitter = Duration::from_micros((i * 7_919) % 900);
            let now = start + interval * i as u32 + jitter;
            let (wait, next) = motion_pacing_step(now, deadline, interval);
            assert_eq!(wait, Duration::ZERO, "sample {i} delayed by {wait:?}");
            deadline = Some(next);
        }
    }

    #[test]
    fn receiver_paces_at_the_slider_ceiling_not_its_own_mouse_rate() {
        // A default-500 Hz receiver must not halve a sender set to 1,000 Hz.
        assert_eq!(
            super::receive_pacing_interval_for(false, 2_000),
            Duration::from_millis(1)
        );
        assert_eq!(
            super::receive_pacing_interval_for(false, 16_666),
            Duration::from_millis(1)
        );
    }

    #[test]
    fn game_injection_paces_at_the_local_mouse_rate_to_save_cpu() {
        // SendInput into a cursor-locked game is expensive: follow the
        // receiver's own setting (default 500 Hz), never faster than 1 kHz.
        assert_eq!(
            super::receive_pacing_interval_for(true, 2_000),
            Duration::from_millis(2)
        );
        assert_eq!(
            super::receive_pacing_interval_for(true, 500),
            Duration::from_millis(1)
        );
    }

    #[test]
    fn sustained_over_rate_motion_is_still_capped_at_the_configured_rate() {
        let interval = Duration::from_millis(2);
        let start = std::time::Instant::now();
        let mut now = start;
        let mut deadline = None;
        let samples = 1_000u32;
        for _ in 0..samples {
            let (wait, next) = motion_pacing_step(now, deadline, interval);
            now += wait; // dispatched after the paced wait
            deadline = Some(next);
            now += Duration::from_micros(500); // a 2 kHz source
        }
        let span = now - start;
        assert!(
            span >= interval * (samples - 2),
            "{samples} samples injected in {span:?}, faster than the cap"
        );
    }

    #[test]
    fn simultaneous_take_control_has_exactly_one_deterministic_winner() {
        assert_eq!(
            control_collision_action(true, true),
            ControlCollisionAction::KeepLocal,
            "the lower stable device key must keep ownership"
        );
        assert_eq!(
            control_collision_action(true, false),
            ControlCollisionAction::YieldToPeer,
            "the other endpoint must yield the same collision"
        );
        assert_eq!(
            control_collision_action(false, false),
            ControlCollisionAction::AcceptPeer,
            "an uncontested take-control must still be accepted"
        );
    }

    #[test]
    fn both_discovery_sides_keep_a_reconnect_path() {
        let lower = DeviceId(uuid::Uuid::from_u128(1));
        let higher = DeviceId(uuid::Uuid::from_u128(2));

        assert_eq!(reconnect_initial_delay(lower, higher), Duration::ZERO);
        assert_eq!(
            reconnect_initial_delay(higher, lower),
            STANDBY_RECONNECT_DELAY,
            "the peer that normally defers must dial when discovery is one-sided"
        );
    }

    #[test]
    fn authoritative_snapshot_suppresses_a_late_covered_edge() {
        let mut ordering = InputReceiveOrdering::default();
        assert!(ordering.accept_snapshot(0, 1));
        let press = InputEvent::Key {
            code: KeyCode(42),
            down: true,
        };
        assert!(!ordering.accept_event(0, press));
        assert!(ordering.accept_event(1, press));
    }

    #[test]
    fn snapshot_cannot_undo_an_event_newer_than_its_coverage() {
        let mut ordering = InputReceiveOrdering::default();
        assert!(ordering.accept_event(
            1,
            InputEvent::Key {
                code: KeyCode(42),
                down: false,
            }
        ));
        assert!(!ordering.accept_snapshot(0, 1));
        assert!(ordering.accept_snapshot(1, 2));
    }

    #[test]
    fn newer_pointer_motion_does_not_block_modifier_release_snapshot() {
        for code in [42, 54] {
            let mut ordering = InputReceiveOrdering::default();
            assert!(ordering.accept_event(
                0,
                InputEvent::Key {
                    code: KeyCode(code),
                    down: true,
                }
            ));

            // Shift-up seq=1 was lost. A later pointer packet arrives before
            // an authoritative empty snapshot covering input seqs 0..3.
            // Pointer ordering must not prevent that snapshot from releasing
            // either physical Shift key.
            assert!(ordering.accept_event(3, InputEvent::MouseMove { dx: 1, dy: 0 }));
            assert!(
                ordering.accept_snapshot(0, 3),
                "newer pointer motion is unrelated to held-key reconciliation for code {code}"
            );
        }
    }

    #[test]
    fn idle_snapshot_heartbeat_prevents_permanent_stuck_keys() {
        assert!(
            should_send_input_state(false, false, 0, true),
            "an idle authoritative snapshot must eventually heal a lost Shift-up burst"
        );
    }

    #[test]
    fn snapshot_press_suppresses_only_the_late_original_press() {
        // The sender can observe a held key in a 50 ms snapshot just before
        // its queued UDP edge is numbered. The snapshot presses it first;
        // the one late physical edge must not type a second character.
        let press = InputEvent::Key {
            code: KeyCode(28),
            down: true,
        };
        let mut deduper = SnapshotPressDeduper::default();
        deduper.observe_snapshot_correction(press);

        assert!(deduper.suppress_live_event(press));
        assert!(
            !deduper.suppress_live_event(press),
            "a real typematic repeat after the original edge must still pass"
        );
    }
}

#[cfg(test)]
mod lock_visual_tests {
    use super::ControlMsg;
    #[test]
    fn heartbeat_visual_is_optional_and_keeps_timestamp_compatible() {
        let old = ControlMsg::Ping {
            ts_us: 17,
            lock_visual: None,
        };
        let bytes = serde_json::to_vec(&old).unwrap();
        let old_shape: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            String::from_utf8(bytes.clone())
                .unwrap()
                .contains("lock_visual")
        );
        assert!(matches!(
            serde_json::from_slice::<ControlMsg>(&bytes).unwrap(),
            ControlMsg::Ping {
                ts_us: 17,
                lock_visual: None
            }
        ));
        #[derive(serde::Deserialize)]
        enum LegacyControl {
            Ping { ts_us: u64 },
        }
        let new = ControlMsg::Ping {
            ts_us: 17,
            lock_visual: Some(crate::status::LockVisual {
                locked: true,
                effect: mineshare_input::LockEffect::default(),
            }),
        };
        let value = serde_json::to_value(new).unwrap();
        assert_ne!(old_shape, value);
        let LegacyControl::Ping { ts_us } = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(
            ts_us, 17,
            "old peers must accept the extra display metadata"
        );
        assert!(
            matches!(serde_json::from_value::<ControlMsg>(value).unwrap(), ControlMsg::Ping { ts_us:17, lock_visual:Some(v) } if v.locked)
        );
    }
}

#[cfg(test)]
mod android_interop_tests {
    use super::session::run_peer_session;
    use super::*;
    use mineshare_net::Initiator;
    use serde_json::json;
    use tokio::net::TcpStream;
    #[test]
    fn desktop_controls_android_and_keeps_audio_after_input_returns_local() {
        let _serial = crate::pairing::TEST_LOCK.blocking_lock();
        crate::pairing::set_phase(crate::pairing::PairingPhase::IncomingRequest {
            peer_name: "Another phone".into(),
            peer_addr: "127.0.0.1".into(),
        });
        let directory = tempfile::tempdir().unwrap();
        let desktop_key = mineshare_net::pairing::generate_static_key().unwrap();
        let phone_key = mineshare_net::pairing::generate_static_key().unwrap();
        let desktop_id = DeviceId::new();
        let phone_id = DeviceId::new();
        std::fs::write(directory.path().join("identity.json"),serde_json::to_vec(&json!({"device_id":phone_id,"private_key":phone_key.private,"public_key":phone_key.public})).unwrap()).unwrap();
        let mut known = serde_json::Map::new();
        known.insert(
            desktop_id.to_string(),
            json!({"name":"Desktop","key":desktop_key.public,"send":true,"receive":true}),
        );
        std::fs::write(
            directory.path().join("peers.json"),
            serde_json::to_vec(&json!({"trusted":known})).unwrap(),
        )
        .unwrap();
        let _trust = crate::trust::temporary_trust(crate::trust::TrustedPeer {
            device_id: phone_id.to_string(),
            display_name: "Android".into(),
            noise_static_hex: phone_key
                .public
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            paired_at: 0,
        });
        let engine =
            mineshare_android::Engine::start(directory.path(), "Android", 1440, 3120).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, engine.port()))
                .await
                .unwrap();
            let mut initiator = Initiator::new(&desktop_key.private).unwrap();
            let encrypted = initiator.handshake(&mut stream).await.unwrap();
            let identity = Arc::new(Identity {
                device_id: desktop_id,
                display_name: "Desktop".into(),
                os: "windows".into(),
                noise_static_priv: desktop_key.private,
                noise_static_pub: desktop_key.public,
            });
            let input = InputHub::default();
            let audio = AudioHub::default();
            let task_input = input.clone();
            let task_audio = audio.clone();
            let session = tokio::spawn(run_peer_session(
                stream,
                encrypted,
                identity,
                true,
                Some((phone_id, None)),
                Arc::new(NullInject),
                Arc::new(NullPlayback),
                Arc::new(NullPlayback),
                task_input,
                task_audio,
            ));
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while connected_peers().is_empty() {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "handshake did not finish"
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert!(
                matches!(
                    crate::pairing::current_phase(),
                    crate::pairing::PairingPhase::IncomingRequest { .. }
                ),
                "trusted reconnection cleared another pairing request"
            );
            let id = phone_id.to_string();
            peer_routes::send_test_control(&id, ControlMsg::TakeControl { epoch: 1 });
            let mut owned = false;
            while !owned {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "Android did not accept ownership"
                );
                while let Some(event) = engine.poll() {
                    let v: serde_json::Value = serde_json::from_str(&event).unwrap();
                    owned |= v["kind"] == "take_control";
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let text_value = "\u{0e2a}\u{0e27}\u{0e31}\u{0e2a}\u{0e14}\u{0e35} MineShare";
            peer_routes::send_test_control(&id, ControlMsg::TextInput(text_value.into()));
            input.send(InputEvent::MouseMove { dx: 12, dy: 24 });
            input.send(InputEvent::Key {
                code: mineshare_input::KeyCode(14),
                down: true,
            });
            let (mut text, mut motion, mut key) = (false, false, false);
            while !(text && motion && key) {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "missing text={text},motion={motion},key={key}"
                );
                while let Some(event) = engine.poll() {
                    let v: serde_json::Value = serde_json::from_str(&event).unwrap();
                    text |= v["kind"] == "text" && v["text"] == text_value;
                    motion |= v["kind"] == "move";
                    key |= v["kind"] == "key" && v["code"] == 14;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            select_input_peer(None).unwrap();
            assert!(!connected_peers()[0].input_active);
            let mut encoder = mineshare_audio::codec::OpusEncoder::new(
                96000,
                mineshare_audio::StreamKind::SysOut,
            )
            .unwrap();
            let pcm: Vec<f32> = (0..1920).map(|i| ((i as f32) * 0.1).sin() * 0.2).collect();
            let mut heard = false;
            for seq in 0..15 {
                audio.send(CapturedAudio {
                    frame: AudioFrame {
                        stream: mineshare_audio::StreamKind::SysOut,
                        seq,
                        opus: encoder.encode(&pcm).unwrap(),
                    },
                    captured_at: std::time::Instant::now(),
                });
                tokio::time::sleep(Duration::from_millis(20)).await;
                if let Some(pcm) = engine.poll_audio() {
                    heard |= pcm.iter().any(|s| s.abs() > 0.01);
                }
            }
            assert!(heard, "audio stopped when input returned local");
            engine
                .command(&json!({"type":"pause","paused":true}).to_string())
                .unwrap();
            tokio::time::timeout(Duration::from_secs(3), session)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(connected_peers().is_empty());
        });
        drop(rt);
        drop(engine);
        crate::pairing::set_phase(crate::pairing::PairingPhase::None);
    }
}
