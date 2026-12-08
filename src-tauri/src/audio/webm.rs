//! Original, bounded EBML metadata pass for Symphonia 0.6.1's missing
//! BlockGroup DiscardPadding propagation. A fixed lookahead batches nearby
//! headers; large payloads are skipped without a whole-container copy.
use std::{
    collections::BTreeMap,
    io::{BufReader, Read, Seek, SeekFrom},
};
use symphonia::core::io::MediaSource;

const SEGMENT: u32 = 0x18538067;
const CLUSTER: u32 = 0x1f43b675;
const GROUP: u32 = 0xa0;
const SIMPLE: u32 = 0xa3;
const BLOCK: u32 = 0xa1;
const PADDING: u32 = 0x75a2;
const MAX_ELEMENTS: usize = 1_000_000;
const MAX_PADDING: usize = 4096;
const SCAN_BUFFER_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct Padding {
    entries: BTreeMap<(u32, u64), (u64, u64)>,
}
impl Padding {
    pub fn frames(&self, track: u32, packet: u64) -> (usize, usize) {
        let (start, end) = self
            .entries
            .get(&(track, packet))
            .copied()
            .unwrap_or_default();
        // Matroska stores nanoseconds, Opus always outputs 48 kHz. Round to
        // nearest sample; do not use rounded timestamps or container Duration.
        let frames = |ns: u64| ((u128::from(ns) * 48_000 + 500_000_000) / 1_000_000_000) as usize;
        (frames(start), frames(end))
    }
}

struct Scan<'a, R> {
    source: BufReader<&'a mut R>,
    end: u64,
    elements: usize,
    counts: BTreeMap<u32, u64>,
    padding: Padding,
}
#[derive(Clone, Copy)]
struct Element {
    id: u32,
    end: u64,
    unknown: bool,
}
fn invalid() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "invalid or unsupported WebM padding metadata",
    )
}

