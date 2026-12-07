use super::*;
use std::{io::Write, net::TcpListener, sync::mpsc, thread};

const ID: &str = "MeloTest001";
const BOOTSTRAP: &str = r#"<script>ytcfg.set({"unrelated":1});ytcfg.set({"INNERTUBE_CLIENT_VERSION":"1.20261201.01.00","VISITOR_DATA":"synthetic-not-retained"});</script>"#;
fn row(id: &str, title: &str, time: &str) -> Value {
    json!({"musicResponsiveListItemRenderer": {
        "playlistItemData":{"videoId":id},
        "flexColumns":[
            {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":title}]}}},
            {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[
                {"text":"Original Artist","navigationEndpoint":{"browseEndpoint":{"browseId":"UCfixture","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},
                {"text":" • "},
                {"text":"Synthetic Album","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREfixture","browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ALBUM"}}}}},
                {"text":" • "},{"text":time}
            ]}}}
        ]
    }})
}
fn search_response() -> Value {
    json!({"contents":{"tabbedSearchResultsRenderer":{"tabs":[{"tabRenderer":{"content":{"sectionListRenderer":{"contents":[
        {"musicShelfRenderer":{"contents":[row(ID,"Original Synthetic Song","3:02"),row(ID,"Duplicate","3:02"),row("MeloTest002","Second","1:02:03")]}}
    ]}}}}]}}})
}
fn format(itag: u64, mime: &str, url: &str, bitrate: u64) -> Value {
    json!({"itag":itag,"mimeType":mime,"url":url,"bitrate":bitrate,"contentLength":"10000"})
}
fn player_response() -> Value {
    json!({
        "playabilityStatus":{"status":"OK"},
        "videoDetails":{"videoId":ID,"title":"Original Synthetic Song","author":"Original Artist","lengthSeconds":"182","isLiveContent":false},
        "streamingData":{"adaptiveFormats":[
            format(140,"audio/mp4; codecs=\"mp4a.40.2\"","https://r1.googlevideo.com/videoplayback?sig=synthetic-aac",256000),
            format(250,"audio/webm; codecs=\"opus\"","https://r1.googlevideo.com/videoplayback?sig=synthetic-low",70000),
            format(251,"audio/webm; codecs=\"opus\"","https://r1.googlevideo.com/videoplayback?sig=synthetic-high",160000)
        ]}
    })
}
// Each fixture owns its loopback listener. Deadline and blocking accepted sockets
// make failures bounded on Windows too; no environment/production URL override.
fn server(
    responses: Vec<(u16, Vec<u8>)>,
) -> (Client, mpsc::Receiver<String>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let (tx, rx) = mpsc::channel();
    let task = thread::spawn(move || {
        for (status, body) in responses {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "missing fixture request");
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            loop {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 16 * 1024);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let header = String::from_utf8(request.clone()).unwrap();
            let length = header
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|n| n.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            assert!(length < 16 * 1024);
            let at = request.len();
            request.resize(at + length, 0);
            socket.read_exact(&mut request[at..]).unwrap();
            tx.send(String::from_utf8(request).unwrap()).unwrap();
            let _ = write!(socket,"HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nLocation: https://must-not-follow.invalid/\r\nConnection: close\r\n\r\n",body.len());
            let _ = socket.write_all(&body);
        }
    });
    (
        Client::new(origin, Arc::new(Mutex::new(None)), Duration::from_secs(2)).unwrap(),
        rx,
        task,
    )
}
fn js(value: Value) -> (u16, Vec<u8>) {
    (200, serde_json::to_vec(&value).unwrap())
}

#[test]
fn bootstrap_only_caches_bounded_version_and_never_evaluates_scripts() {
    assert_eq!(bootstrap_version(BOOTSTRAP).unwrap(), "1.20261201.01.00");
    for invalid in [
        "<html>consent required</html>",
        "ytcfg.set(window.secret)",
        r#"ytcfg.set({"INNERTUBE_CLIENT_VERSION":"x\r\nCookie: value"})"#,
    ] {
        assert_eq!(bootstrap_version(invalid), Err(Error::Unsupported));
    }
    assert_eq!(
        bootstrap_version(&format!(
            "ytcfg.set({{\"INNERTUBE_CLIENT_VERSION\":\"{}\"}})",
            "1".repeat(65)
        )),
        Err(Error::Unsupported)
    );
}

