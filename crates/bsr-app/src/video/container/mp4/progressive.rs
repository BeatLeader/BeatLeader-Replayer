use super::box_types::{
    CHUNK_OFFSETS, CHUNK_OFFSETS_64, COMPOSITION_OFFSETS, DECODING_TIMES, FILE_TYPE, MEDIA,
    MEDIA_DATA, MEDIA_HEADER, MEDIA_INFORMATION, MOVIE, MOVIE_EXTENDS, MOVIE_FRAGMENT,
    MOVIE_HEADER, SAMPLES_PER_CHUNK, SAMPLE_DESCRIPTION, SAMPLE_SIZES, SAMPLE_TABLE, SYNC_SAMPLES,
    TRACK, TRACK_HEADER,
};
use super::boxes::{boxes, child, descendant, find, timescale, BoxRange};
use super::fragments::{fragmented_track, read_movie_fragment};
use super::writer::{counted_entries, full_box_body, put_box, rebuild, with_duration, Rewrite};
use super::TrackSample;

/// Major brand isom, minor version 0x200, compatible brands isom, iso2, avc1, mp41.
const PROGRESSIVE_BRANDS: &[u8] = b"isom\0\0\x02\0isomiso2avc1mp41";
const LARGE_BOX_HEADER: usize = 16;

/// The progressive form of a fragmented MP4 (its one track's samples in one media data); None when it is not one this
/// reads.
pub(crate) fn defragment(bytes: &[u8]) -> Option<Vec<u8>> {
    let top = boxes(bytes, 0, bytes.len())?;
    let movie = find(&top, MOVIE)?;
    let (track, defaults) = fragmented_track(bytes, movie)?;
    let mut samples = Vec::new();
    for fragment in top.iter().filter(|x| x.kind == MOVIE_FRAGMENT) {
        samples.extend(read_movie_fragment(bytes, *fragment, defaults, 0)?.samples);
    }
    write_progressive(bytes, movie, track, &samples, bytes)
}

/// A progressive file of `samples` with the movie's track (its sample description, edit list and handler kept) and
/// the durations filled in; `movie_bytes` holds the movie, `sample_bytes` the samples (the same bytes, or a range
/// request's).
pub(super) fn write_progressive(
    movie_bytes: &[u8],
    movie: BoxRange,
    track: BoxRange,
    samples: &[TrackSample],
    sample_bytes: &[u8],
) -> Option<Vec<u8>> {
    if samples.is_empty() {
        return None;
    }
    let tables = SampleTables::new(samples);
    let media_duration: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
    let track_timescale = timescale(
        movie_bytes,
        descendant(movie_bytes, track, &[MEDIA, MEDIA_HEADER])?,
    )?;
    let movie_timescale = timescale(movie_bytes, child(movie_bytes, movie, MOVIE_HEADER)?)?;
    let movie_duration = if track_timescale > 0 {
        media_duration * u64::from(movie_timescale) / u64::from(track_timescale)
    } else {
        0
    };
    let mut file_type = Vec::new();
    put_box(&mut file_type, FILE_TYPE, PROGRESSIVE_BRANDS);
    let movie_with = |chunk_offsets: &[u64]| {
        let rewrite = MovieRewrite {
            tables: &tables,
            media_duration,
            movie_duration,
            chunk_offsets,
        };
        rewrite.movie(movie_bytes, movie)
    };
    // the chunk offsets (one sample a chunk) point past the movie, whose length they don't change
    let movie_length = movie_with(&vec![0; samples.len()])?.len();
    let data_length: u64 = samples.iter().map(|s| u64::from(s.size)).sum();
    let mut chunk_offsets = Vec::with_capacity(samples.len());
    let mut at = (file_type.len() + movie_length + LARGE_BOX_HEADER) as u64;
    for sample in samples {
        chunk_offsets.push(at);
        at += u64::from(sample.size);
    }
    let movie_box = movie_with(&chunk_offsets)?;
    let mut out = Vec::with_capacity(
        file_type.len() + movie_box.len() + LARGE_BOX_HEADER + data_length as usize,
    );
    out.extend_from_slice(&file_type);
    out.extend_from_slice(&movie_box);
    // size 1: the 64-bit size follows the type
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&MEDIA_DATA);
    out.extend_from_slice(&(data_length + LARGE_BOX_HEADER as u64).to_be_bytes());
    for sample in samples {
        out.extend_from_slice(
            sample_bytes.get(sample.offset..sample.offset + sample.size as usize)?,
        );
    }
    Some(out)
}

/// The new sample table's payloads (after their version / flags).
struct SampleTables {
    decoding_times: Vec<u8>,
    /// Signed (version 1) when any is negative; None when all are 0.
    composition_offsets: Option<(bool, Vec<u8>)>,
    /// None when every sample is a keyframe.
    sync_samples: Option<Vec<u8>>,
    sample_sizes: Vec<u8>,
    samples_per_chunk: Vec<u8>,
}

