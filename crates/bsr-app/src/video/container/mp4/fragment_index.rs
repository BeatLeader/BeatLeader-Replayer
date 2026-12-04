use super::box_types::{
    MEDIA, MEDIA_DATA, MEDIA_HEADER, MOVIE, MOVIE_EXTENDS, MOVIE_EXTENDS_HEADER, MOVIE_FRAGMENT,
    MOVIE_HEADER, SEGMENT_INDEX,
};
use super::boxes::{
    be_u16, be_u32, child, header_at, is_version_1, timescale, versioned_u64, BoxRange,
};
use super::fragments::{fragmented_track, read_movie_fragment, SampleDefaults};
use super::progressive::write_progressive;
use super::sample_entry::SampleEntry;
use super::{timed, TrackSample};
use crate::video::container::CodedSample;

const REFERENCED_SIZE_MASK: u32 = 0x7fff_ffff;

/// A fragmented MP4 indexed as its bytes arrive: the movie's one track, then each complete movie fragment and its media
/// data as a fragment.
#[derive(Default)]
pub(crate) struct FragmentIndex {
    next_box: usize,
    movie: Option<BoxRange>,
    track: Option<BoxRange>,
    defaults: SampleDefaults,
    timescale: f64,
    pub(crate) duration: f64,
    /// A movie without fragments.
    pub(crate) progressive: bool,
    fragment_awaiting_data: Option<BoxRange>,
    pub(crate) fragments: Vec<Fragment>,
    /// The segment index's subsegments: a far seek's range request.
    pub(crate) subsegments: Vec<Subsegment>,
    /// The file offset the indexed bytes start at (0: the file itself, else a range request's).
    pub(crate) buffer_offset: u64,
}

/// Times in s.
pub(crate) struct Fragment {
    pub(crate) start: f64,
    pub(crate) end: f64,
    samples: Vec<TrackSample>,
}

/// Times in s; `offset`: in the file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Subsegment {
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) offset: u64,
    pub(crate) size: u64,
}

