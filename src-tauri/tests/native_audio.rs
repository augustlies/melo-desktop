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
        wait(&player, load_id, |event| {
            matches!(event, PlayerEvent::Ready { .. })
        });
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