/// Inspect seekable inputs with a known length. Restore the exact reader offset
/// even on failure; the decoder's loading worker owns this entire pass. Small
/// skips stay inside a bounded buffer instead of causing a Range per packet.
pub(super) fn inspect<R: MediaSource>(
    source: &mut R,
    cancelled: &dyn Fn() -> bool,
) -> std::io::Result<Padding> {
    if !source.is_seekable() {
        return Ok(Padding::default());
    }
    let initial = source.stream_position()?;
    let result = (|| {
        let mut magic = [0; 4];
        match source.read_exact(&mut magic) {
            Ok(()) if magic == [0x1a, 0x45, 0xdf, 0xa3] => (),
            Ok(()) => return Ok(Padding::default()),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok(Padding::default())
            }
            Err(error) => return Err(error),
        }
        source.seek(SeekFrom::Start(initial))?;
        let end = source.byte_len().ok_or_else(invalid)?;
        let mut scan = Scan {
            source: BufReader::with_capacity(SCAN_BUFFER_BYTES, source),
            end,
            elements: 0,
            counts: BTreeMap::new(),
            padding: Padding::default(),
        };
        while scan.position()? < end {
            if cancelled() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "audio decoding was superseded",
                ));
            }
            let element = scan.header(end)?;
            if element.id == SEGMENT {
                scan.segment(element.end, cancelled)?;
            } else {
                scan.skip(element)?;
            }
        }
        Ok(scan.padding)
    })();
    source.seek(SeekFrom::Start(initial))?;
    result
}
impl<R: MediaSource> Scan<'_, R> {
    fn position(&mut self) -> std::io::Result<u64> {
        self.source.stream_position()
    }
    fn seek(&mut self, target: u64) -> std::io::Result<()> {
        let delta = i128::from(target) - i128::from(self.position()?);
        if let Ok(delta) = i64::try_from(delta) {
            // BufReader::seek(Start) discards even a useful cached window.
            // seek_relative retains it for forward payload skips and the small
            // rewind at an unknown-size Cluster boundary.
            self.source.seek_relative(delta)?;
        } else {
            self.source.seek(SeekFrom::Start(target))?;
        }
        Ok(())
    }
    fn vint(&mut self, id: bool) -> std::io::Result<(u64, usize, bool)> {
        let mut first = [0];
        self.source.read_exact(&mut first)?;
        let length = first[0].leading_zeros() as usize + 1;
        if length > if id { 4 } else { 8 } {
            return Err(invalid());
        }
        let mut value = u64::from(if id {
            first[0]
        } else {
            first[0] & (0xff_u16 >> length) as u8
        });
        for _ in 1..length {
            let mut byte = [0];
            self.source.read_exact(&mut byte)?;
            value = value * 256 + u64::from(byte[0]);
        }
        Ok((value, length, !id && value == (1_u64 << (7 * length)) - 1))
    }
    fn header(&mut self, parent_end: u64) -> std::io::Result<Element> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(invalid());
        }
        let (id, _, _) = self.vint(true)?;
        let (size, _, unknown) = self.vint(false)?;
        let position = self.position()?;
        let end = if unknown {
            parent_end
        } else {
            position.checked_add(size).ok_or_else(invalid)?
        };
        if end > parent_end || end > self.end || position > end {
            return Err(invalid());
        }
        if unknown && id != u64::from(SEGMENT) && id != u64::from(CLUSTER) {
            return Err(invalid());
        }
        Ok(Element {
            id: id as u32,
            end,
            unknown,
        })
    }
    fn skip(&mut self, element: Element) -> std::io::Result<()> {
        self.seek(element.end)
    }
    fn segment(&mut self, end: u64, cancelled: &dyn Fn() -> bool) -> std::io::Result<()> {
        while self.position()? < end {
            if cancelled() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "audio decoding was superseded",
                ));
            }
            let element = self.header(end)?;
            if element.id == CLUSTER {
                self.cluster(element, cancelled)?;
            } else {
                self.skip(element)?;
            }
        }
        Ok(())
    }
    fn cluster(&mut self, cluster: Element, cancelled: &dyn Fn() -> bool) -> std::io::Result<()> {
        while self.position()? < cluster.end {
            if cancelled() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "audio decoding was superseded",
                ));
            }
            let start = self.position()?;
            let element = self.header(cluster.end)?;
            // Unknown-size clusters end at the next level-one element.
            if cluster.unknown
                && matches!(
                    element.id,
                    CLUSTER
                        | 0x114d9b74
                        | 0x1549a966
                        | 0x1654ae6b
                        | 0x1c53bb6b
                        | 0x1941a469
                        | 0x1043a770
                        | 0x1254c367
                )
            {
                self.seek(start)?;
                return Ok(());
            }
            match element.id {
                SIMPLE => {
                    let (track, frames) = self.block(element.end)?;
                    self.count(track, frames)?;
                }
                GROUP => self.group(element.end, cancelled)?,
                _ => (),
            }
            self.skip(element)?;
        }
        Ok(())
    }
    fn block(&mut self, end: u64) -> std::io::Result<(u32, u64)> {
        let (track, _, unknown) = self.vint(false)?;
        if unknown || track == 0 || track > u64::from(u32::MAX) {
            return Err(invalid());
        }
        let mut header = [0; 3];
        self.source.read_exact(&mut header)?;
        let frames = if header[2] & 6 == 0 {
            1
        } else {
            let mut count = [0];
            self.source.read_exact(&mut count)?;
            u64::from(count[0]) + 1
        };
        if self.position()? > end {
            return Err(invalid());
        }
        Ok((track as u32, frames))
    }
    fn count(&mut self, track: u32, frames: u64) -> std::io::Result<u64> {
        if !self.counts.contains_key(&track) && self.counts.len() >= 64 {
            return Err(invalid());
        }
        let count = self.counts.entry(track).or_default();
        let first = *count;
        *count = count.checked_add(frames).ok_or_else(invalid)?;
        Ok(first)
    }
    fn group(&mut self, end: u64, cancelled: &dyn Fn() -> bool) -> std::io::Result<()> {
        let mut block = None;
        let mut padding = None;
        while self.position()? < end {
            if cancelled() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "audio decoding was superseded",
                ));
            }
            let element = self.header(end)?;
            match element.id {
                BLOCK => {
                    if block.is_some() {
                        return Err(invalid());
                    }
                    block = Some(self.block(element.end)?);
                }
                PADDING => {
                    if padding.is_some() {
                        return Err(invalid());
                    }
                    let len = element.end - self.position()?;
                    if !(1..=8).contains(&len) {
                        return Err(invalid());
                    }
                    let mut bytes = [0; 8];
                    self.source.read_exact(&mut bytes[8 - len as usize..])?;
                    if bytes[8 - len as usize] & 0x80 != 0 {
                        bytes[..8 - len as usize].fill(0xff);
                    }
                    padding = Some(i64::from_be_bytes(bytes));
                }
                _ => (),
            }
            self.skip(element)?;
        }
        let (track, frames) = block.ok_or_else(invalid)?;
        let first = self.count(track, frames)?;
        if let Some(ns) = padding.filter(|ns| *ns != 0) {
            // A single Opus packet is at most 120ms. Reject impossible trims
            // instead of silently erasing music; preserve all laced packet counts.
            if ns.unsigned_abs() > 120_000_000 || self.padding.entries.len() >= MAX_PADDING {
                return Err(invalid());
            }
            let (packet, trim) = if ns > 0 {
                (first + frames - 1, (0, ns as u64))
            } else {
                (first, (ns.unsigned_abs(), 0))
            };
            self.padding.entries.insert((track, packet), trim);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Seek};

    struct MeasuredSource {
        inner: Cursor<Vec<u8>>,
        reads: usize,
        seeks: usize,
        bytes: usize,
    }
    impl Read for MeasuredSource {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            let read = self.inner.read(buffer)?;
            self.bytes += read;
            Ok(read)
        }
    }
    impl Seek for MeasuredSource {
        fn seek(&mut self, target: SeekFrom) -> std::io::Result<u64> {
            self.seeks += 1;
            self.inner.seek(target)
        }
        fn stream_position(&mut self) -> std::io::Result<u64> {
            Ok(self.inner.position())
        }
    }
    impl MediaSource for MeasuredSource {
        fn is_seekable(&self) -> bool {
            true
        }
        fn byte_len(&self) -> Option<u64> {
            Some(self.inner.get_ref().len() as u64)
        }
    }

    #[test]
    fn batches_small_packet_headers_but_skips_large_payloads_and_restores_offset() {
        let mut bytes = webm(&[0x1f, 0x43, 0xb6, 0x75, 0xff]);
        for _ in 0..10_000 {
            bytes.extend(element(&[SIMPLE as u8], &block(1, false)));
        }
        // Large Void must be skipped, never pulled into a whole-container copy.
        bytes.extend_from_slice(&[0xec, 0x10, 0x20, 0x00, 0x00]);
        bytes.resize(bytes.len() + 2 * 1024 * 1024, 0);
        bytes.extend(group(1, 3_500_000, true));
        let mut source = MeasuredSource {
            inner: Cursor::new([vec![42; 17], bytes].concat()),
            reads: 0,
            seeks: 0,
            bytes: 0,
        };
        source.inner.set_position(17);
        let padding = inspect(&mut source, &|| false).unwrap();
        assert_eq!(source.inner.position(), 17);
        assert_eq!(padding.frames(1, 10_002), (0, 168));
        assert_eq!(padding.frames(1, 9_999), (0, 0));
        assert!(
            source.seeks < 16,
            "{} underlying seeks for 10,000 packets",
            source.seeks
        );
        assert!(
            source.reads < 16,
            "{} underlying reads for 10,000 packets",
            source.reads
        );
        assert!(
            source.bytes < 256 * 1024,
            "large payload was read: {} bytes",
            source.bytes
        );
        println!(
            "WebM metadata scan: {} seeks / {} reads / {} bytes",
            source.seeks, source.reads, source.bytes
        );
    }

    #[test]
    fn cached_headers_still_observe_cancellation_without_extra_reads() {
        let mut bytes = webm(&[0x1f, 0x43, 0xb6, 0x75, 0xff]);
        for _ in 0..100 {
            bytes.extend(element(&[SIMPLE as u8], &block(1, false)));
        }
        let mut source = MeasuredSource {
            inner: Cursor::new(bytes),
            reads: 0,
            seeks: 0,
            bytes: 0,
        };
        let checks = std::cell::Cell::new(0);
        let error = inspect(&mut source, &|| {
            checks.set(checks.get() + 1);
            checks.get() == 20
        })
        .err()
        .unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(source.inner.position(), 0);
        assert_eq!(checks.get(), 20);
        assert_eq!(
            source.reads, 2,
            "cancel must be checked even within a cached buffer"
        );

        source.inner = Cursor::new(vec![1; 128 * 1024]);
        source.bytes = 0;
        assert!(inspect(&mut source, &|| false).unwrap().entries.is_empty());
        assert_eq!(source.bytes, 4, "non-WebM probing must stay small");
        assert_eq!(source.inner.position(), 0);
    }
    fn element(id: &[u8], data: &[u8]) -> Vec<u8> {
        assert!(data.len() < 127);
        [id, &[0x80 | data.len() as u8], data].concat()
    }
    fn block(track: u8, lace: bool) -> Vec<u8> {
        let mut bytes = vec![0x80 | track, 0, 0, if lace { 4 } else { 0 }];
        if lace {
            bytes.push(2);
        } // three fixed-size laced packets
        bytes.extend_from_slice(&[1, 2, 3]);
        bytes
    }
    fn group(track: u8, ns: i64, lace: bool) -> Vec<u8> {
        element(
            &[GROUP as u8],
            &[
                element(&[BLOCK as u8], &block(track, lace)),
                element(&[0x75, 0xa2], &ns.to_be_bytes()),
            ]
            .concat(),
        )
    }
    fn webm(clusters: &[u8]) -> Vec<u8> {
        [
            element(&[0x1a, 0x45, 0xdf, 0xa3], &[]),
            vec![0x18, 0x53, 0x80, 0x67, 0xff],
            clusters.to_vec(),
        ]
        .concat()
    }
    #[test]
    fn tracks_laced_packets_signed_padding_and_unknown_cluster_boundaries() {
        let first = [
            vec![0x1f, 0x43, 0xb6, 0x75, 0xff],
            element(&[SIMPLE as u8], &block(1, true)),
            group(2, 3_500_000, false),
        ]
        .concat();
        let second = element(
            &[0x1f, 0x43, 0xb6, 0x75],
            &[group(1, 3_500_000, true), group(1, -1_000_000, false)].concat(),
        );
        let mut source = Cursor::new(webm(&[first, second].concat()));
        let padding = inspect(&mut source, &|| false).unwrap();
        assert_eq!(source.position(), 0);
        assert_eq!(padding.frames(1, 5), (0, 168));
        assert_eq!(padding.frames(1, 6), (48, 0));
        assert_eq!(padding.frames(2, 0), (0, 168));
        assert_eq!(padding.frames(1, 0), (0, 0));
        assert_eq!(padding.frames(1, 4), (0, 0));
    }
    #[test]
    fn rejects_truncation_invalid_sizes_and_impossible_padding_without_panics() {
        let valid = webm(&element(
            &[0x1f, 0x43, 0xb6, 0x75],
            &group(1, 3_500_000, false),
        ));
        for end in 4..valid.len() {
            let mut source = Cursor::new(valid[..end].to_vec());
            let _ = inspect(&mut source, &|| false);
            assert_eq!(source.position(), 0);
        }
        for ns in [i64::MIN, i64::MAX, 120_000_001, -120_000_001] {
            let mut source = Cursor::new(webm(&element(
                &[0x1f, 0x43, 0xb6, 0x75],
                &group(1, ns, false),
            )));
            assert!(inspect(&mut source, &|| false).is_err());
            assert_eq!(source.position(), 0);
        }
        for bytes in [vec![0], vec![0xff], vec![0xa0, 0xff], vec![0xa0, 0x01]] {
            let mut source = Cursor::new(webm(&bytes));
            assert!(inspect(&mut source, &|| false).is_err());
        }
    }
    #[test]
    fn metadata_scan_is_cancellable_and_restores_reader_position() {
        let mut source = Cursor::new(webm(&element(
            &[0x1f, 0x43, 0xb6, 0x75],
            &group(1, 1, false),
        )));
        assert_eq!(
            inspect(&mut source, &|| true).err().unwrap().kind(),
            std::io::ErrorKind::Interrupted
        );
        assert_eq!(source.position(), 0);
        let mut source = Cursor::new(vec![1, 2, 3]);
        source.set_position(1);
        assert!(inspect(&mut source, &|| false).unwrap().entries.is_empty());
        assert_eq!(source.position(), 1);
    }
}