#[test]
fn search_uses_one_anonymous_request_and_reuses_version_for_player() {
    let (client, requests, task) = server(vec![
        (200, BOOTSTRAP.as_bytes().to_vec()),
        js(search_response()),
        js(player_response()),
    ]);
    let rows = fallback(client.search("  Original song  ", 2), || {
        panic!("native search must not open vault/sidecar")
    })
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Original Synthetic Song");
    assert_eq!(rows[0].artist.as_deref(), Some("Original Artist"));
    assert_eq!(rows[0].album.as_deref(), Some("Synthetic Album"));
    assert_eq!(rows[0].duration_ms, Some(182000));
    assert_eq!(rows[1].duration_ms, Some(3723000));
    let player = client.player(ID).unwrap();
    let stream = fallback(audio(&player, ID), || {
        panic!("native stream must not open vault/sidecar")
    })
    .unwrap();
    assert_eq!(stream.format_id.as_deref(), Some("251"));
    assert_eq!(stream.audio_codec.as_deref(), Some("opus"));
    assert_eq!(stream.duration_ms, Some(182000));
    assert_eq!(
        metadata(&player, ID).unwrap().webpage_url,
        rows[0].webpage_url
    );
    task.join().unwrap();
    let requests: Vec<_> = requests.try_iter().collect();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].starts_with("GET / HTTP/1.1"));
    assert!(requests[1].starts_with("POST /youtubei/v1/search?prettyPrint=false HTTP/1.1"));
    let payload: Value =
        serde_json::from_str(requests[1].split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(payload["query"], "Original song");
    assert_eq!(payload["params"], "EgWKAQIIAQ==");
    assert_eq!(
        payload["context"]["client"]["clientVersion"],
        "1.20261201.01.00"
    );
    for request in requests {
        let lower = request.to_ascii_lowercase();
        assert!(
            !lower.contains("cookie:")
                && !lower.contains("authorization:")
                && !lower.contains("visitor")
                && !lower.contains("synthetic-not-retained")
        );
    }
}

