//! Original, bounded parsers. Lyrics are text, never trusted HTML.
use super::{Line, Lyrics, Word, MAX_BYTES};
const MAX_TIME: u64 = 86_400_000;

pub fn parse(provider: &str, format: &str, content: &str) -> Result<Lyrics, String> {
    if content.len() > MAX_BYTES || content.trim().is_empty() {
        return Err("Lyrics are empty or exceed 1 MiB".into());
    }
    let mut lines = match format {
        "ttml" => ttml(content)?,
        "yrc" => yrc(content),
        "lrc" | "elrc" => lrc(content),
        "plain" => content
            .lines()
            .filter(|s| !s.trim().is_empty())
            .map(|s| Line {
                start_ms: None,
                end_ms: None,
                text: s.trim().into(),
                words: vec![],
                translation: None,
            })
            .collect(),
        _ => return Err("Unsupported lyrics format".into()),
    };
    if lines.is_empty()
        || lines.len() > 8000
        || lines.iter().map(|l| l.words.len()).sum::<usize>() > 40000
    {
        return Err("Lyrics contain no readable lines or too many timed elements".into());
    }
    lines.sort_by_key(|l| l.start_ms);
    for i in 0..lines.len() {
        if let Some(start) = lines[i].start_ms {
            let next = lines
                .get(i + 1)
                .and_then(|l| l.start_ms)
                .filter(|&t| t > start);
            let end = lines[i]
                .end_ms
                .or(next)
                .unwrap_or(start.saturating_add(8000));
            if start > MAX_TIME || end > MAX_TIME || end < start {
                return Err("Invalid lyrics timeline".into());
            }
            lines[i].end_ms = Some(end);
            let len = lines[i].words.len();
            for j in 0..len {
                let word_end = lines[i].words.get(j + 1).map(|w| w.start_ms).unwrap_or(end);
                let w = &mut lines[i].words[j];
                if w.end_ms == 0 {
                    w.end_ms = word_end.max(w.start_ms);
                }
                if w.start_ms < start || w.end_ms < w.start_ms || w.end_ms > end {
                    return Err("Word outside lyric line".into());
                }
            }
        }
    }
    Ok(Lyrics {
        provider: provider.into(),
        format: format.into(),
        lines,
    })
}
fn time(value: &str) -> Option<u64> {
    let value = value.trim();
    let n = if let Some(n) = value.strip_suffix("ms") {
        n.parse::<f64>().ok()?
    } else if let Some(n) = value.strip_suffix('s') {
        n.parse::<f64>().ok()? * 1000.0
    } else {
        let parts = value.split(':').collect::<Vec<_>>();
        if !(2..=3).contains(&parts.len()) {
            return None;
        }
        let mut seconds = 0.0;
        for p in parts {
            seconds = seconds * 60.0 + p.parse::<f64>().ok()?;
        }
        seconds * 1000.0
    };
    (n.is_finite() && n >= 0.0 && n <= MAX_TIME as f64).then_some(n.round() as u64)
}
fn bracket(value: &str) -> Option<(u64, &str)> {
    let end = value.strip_prefix('[')?.find(']')? + 1;
    Some((time(&value[1..end])?, &value[end + 1..]))
}
fn lrc(content: &str) -> Vec<Line> {
    let offset = content
        .lines()
        .find_map(|s| {
            s.trim()
                .strip_prefix("[offset:")?
                .strip_suffix(']')?
                .trim()
                .parse::<i64>()
                .ok()
        })
        .unwrap_or(0)
        .clamp(-(MAX_TIME as i64), MAX_TIME as i64);
    let shift = |t: u64| (t as i64 + offset).clamp(0, MAX_TIME as i64) as u64;
    let mut lines = Vec::new();
    for raw in content.lines() {
        let mut rest = raw.trim().trim_start_matches('\u{feff}');
        let mut stamps = Vec::new();
        while let Some((t, tail)) = bracket(rest) {
            stamps.push(t);
            rest = tail;
        }
        if stamps.is_empty() || rest.is_empty() {
            continue;
        }
        let mut words: Vec<Word> = Vec::new();
        let mut text = String::new();
        let mut tail = rest;
        let mut active = stamps[0];
        let mut enhanced = false;
        while let Some(open) = tail.find('<') {
            let marker = tail[open..]
                .find('>')
                .and_then(|close| Some((time(&tail[open + 1..open + close])?, close)));
            let Some((t, close)) = marker else {
                break;
            };
            enhanced = true;
            let prefix = &tail[..open];
            if !prefix.is_empty() {
                words.push(Word {
                    start_ms: shift(active),
                    end_ms: shift(t),
                    text: prefix.into(),
                });
                text.push_str(prefix);
            } else if let Some(word) = words.last_mut() {
                if word.end_ms == 0 {
                    word.end_ms = shift(t);
                }
            }
            active = t;
            tail = &tail[open + close + 1..];
        }
        if !tail.is_empty() {
            words.push(Word {
                start_ms: shift(active),
                end_ms: 0,
                text: tail.into(),
            });
            text.push_str(tail);
        }
        if !enhanced {
            words.clear();
            text = rest.into();
        }
        if text.is_empty() {
            continue;
        }
        for &stamp in &stamps {
            let delta = stamp as i64 - stamps[0] as i64;
            let shifted = |t: u64| (t as i64 + delta).max(0) as u64;
            let end = if tail.is_empty() {
                words.last().map(|w| shifted(w.end_ms)).filter(|&t| t > 0)
            } else {
                None
            };
            lines.push(Line {
                start_ms: Some(shift(stamp)),
                end_ms: end,
                text: text.clone(),
                words: words
                    .iter()
                    .map(|w| Word {
                        start_ms: shifted(w.start_ms),
                        end_ms: if w.end_ms > 0 { shifted(w.end_ms) } else { 0 },
                        text: w.text.clone(),
                    })
                    .collect(),
                translation: None,
            });
        }
    }
    lines
}
fn yrc(content: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in content.lines() {
        let Some((header, mut rest)) = raw.trim().strip_prefix('[').and_then(|s| s.split_once(']'))
        else {
            continue;
        };
        let Some((start, duration)) = header
            .split_once(',')
            .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
        else {
            continue;
        };
        let mut words = Vec::new();
        while let Some(tail) = rest.strip_prefix('(') {
            let Some((stamp, body)) = tail.split_once(')') else {
                break;
            };
            let values = stamp.split(',').collect::<Vec<_>>();
            if values.len() < 2 {
                break;
            }
            let (Ok(t), Ok(d)) = (values[0].parse::<u64>(), values[1].parse::<u64>()) else {
                break;
            };
            let next = body.find('(').unwrap_or(body.len());
            words.push(Word {
                start_ms: t,
                end_ms: t.saturating_add(d),
                text: body[..next].into(),
            });
            rest = &body[next..];
        }
        if !words.is_empty() {
            lines.push(Line {
                start_ms: Some(start),
                end_ms: Some(start.saturating_add(duration)),
                text: words.iter().map(|w| w.text.as_str()).collect(),
                words,
                translation: None,
            });
        }
    }
    lines
}
fn attr<'a>(node: roxmltree::Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == key)
        .map(|a| a.value())
}
fn translation(node: roxmltree::Node<'_, '_>) -> bool {
    attr(node, "role").is_some_and(|s| s.contains("translation") || s.contains("roman"))
}
fn bounds(
    node: roxmltree::Node<'_, '_>,
    parent_start: u64,
    parent_end: Option<u64>,
    absolute: bool,
) -> (u64, Option<u64>) {
    let start = attr(node, "begin")
        .and_then(time)
        .map(|t| t.saturating_add(if absolute { 0 } else { parent_start }))
        .unwrap_or(parent_start);
    let end = attr(node, "end")
        .and_then(time)
        .map(|t| t.saturating_add(if absolute { 0 } else { parent_start }))
        .or_else(|| {
            attr(node, "dur")
                .and_then(time)
                .map(|t| start.saturating_add(t))
        })
        .or(parent_end);
    (start, end)
}
fn ttml(content: &str) -> Result<Vec<Line>, String> {
    let doc =
        roxmltree::Document::parse(content).map_err(|_| "Invalid TTML XML (DTD is disabled)")?;
    // Apple/AMLL's itunes:timing profile uses document clocks even inside a timed p.
    let absolute = doc.root_element().attributes().any(|a| {
        a.name() == "timing"
            && a.namespace()
                .is_some_and(|ns| ns.contains("itunes") || ns.contains("music.apple.com"))
    });
    for node in doc.descendants().filter(|n| n.is_element()) {
        for key in ["begin", "end", "dur"] {
            if attr(node, key).is_some_and(|s| time(s).is_none()) {
                return Err("Unsupported or invalid TTML time expression".into());
            }
        }
        if attr(node, "timeContainer").is_some_and(|s| s != "par") {
            return Err("Sequential TTML containers are not supported".into());
        }
    }
    let mut lines = Vec::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
        let mut ancestors = p.ancestors().filter(|n| n.is_element()).collect::<Vec<_>>();
        ancestors.reverse();
        let (mut start, mut end) = (0, None);
        for n in ancestors {
            (start, end) = bounds(n, start, end, absolute);
        }
        let mut line = Line {
            start_ms: Some(start),
            end_ms: end,
            text: String::new(),
            words: vec![],
            translation: None,
        };
        for text in p.descendants().filter(|n| n.is_text()) {
            let value = text.text().unwrap_or("");
            if value.trim().is_empty() && value.contains('\n') {
                continue;
            }
            if text.ancestors().take_while(|n| *n != p).any(translation) {
                line.translation
                    .get_or_insert_with(String::new)
                    .push_str(value);
                continue;
            }
            line.text.push_str(value);
            let mut chain = text
                .ancestors()
                .take_while(|n| *n != p)
                .filter(|n| n.is_element())
                .collect::<Vec<_>>();
            chain.reverse();
            let (mut ws, mut we) = (start, end);
            let mut timed = false;
            for n in chain {
                timed |= attr(n, "begin").is_some();
                (ws, we) = bounds(n, ws, we, absolute);
            }
            if !value.is_empty() {
                if !timed {
                    ws = line
                        .words
                        .last()
                        .map(|w| w.end_ms)
                        .filter(|&t| t > 0)
                        .unwrap_or(start);
                    we = Some(ws);
                }
                line.words.push(Word {
                    start_ms: ws,
                    end_ms: we.unwrap_or(0),
                    text: value.into(),
                });
            }
        }
        if !p
            .descendants()
            .any(|n| n.has_tag_name("span") && attr(n, "begin").is_some())
        {
            line.words.clear();
        }
        if !line.text.trim().is_empty() {
            lines.push(line);
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lrc_offsets_repeated_lines_fractional_and_enhanced_words() {
        let l = parse("local", "elrc", "[offset:-100]\n[ar:Ignored]\n[00:01.20][00:05.200]<00:01.20>你<00:01.70>好<00:02.20>\n[00:08.5]世界").unwrap();
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[0].start_ms, Some(1100));
        assert_eq!(l.lines[0].words[0].end_ms, 1600);
        assert_eq!(l.lines[1].words[0].start_ms, 5100);
        assert_eq!(l.lines[0].text, "你好");
        assert_eq!(l.lines[0].words[1].end_ms, 2100);
        assert_eq!(l.lines[1].end_ms, Some(6100));
    }
    #[test]
    fn yrc_preserves_absolute_word_times_and_rejects_overflow() {
        let l = parse(
            "yrc",
            "yrc",
            "[1200,1000](1200,400,0)Hello (1600,600,0)world",
        )
        .unwrap();
        assert_eq!(l.lines[0].words[1].end_ms, 2200);
        assert!(parse("x", "yrc", "[18446744073709551615,10](1,2,0)x").is_err());
    }
    #[test]
    fn ttml_namespaces_entities_translations_relative_timing_and_dtd() {
        let xml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div><p begin="1s" end="3s"><span begin="0s" end="1s">你 &amp; </span><span begin="1s" dur="1s">我</span><span ttm:role="x-translation">You and I</span></p></div></body></tt>"#;
        let l = parse("ttml_word", "ttml", xml).unwrap();
        assert_eq!(l.lines[0].text, "你 & 我");
        assert_eq!(l.lines[0].translation.as_deref(), Some("You and I"));
        assert_eq!(l.lines[0].words[1].start_ms, 2000);
        assert_eq!(l.lines[0].words[1].end_ms, 3000);
        assert!(parse(
            "x",
            "ttml",
            "<!DOCTYPE tt [<!ENTITY x 'x'>]><tt><p>&x;</p></tt>"
        )
        .is_err());
        assert!(parse("x", "ttml", "<tt><p begin='NaNs'>x").is_err());
    }
    #[test]
    fn apple_ttml_document_clocks_spaces_and_invalid_timestamps() {
        let xml = r#"<tt xmlns:itunes="http://music.apple.com/lyric-ttml-internal" itunes:timing="Word"><body><p begin="00:10.000" end="00:12.000"><span begin="00:10.000" end="00:11.000">Hello</span> <span begin="00:11.000" end="00:12.000">world</span></p></body></tt>"#;
        let l = parse("ttml_word", "ttml", xml).unwrap();
        assert_eq!(l.lines[0].words[0].start_ms, 10000);
        assert_eq!(l.lines[0].words[2].end_ms, 12000);
        assert_eq!(
            l.lines[0]
                .words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<String>(),
            "Hello world"
        );
        assert!(parse("x", "ttml", "<tt><p begin='NaNs'>Invalid</p></tt>").is_err());
        assert_eq!(
            parse("local", "lrc", "[00:01]a < b").unwrap().lines[0].text,
            "a < b"
        );
    }
    #[test]
    fn plain_and_limits() {
        assert_eq!(
            parse("ytm", "plain", "Hello\nWorld").unwrap().lines[0].start_ms,
            None
        );
        assert!(parse("x", "plain", &"x".repeat(MAX_BYTES + 1)).is_err());
        assert!(parse("x", "lrc", "[artist:metadata only]").is_err());
    }
}
