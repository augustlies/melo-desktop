//! Opt-in integration test. The driver owns a private PulseAudio null sink;
//! ordinary cargo test never opens a user's audio device.
use melo_desktop_lib::audio::engine::{PlayerCommand, PlayerEvent, PlayerHandle};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn wait(
    player: &PlayerHandle,
    load_id: u64,
    expected: impl Fn(&PlayerEvent) -> bool,
) -> PlayerEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(notification) = player.try_event() {
            assert_eq!(notification.request_id, load_id, "stale track event");
            assert!(
                !matches!(notification.event, PlayerEvent::Error(_)),
                "engine error: {:?}",
                notification.event
            );
            if expected(&notification.event) {
                return notification.event;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for playback event"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio null sink from pnpm test:audio"]
fn native_cpal_flac_mp3_ogg_webm_play_pause_seek_switch_and_finish() {
    assert_eq!(
        std::env::var("MELO_TEST_AUDIO_ISOLATED").as_deref(),
        Ok("1")
    );
    let player = PlayerHandle::spawn();
    for (index, name) in ["tone.flac", "tone.mp3", "tone.opus", "tone.webm"]
        .iter()
        .enumerate()
    {
        let load_id = index as u64 + 1;
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        player.send(load_id, PlayerCommand::Load(path)).unwrap();
        let ready = wait(&player, load_id, |event| {
            matches!(event, PlayerEvent::Ready { .. })
        });
        assert!(
            matches!(ready, PlayerEvent::Ready { duration_ms: 250 }),
            "{name}: {ready:?}"
        );
        player.send(100, PlayerCommand::Play).unwrap();
        wait(&player, load_id, |event| {
            *event == PlayerEvent::Playing(true)
        });
        thread::sleep(Duration::from_millis(80));
        player.send(101, PlayerCommand::Pause).unwrap();
        wait(&player, load_id, |event| {
            *event == PlayerEvent::Playing(false)
        });
        player.send(102, PlayerCommand::SeekMs(100)).unwrap();
        wait(&player, load_id, |event| {
            *event == PlayerEvent::PositionMs(100)
        });
        player.send(103, PlayerCommand::Play).unwrap();
        wait(&player, load_id, |event| *event == PlayerEvent::Finished);
        println!("PASS: {name}: native CPAL play/pause/seek/finish (load {load_id})");
    }
}

fn dc_wav(path: &std::path::Path, value: i16, frames: u32) {
    use std::io::Write;
    let mut file = std::fs::File::create(path).unwrap();
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + frames * 2).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16_u32.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&48000_u32.to_le_bytes()).unwrap();
    file.write_all(&96000_u32.to_le_bytes()).unwrap();
    file.write_all(&2_u16.to_le_bytes()).unwrap();
    file.write_all(&16_u16.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&(frames * 2).to_le_bytes()).unwrap();
    file.write_all(&value.to_le_bytes().repeat(frames as usize))
        .unwrap();
}

#[test]
#[ignore = "requires the isolated PulseAudio null sink from pnpm test:audio"]
fn native_gapless_preserves_one_cpal_stream_and_load_identity() {
    use melo_desktop_lib::audio::{dsp::Normalization, engine::NextTrack};
    assert_eq!(
        std::env::var("MELO_TEST_AUDIO_ISOLATED").as_deref(),
        Ok("1")
    );
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("positive.wav");
    let next = dir.path().join("negative.wav");
    dc_wav(&first, 6554, 48000);
    dc_wav(&next, -9830, 48000);
    let player = PlayerHandle::spawn();
    player
        .send(100, PlayerCommand::Normalize(Normalization::Off))
        .unwrap();
    player.send(101, PlayerCommand::Load(first)).unwrap();
    wait(&player, 101, |e| {
        matches!(e, PlayerEvent::Ready { duration_ms: 1000 })
    });
    player
        .send(
            102,
            PlayerCommand::QueueNext(NextTrack {
                request_id: 102,
                after_id: 101,
                path: next,
                track_id: None,
                origin: "playlist".into(),
            }),
        )
        .unwrap();
    wait(&player, 101, |e| {
        matches!(e, PlayerEvent::NextReady { next_id: 102 })
    });
    player.send(103, PlayerCommand::Play).unwrap();
    wait(&player, 101, |e| *e == PlayerEvent::Playing(true));
    // No pause or finish notification is allowed before the next identity starts.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(n) = player.try_event() {
            if let PlayerEvent::Transition {
                from_request_id, ..
            } = n.event
            {
                assert_eq!(n.request_id, 102);
                assert_eq!(from_request_id, 101);
                break;
            }
            assert_eq!(n.request_id, 101);
            assert!(
                !matches!(
                    n.event,
                    PlayerEvent::Finished | PlayerEvent::Playing(false) | PlayerEvent::Error(_)
                ),
                "{n:?}"
            );
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    wait(&player, 102, |e| *e == PlayerEvent::Finished);
    println!("PASS: native gapless +0.2 → -0.3 DC probe; 48,000 + 48,000 frames in one CPAL stream, identities 101 → 102");
}

#[test]
#[ignore = "requires the isolated PulseAudio null sink from pnpm test:audio"]
fn native_volume_changes_real_pcm_without_reloading_or_unmuting_early() {
    use melo_desktop_lib::audio::dsp::{Normalization, Volume};
    assert_eq!(
        std::env::var("MELO_TEST_AUDIO_ISOLATED").as_deref(),
        Ok("1")
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("volume.wav");
    dc_wav(&path, 13107, 48000 * 7); // Original constant +0.4 PCM probe.
    let player = PlayerHandle::spawn();
    player
        .send(100, PlayerCommand::Normalize(Normalization::Off))
        .unwrap();
    player
        .send(101, PlayerCommand::Volume(Volume::new(50, false).unwrap()))
        .unwrap();
    player.send(102, PlayerCommand::Load(path)).unwrap();
    wait(&player, 102, |e| matches!(e, PlayerEvent::Ready { .. }));
    player.send(103, PlayerCommand::Play).unwrap();
    wait(&player, 102, |e| *e == PlayerEvent::Playing(true));
    for (id, level, muted, milliseconds) in [
        (104, 50, false, 800),
        (105, 25, false, 800),
        (106, 25, true, 800),
        (107, 50, true, 500),
        (108, 50, false, 800),
        (109, 100, false, 800),
    ] {
        player
            .send(
                id,
                PlayerCommand::Volume(Volume::new(level, muted).unwrap()),
            )
            .unwrap();
        let until = Instant::now() + Duration::from_millis(milliseconds);
        while Instant::now() < until {
            while let Ok(n) = player.try_event() {
                assert_eq!(n.request_id, 102);
                assert!(
                    !matches!(
                        n.event,
                        PlayerEvent::Error(_) | PlayerEvent::Playing(false) | PlayerEvent::Finished
                    ),
                    "{n:?}"
                );
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
    player.send(110, PlayerCommand::Stop).unwrap();
    wait(&player, 102, |e| *e == PlayerEvent::Playing(false));
    println!("PASS: real CPAL volume 50 → 25 → mute → change while muted → unmute 50 → 100; load identity stays 102");
}