#[test]
fn search_preserves_unknown_duration_and_rejects_non_tracks_and_unbounded_trees() {
    let mut value = search_response();
    let items = value.pointer_mut("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicShelfRenderer/contents").unwrap().as_array_mut().unwrap();
    items.insert(0,json!({"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"not-a-valid-video-id"},"flexColumns":[]}}));
    items.push(row("MeloTest003", "Unknown duration", "LIVE"));
    let rows = search_rows(&value, 20).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].duration_ms, None);
    assert_eq!(
        search_rows(
            &json!({"contents":{"musicShelfRenderer":{"contents":[]}}}),
            5
        ),
        Err(Error::Unsupported)
    );
    assert_eq!(
        search_rows(&json!({"contents":vec![Value::Null;32_001]}), 5),
        Err(Error::Unsupported)
    );
    let mut deep = Value::Null;
    for _ in 0..50 {
        deep = json!([deep]);
    }
    assert_eq!(
        search_rows(&json!({"contents":deep}), 5),
        Err(Error::Unsupported)
    );
    for raw in [
        "LIVE",
        "-1:00",
        "3:99",
        "99:00:00",
        "18446744073709551615:00",
        "0:00",
    ] {
        assert_eq!(duration(raw), None);
    }
}

#[test]
fn signed_and_throttled_formats_fall_back_without_guessing_or_leaking_tokens() {
    let mut value = player_response();
    let formats = value
        .pointer_mut("/streamingData/adaptiveFormats")
        .unwrap()
        .as_array_mut()
        .unwrap();
    // A higher bitrate video, non-default dub, or throttled URL must never win.
    formats.push(format(
        999,
        "video/webm; codecs=\"vp9, opus\"",
        "https://r1.googlevideo.com/videoplayback?sig=video",
        99999999,
    ));
    let mut dub = format(
        998,
        "audio/webm; codecs=\"opus\"",
        "https://r1.googlevideo.com/videoplayback?sig=dub",
        99999999,
    );
    dub["audioTrack"] = json!({"audioIsDefault":false});
    formats.push(dub);
    let mut surround = format(
        996,
        "audio/webm; codecs=\"opus\"",
        "https://r1.googlevideo.com/videoplayback?sig=surround",
        99999999,
    );
    surround["audioChannels"] = json!(6);
    formats.push(surround);
    let mut drm = format(
        995,
        "audio/mp4; codecs=\"mp4a.40.2\"",
        "https://r1.googlevideo.com/videoplayback?sig=drm",
        99999999,
    );
    drm["drmFamilies"] = json!(["synthetic-drm"]);
    formats.push(drm);
    formats.push(format(
        997,
        "audio/webm; codecs=\"opus\"",
        "https://r1.googlevideo.com/videoplayback?n=requires-js",
        99999999,
    ));
    assert_eq!(audio(&value, ID).unwrap().format_id.as_deref(), Some("251"));
    value["streamingData"]["adaptiveFormats"] = json!([
        {"itag":251,"mimeType":"audio/webm; codecs=\"opus\"","signatureCipher":"s=synthetic-do-not-expose&url=https://r1.googlevideo.com/videoplayback"},
        format(250,"audio/webm; codecs=\"opus\"","https://r1.googlevideo.com/videoplayback?n=requires-js",70000)
    ]);
    let mut calls = 0;
    let stream = fallback(audio(&value, ID), || {
        calls += 1;
        audio(&player_response(), ID).map_err(|e| e.to_string())
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(stream.format_id.as_deref(), Some("251"));
    let error = fallback(audio(&value, ID), || {
        Err("authenticated sidecar unavailable".into())
    })
    .unwrap_err();
    assert!(error.contains("integrity handling") && error.contains("fallback"));
    assert!(!error.contains("synthetic-do-not-expose") && !error.contains("requires-js"));
}

#[test]
fn stream_allowlist_rejects_credentials_spoofed_hosts_redirectors_and_n() {
    for url in [
        "http://r1.googlevideo.com/videoplayback",
        "https://googlevideo.com.evil.test/videoplayback",
        "https://evilgooglevideo.com/videoplayback",
        "https://user:secret@r1.googlevideo.com/videoplayback",
        "https://r1.googlevideo.com:444/videoplayback",
        "https://r1.googlevideo.com/redirect?url=elsewhere",
        "https://127.0.0.1/videoplayback",
        "https://r1.googlevideo.com/videoplayback?%6e=challenge",
        "https://r1.googlevideo.com/videoplayback#fragment",
    ] {
        assert!(!direct_url(url), "{url}");
    }
    let mut value = player_response();
    for format in value["streamingData"]["adaptiveFormats"]
        .as_array_mut()
        .unwrap()
    {
        format["contentLength"] = json!("536870913");
    }
    assert_eq!(audio(&value, ID), Err(Error::Challenge));
}

#[test]
fn validation_does_not_start_network_vault_or_fallback() {
    for (query, limit) in [("", 5), ("song", 0), ("song", 21), ("line\nbreak", 5)] {
        let mut called = false;
        let result = fallback(validate_search(query, limit), || {
            called = true;
            Ok(())
        });
        assert!(result.is_err());
        assert!(!called);
    }
    let paths = SidecarPaths::new("/missing".into(), "/missing".into());
    assert!(search(paths.clone(), &"x".repeat(2049), 5).is_err());
    for url in [
        "file:///etc/passwd",
        "https://evil.test/watch?v=MeloTest001",
        "https://user:password@music.youtube.com/watch?v=MeloTest001",
        "https://music.youtube.com/watch?v=bad",
    ] {
        assert_eq!(video_id(url), Err(Error::InvalidInput));
        assert!(resolve_audio(paths.clone(), url).is_err());
    }
    assert_eq!(
        video_id("https://youtu.be/MeloTest001?feature=share").unwrap(),
        ID
    );
}

#[test]
fn player_requires_echoed_identity_non_live_and_playability_before_binding() {
    for (key, value, expected) in [
        (
            "playabilityStatus",
            json!({"status":"LOGIN_REQUIRED","reason":"synthetic-private-response"}),
            Error::Challenge,
        ),
        (
            "videoDetails",
            json!({"videoId":"OtherTest01"}),
            Error::Unsupported,
        ),
        (
            "videoDetails",
            json!({"videoId":ID,"isLiveContent":true}),
            Error::Unsupported,
        ),
    ] {
        let mut response = player_response();
        response[key] = value;
        let (client, requests, task) =
            server(vec![(200, BOOTSTRAP.as_bytes().to_vec()), js(response)]);
        assert_eq!(client.player(ID), Err(expected));
        task.join().unwrap();
        assert_eq!(requests.try_iter().count(), 2);
    }
}

#[test]
fn http_errors_redirects_malformed_and_oversized_responses_trigger_one_fallback() {
    for (status, body, expected) in [
        (302, b"must not follow".to_vec(), Error::Http(302)),
        (429, b"synthetic-secret-response".to_vec(), Error::Http(429)),
        (200, b"not json".to_vec(), Error::Unsupported),
        (200, vec![b' '; MAX_BYTES + 1], Error::TooLarge),
    ] {
        let (client, requests, task) =
            server(vec![(200, BOOTSTRAP.as_bytes().to_vec()), (status, body)]);
        let result = client.search("Original song", 5);
        assert_eq!(result, Err(expected));
        let mut calls = 0;
        assert!(fallback(result, || {
            calls += 1;
            Ok(Vec::new())
        })
        .unwrap()
        .is_empty());
        assert_eq!(calls, 1);
        task.join().unwrap();
        assert_eq!(requests.try_iter().count(), 2);
    }
}

#[test]
fn expired_or_rejected_version_rebootstraps_on_next_operation() {
    let (client, requests, task) = server(vec![
        (200, BOOTSTRAP.as_bytes().to_vec()),
        (403, vec![]),
        (200, BOOTSTRAP.as_bytes().to_vec()),
        js(search_response()),
    ]);
    *client.config.lock().unwrap() = Some((Instant::now(), "1.0".into()));
    assert_eq!(client.search("Original", 1), Err(Error::Http(403)));
    assert!(client.config.lock().unwrap().is_none());
    assert_eq!(client.search("Original", 1).unwrap().len(), 1);
    task.join().unwrap();
    assert_eq!(requests.try_iter().count(), 4);
}

#[test]
fn slow_bootstrap_obeys_the_request_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = Client::new(
        format!("http://{}", listener.local_addr().unwrap()),
        Arc::new(Mutex::new(None)),
        Duration::from_millis(60),
    )
    .unwrap();
    listener.set_nonblocking(true).unwrap();
    let task = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match listener.accept() {
                Ok((_socket, _)) => {
                    thread::sleep(Duration::from_millis(200));
                    break;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                // Under load the client can time out before connecting. This is
                // still bounded; don't strand the fixture's thread in accept().
                _ => break,
            }
        }
    });
    assert_eq!(client.search("Original", 5), Err(Error::Network));
    task.join().unwrap();
}