impl FragmentIndex {
    /// The top-level boxes of `bytes` (all bytes so far) completed since the last call; Err: not an MP4 this reads.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<(), String> {
        loop {
            let at = self.next_box;
            if at + 8 > bytes.len() {
                return Ok(());
            }
            // a box running to the file's end is complete only at the end
            let Some((kind, Some(length), body)) = header_at(bytes, at) else {
                return Ok(());
            };
            if length < 8 {
                return Err(format!("a broken box at {at}"));
            }
            let end = at + usize::try_from(length).map_err(|_| "a box too long")?;
            if end > bytes.len() {
                return Ok(());
            }
            let complete = BoxRange {
                kind,
                start: at,
                body,
                end,
            };
            match kind {
                MOVIE => self.read_movie(bytes, complete)?,
                SEGMENT_INDEX if self.subsegments.is_empty() => {
                    self.read_segment_index(bytes, complete)
                }
                MOVIE_FRAGMENT => self.fragment_awaiting_data = Some(complete),
                MEDIA_DATA => self.add_fragment(bytes)?,
                _ => {}
            }
            self.next_box = end;
        }
    }

    fn read_movie(&mut self, bytes: &[u8], movie: BoxRange) -> Result<(), String> {
        let Some((track, defaults)) = fragmented_track(bytes, movie) else {
            self.progressive = true;
            return Ok(());
        };
        let media_header = child(
            bytes,
            child(bytes, track, MEDIA).ok_or("no mdia")?,
            MEDIA_HEADER,
        )
        .ok_or("no mdhd")?;
        self.timescale = f64::from(timescale(bytes, media_header).ok_or("no timescale")?.max(1));
        self.movie = Some(movie);
        self.track = Some(track);
        self.defaults = defaults;
        let movie_timescale = f64::from(
            child(bytes, movie, MOVIE_HEADER)
                .and_then(|header| timescale(bytes, header))
                .unwrap_or(1)
                .max(1),
        );
        if let Some(extends_header) = child(bytes, movie, MOVIE_EXTENDS)
            .and_then(|extends| child(bytes, extends, MOVIE_EXTENDS_HEADER))
        {
            let fragment_duration = versioned_u64(
                bytes,
                is_version_1(bytes, extends_header),
                extends_header.body + 4,
            );
            self.duration = fragment_duration.map_or(0.0, |d| d as f64 / movie_timescale);
        }
        Ok(())
    }

    /// Its references' offsets count from the index's end plus its first offset.
    fn read_segment_index(&mut self, bytes: &[u8], index: BoxRange) {
        let version_1 = is_version_1(bytes, index);
        let timescale = f64::from(be_u32(bytes, index.body + 8).unwrap_or(1).max(1));
        let earliest = versioned_u64(bytes, version_1, index.body + 12).unwrap_or(0);
        let first_offset = versioned_u64(
            bytes,
            version_1,
            index.body + if version_1 { 20 } else { 16 },
        )
        .unwrap_or(0);
        // after the earliest presentation time and the first offset, a reserved word, then the reference count
        let count_at = index.body + 12 + if version_1 { 16 } else { 8 } + 2;
        let count = be_u16(bytes, count_at).map_or(0, usize::from);
        let (mut time, mut offset) = (
            earliest,
            index.end as u64 + self.buffer_offset + first_offset,
        );
        for k in 0..count {
            let reference = count_at + 2 + 12 * k;
            let (Some(size), Some(duration)) =
                (be_u32(bytes, reference), be_u32(bytes, reference + 4))
            else {
                break;
            };
            let size = u64::from(size & REFERENCED_SIZE_MASK);
            self.subsegments.push(Subsegment {
                start: time as f64 / timescale,
                end: (time + u64::from(duration)) as f64 / timescale,
                offset,
                size,
            });
            time += u64::from(duration);
            offset += size;
        }
        if self.duration == 0.0 {
            self.duration = (time - earliest) as f64 / timescale;
        }
    }

    /// The fragment of the movie fragment before this media data; it starts at its decode time, else at the previous
    /// fragment's end.
    fn add_fragment(&mut self, bytes: &[u8]) -> Result<(), String> {
        let awaiting = self.fragment_awaiting_data.take();
        let (Some(fragment), Some(_)) = (awaiting, self.track) else {
            return Ok(());
        };
        let fragment = read_movie_fragment(bytes, fragment, self.defaults, self.buffer_offset)
            .ok_or_else(|| format!("a broken fragment at {}", fragment.start))?;
        let start = fragment.decode_time.map_or_else(
            || self.fragments.last().map_or(0.0, |f| f.end),
            |time| time as f64 / self.timescale,
        );
        let span: u64 = fragment.samples.iter().map(|s| u64::from(s.duration)).sum();
        self.fragments.push(Fragment {
            start,
            end: start + span as f64 / self.timescale,
            samples: fragment.samples,
        });
        Ok(())
    }

    /// An empty index for a range request's bytes (starting at file offset `offset`, on a movie fragment), with this
    /// file's movie and defaults.
    pub(crate) fn for_range(&self, offset: u64) -> FragmentIndex {
        FragmentIndex {
            next_box: 0,
            movie: self.movie,
            track: self.track,
            defaults: self.defaults,
            timescale: self.timescale,
            duration: self.duration,
            progressive: false,
            fragment_awaiting_data: None,
            fragments: Vec::new(),
            subsegments: Vec::new(),
            buffer_offset: offset,
        }
    }

    /// Fragment `k` as a progressive file (its times from 0): its samples from `data` (this index's bytes), the movie
    /// from `head` (the file's start).
    pub(crate) fn progressive_fragment(
        &self,
        head: &[u8],
        data: &[u8],
        k: usize,
    ) -> Option<Vec<u8>> {
        write_progressive(
            head,
            self.movie?,
            self.track?,
            &self.fragments.get(k)?.samples,
            data,
        )
    }

    /// The movie in `head`, the file's start.
    pub(crate) fn sample_entry(&self, head: &[u8]) -> Option<SampleEntry> {
        SampleEntry::read(head, self.track?)
    }

    /// Fragment `k`'s samples (offsets into this index's bytes), timed from its first decode time with `media_start`
    /// taken off the presentation times, as its progressive file plays them.
    pub(crate) fn fragment_samples(&self, k: usize, media_start: f64) -> Option<Vec<CodedSample>> {
        let fragment = self.fragments.get(k)?;
        Some(timed(&fragment.samples, self.timescale, media_start))
    }
}
