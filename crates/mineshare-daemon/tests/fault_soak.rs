use std::net::Ipv4Addr;
use std::time::Duration;

use mineshare_audio::codec::{OpusDecoder, OpusEncoder, frames_lost};
use mineshare_audio::{FRAME_SAMPLES_INTERLEAVED, StreamKind};
use mineshare_daemon::events::{DaemonEvent, notify, subscribe};
use mineshare_net::pairing::{
    EncryptedSession, Initiator, Responder, TransportDomain, generate_static_key,
};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

#[test]
fn opus_plc_recovers_under_packet_loss_and_120ms_burst_stall() {
    let mut enc = OpusEncoder::new(64_000, StreamKind::SysOut).expect("opus encoder");
    let mut dec = OpusDecoder::new().expect("opus decoder");

    // Generate 150 frames (3.0 s @ 50 fps) of a 440 Hz stereo sine wave.
    let mut encoded_frames = Vec::with_capacity(150);
    for seq in 0..150u32 {
        let mut pcm = vec![0.0f32; FRAME_SAMPLES_INTERLEAVED];
        for i in 0..(FRAME_SAMPLES_INTERLEAVED / 2) {
            let t = (seq as usize * (FRAME_SAMPLES_INTERLEAVED / 2) + i) as f32 / 48_000.0;
            let sample = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.25;
            pcm[i * 2] = sample;
            pcm[i * 2 + 1] = sample;
        }
        let opus = enc.encode(&pcm).expect("encode");
        encoded_frames.push((seq, opus));
    }

    // Inject 15% packet loss + a 6-frame (120 ms) burst outage (seqs 60..66)
    // + a 2-packet reorder around seq 30.
    let mut delivered = Vec::new();
    let mut hold: Option<(u32, Vec<u8>)> = None;
    for (seq, pkt) in encoded_frames {
        if (60..66).contains(&seq) || (seq < 60 && seq % 7 == 3) {
            continue;
        }
        if seq == 30 {
            hold = Some((seq, pkt));
            continue;
        }
        delivered.push((seq, pkt));
        if seq == 32
            && let Some(prev) = hold.take()
        {
            delivered.push(prev);
        }
    }

    let mut last_seq: Option<u32> = None;
    let mut pcm_out = vec![0.0f32; FRAME_SAMPLES_INTERLEAVED];
    let mut decoded_count = 0usize;
    let mut plc_count = 0usize;

    for (seq, pkt) in delivered {
        let lost = frames_lost(last_seq, seq);
        if last_seq.is_some_and(|prev| seq <= prev) {
            // Reordered late packet: skip without corrupting state.
            continue;
        }
        for _ in 0..lost.min(6) {
            let n = dec.decode_plc(&mut pcm_out).expect("plc");
            assert_eq!(n, FRAME_SAMPLES_INTERLEAVED);
            assert!(pcm_out.iter().all(|s| s.is_finite()));
            plc_count += 1;
        }
        let n = dec.decode(&pkt, &mut pcm_out).expect("decode");
        assert_eq!(n, FRAME_SAMPLES_INTERLEAVED);
        assert!(pcm_out.iter().all(|s| s.is_finite()));
        decoded_count += 1;
        last_seq = Some(seq);
    }

    assert!(
        decoded_count > 120,
        "expected >120 decoded frames, got {decoded_count}"
    );
    assert!(
        plc_count >= 10,
        "expected PLC recovery frames, got {plc_count}"
    );

    // Final frames after the 120 ms stall must carry real signal energy.
    let rms = (pcm_out.iter().map(|s| s * s).sum::<f32>() / pcm_out.len() as f32).sqrt();
    assert!(
        rms > 0.05,
        "audio did not recover after burst stall: rms={rms}"
    );
}

#[tokio::test]
async fn encrypted_udp_survives_loss_reorder_and_burst_without_replay_lockout() {
    let init_key = generate_static_key().unwrap();
    let resp_key = generate_static_key().unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut resp = Responder::new(&resp_key.private).unwrap();
        EncryptedSession::from(resp.handshake(&mut stream).await.unwrap())
    });

    let mut client_stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let mut init = Initiator::new(&init_key.private).unwrap();
    let client_aead = EncryptedSession::from(init.handshake(&mut client_stream).await.unwrap());
    let server_aead = server.await.unwrap();

    let sender_sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let recv_sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let recv_addr = recv_sock.local_addr().unwrap();

    // Seal 200 datagrams, drop ~10%, reorder pairs, and verify every surviving
    // datagram decrypts cleanly through the sliding replay window.
    let mut packets = Vec::new();
    for seq in 0..200u64 {
        let payload = seq.to_le_bytes();
        let sealed = client_aead
            .seal_for(TransportDomain::Datagram, &payload)
            .unwrap();
        packets.push((seq, sealed));
    }

    // Reorder every 10th/11th packet, drop every 13th packet.
    let mut i = 0;
    let mut sent = 0usize;
    while i < packets.len() {
        if i % 13 == 5 {
            i += 1;
            continue;
        }
        if i % 10 == 2 && i + 1 < packets.len() {
            sender_sock
                .send_to(&packets[i + 1].1, recv_addr)
                .await
                .unwrap();
            sender_sock.send_to(&packets[i].1, recv_addr).await.unwrap();
            sent += 2;
            i += 2;
        } else {
            sender_sock.send_to(&packets[i].1, recv_addr).await.unwrap();
            sent += 1;
            i += 1;
        }
    }

    let mut buf = [0u8; 256];
    let mut opened = 0usize;
    for _ in 0..sent {
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), recv_sock.recv_from(&mut buf))
            .await
            .expect("udp packet timeout")
            .unwrap();
        let plain = server_aead
            .open_for(TransportDomain::Datagram, &buf[..n])
            .expect("reordered datagram within replay window must decrypt");
        assert_eq!(plain.len(), 8);
        opened += 1;
    }
    assert_eq!(opened, sent);
    assert!(opened >= 170);
}

#[test]
fn daemon_event_bus_handles_burst_without_blocking() {
    let mut rx = subscribe();
    for _ in 0..64 {
        notify(DaemonEvent::Transfers);
    }
    let mut count = 0usize;
    while rx.try_recv().is_ok() {
        count += 1;
    }
    assert!(count > 0);
}