#[cfg(unix)]
#[test]
fn challenge_really_invokes_existing_sidecar_with_external_deno() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("sidecars")).unwrap();
    let script = directory
        .path()
        .join("sidecars/yt-dlp-x86_64-unknown-linux-gnu");
    let runtime = directory
        .path()
        .join("sidecars/deno-x86_64-unknown-linux-gnu");
    std::fs::write(&runtime, b"synthetic-runtime-placeholder").unwrap();
    std::fs::write(&script,r##"#!/bin/sh
case " $* " in
  *" --js-runtimes deno:"*" --no-playlist --format bestaudio[acodec=opus]/bestaudio -- https://music.youtube.com/watch?v=MeloTest001 "*) ;;
  *) exit 2;;
esac
printf '%s' '{"url":"https://r1.googlevideo.com/videoplayback?sig=synthetic-sidecar","format_id":"251","ext":"webm","acodec":"opus","duration":182}'
"##).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (client, requests, task) = server(vec![
        (200, BOOTSTRAP.as_bytes().to_vec()),
        js(json!({"playabilityStatus":{"status":"LOGIN_REQUIRED"}})),
    ]);
    let paths = SidecarPaths::new(directory.path().into(), directory.path().into());
    // Deliberately anonymous synthetic fallback; this never opens an OS keyring.
    let stream = fallback(client.player(ID).and_then(|v| audio(&v, ID)), || {
        super::super::ytdlp::YtDlpClient::new(paths)
            .resolve_audio(&format!("{ORIGIN}/watch?v={ID}"))
            .map_err(|e| e.to_string())
    })
    .unwrap();
    assert_eq!(stream.audio_codec.as_deref(), Some("opus"));
    assert!(stream.url.ends_with("sig=synthetic-sidecar"));
    task.join().unwrap();
    assert_eq!(requests.try_iter().count(), 2);
}

#[test]
#[ignore = "explicit anonymous live YTM network probe, never part of offline CI"]
fn live_anonymous_probe() {
    assert_eq!(std::env::var("MELO_YTM_LIVE_PROBE").as_deref(), Ok("1"));
    let client = Client::production().unwrap();
    let started = Instant::now();
    let rows = client.search("Mozart piano", 5).unwrap();
    println!(
        "anonymous native search: {} rows / {} with durations / {} ms",
        rows.len(),
        rows.iter().filter(|r| r.duration_ms.is_some()).count(),
        started.elapsed().as_millis()
    );
    let id = rows[0].id.as_deref().unwrap();
    match client.player(id) {
        Ok(value) => println!(
            "anonymous native player: metadata={}, direct audio={}",
            metadata(&value, id).is_ok(),
            audio(&value, id).is_ok()
        ),
        Err(error) => {
            println!("anonymous native player: {error}; live audio acceptance remains pending")
        }
    }
    // No public response archive, account, cookies, signed URLs or payload logging.
}