impl SampleTables {
    fn new(samples: &[TrackSample]) -> SampleTables {
        let decoding_times = counted_entries(&run_lengths(samples.iter().map(|s| s.duration)));
        let composition_offsets = samples.iter().any(|s| s.composition_offset != 0).then(|| {
            let signed = samples.iter().any(|s| s.composition_offset < 0);
            let runs = run_lengths(samples.iter().map(|s| s.composition_offset as u32));
            (signed, counted_entries(&runs))
        });
        let keyframes: Vec<[u32; 1]> = samples
            .iter()
            .enumerate()
            .filter(|(_, s)| s.keyframe)
            .map(|(i, _)| [i as u32 + 1])
            .collect();
        let sync_samples = (keyframes.len() < samples.len()).then(|| counted_entries(&keyframes));
        let sizes: Vec<[u32; 1]> = samples.iter().map(|s| [s.size]).collect();
        // sample size 0: each sample's size follows
        let mut sample_sizes = 0u32.to_be_bytes().to_vec();
        sample_sizes.extend_from_slice(&counted_entries(&sizes));
        SampleTables {
            decoding_times,
            composition_offsets,
            sync_samples,
            sample_sizes,
            // from chunk 1: one sample a chunk, sample description 1
            samples_per_chunk: counted_entries(&[[1, 1, 1]]),
        }
    }

    /// The chunk offsets, then the composition offsets and sync samples.
    fn chunk_boxes(&self, chunk_offsets: &[u64]) -> Vec<u8> {
        let mut offsets = (chunk_offsets.len() as u32).to_be_bytes().to_vec();
        for offset in chunk_offsets {
            offsets.extend_from_slice(&offset.to_be_bytes());
        }
        let mut out = Vec::new();
        put_box(&mut out, CHUNK_OFFSETS_64, &full_box_body(0, 0, &offsets));
        if let Some((signed, composition_offsets)) = &self.composition_offsets {
            put_box(
                &mut out,
                COMPOSITION_OFFSETS,
                &full_box_body(u8::from(*signed), 0, composition_offsets),
            );
        }
        if let Some(sync_samples) = &self.sync_samples {
            put_box(&mut out, SYNC_SAMPLES, &full_box_body(0, 0, sync_samples));
        }
        out
    }
}

/// (count, value) for each run of equal values.
fn run_lengths(values: impl Iterator<Item = u32>) -> Vec<[u32; 2]> {
    let mut runs: Vec<[u32; 2]> = Vec::new();
    for value in values {
        match runs.last_mut() {
            Some(run) if run[1] == value => run[0] += 1,
            _ => runs.push([1, value]),
        }
    }
    runs
}

/// The movie box rewritten down to its sample tables; a container whose children cannot be read stays as it is.
struct MovieRewrite<'a> {
    tables: &'a SampleTables,
    media_duration: u64,
    movie_duration: u64,
    chunk_offsets: &'a [u64],
}

impl MovieRewrite<'_> {
    fn movie(&self, bytes: &[u8], movie: BoxRange) -> Option<Vec<u8>> {
        rebuild(bytes, movie, &mut |x| match x.kind {
            MOVIE_HEADER => Rewrite::Replace(with_duration(bytes, x, self.movie_duration)),
            MOVIE_EXTENDS => Rewrite::Drop,
            TRACK => Rewrite::rebuilt(self.track(bytes, x)),
            _ => Rewrite::Keep,
        })
    }

    fn track(&self, bytes: &[u8], track: BoxRange) -> Option<Vec<u8>> {
        rebuild(bytes, track, &mut |x| match x.kind {
            TRACK_HEADER => Rewrite::Replace(with_duration(bytes, x, self.movie_duration)),
            MEDIA => Rewrite::rebuilt(self.media(bytes, x)),
            _ => Rewrite::Keep,
        })
    }

    fn media(&self, bytes: &[u8], media: BoxRange) -> Option<Vec<u8>> {
        rebuild(bytes, media, &mut |x| match x.kind {
            MEDIA_HEADER => Rewrite::Replace(with_duration(bytes, x, self.media_duration)),
            MEDIA_INFORMATION => Rewrite::rebuilt(self.media_information(bytes, x)),
            _ => Rewrite::Keep,
        })
    }

    fn media_information(&self, bytes: &[u8], information: BoxRange) -> Option<Vec<u8>> {
        rebuild(bytes, information, &mut |x| match x.kind {
            SAMPLE_TABLE => Rewrite::rebuilt(self.sample_table(bytes, x)),
            _ => Rewrite::Keep,
        })
    }

    /// The old composition offsets and sync samples go: the new ones follow the chunk offsets.
    fn sample_table(&self, bytes: &[u8], table: BoxRange) -> Option<Vec<u8>> {
        let full_box = |kind, fields: &[u8]| {
            let mut out = Vec::new();
            put_box(&mut out, kind, &full_box_body(0, 0, fields));
            Rewrite::Replace(out)
        };
        rebuild(bytes, table, &mut |x| match x.kind {
            SAMPLE_DESCRIPTION => Rewrite::Keep,
            DECODING_TIMES => full_box(DECODING_TIMES, &self.tables.decoding_times),
            SAMPLES_PER_CHUNK => full_box(SAMPLES_PER_CHUNK, &self.tables.samples_per_chunk),
            SAMPLE_SIZES => full_box(SAMPLE_SIZES, &self.tables.sample_sizes),
            CHUNK_OFFSETS | CHUNK_OFFSETS_64 => {
                Rewrite::Replace(self.tables.chunk_boxes(self.chunk_offsets))
            }
            _ => Rewrite::Drop,
        })
    }
}
