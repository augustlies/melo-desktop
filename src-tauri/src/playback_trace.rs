//! Opt-in development diagnostics. Only numeric identities and transport flags
//! are accepted; music metadata, paths, URLs and errors never enter this log.
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Observation {
    sequence: u32,
    stage: Stage,
    load_id: u64,
    queue_id: Option<u64>,
    after_id: Option<u64>,
    event_id: Option<u64>,
    from_id: Option<u64>,
    intent: u32,
    ready: bool,
    stopped: bool,
    playing: bool,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Select,
    Load,
    Queue,
    QueueRejected,
    Transition,
    TransitionRejected,
    Ready,
    Playing,
    Finished,
    Error,
    Seek,
    Media,
    MediaDeferred,
    Commit,
}

#[tauri::command]
pub(crate) fn player_observe(observation: Option<Observation>) -> bool {
    // Release builds never enable this, even if the environment flag is set.
    let enabled = cfg!(debug_assertions)
        && std::env::var_os("MELO_TRACE_PLAYBACK").as_deref() == Some(std::ffi::OsStr::new("1"));
    if enabled {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        if let Some(value) = observation {
            // Bounded per process; this is diagnostic evidence, not a clock.
            if COUNT.fetch_add(1, Ordering::Relaxed) < 512 {
                if let Ok(json) = serde_json::to_string(&value) {
                    eprintln!("MELO_PLAYBACK_TRACE {json}");
                }
            }
        }
    }
    enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_reject_metadata_and_unbounded_stage_text() {
        let mut value = serde_json::json!({
            "sequence": 1, "stage": "transition", "loadId": 10,
            "queueId": 20, "afterId": 10, "eventId": 20, "fromId": 10,
            "intent": 1, "ready": true, "stopped": false, "playing": true
        });
        assert!(serde_json::from_value::<Observation>(value.clone()).is_ok());
        value["path"] = serde_json::json!("synthetic-private-path");
        assert!(serde_json::from_value::<Observation>(value.clone()).is_err());
        value.as_object_mut().unwrap().remove("path");
        value["stage"] = serde_json::json!("arbitrary diagnostic payload");
        assert!(serde_json::from_value::<Observation>(value).is_err());
    }
}
