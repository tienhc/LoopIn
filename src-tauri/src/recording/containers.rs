use super::disk;
use crate::ipc::{ErrorKey, MediaMime, Result};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};
use symphonia::{
    core::{
        codecs::{
            CODEC_TYPE_AAC, CODEC_TYPE_MP3, CODEC_TYPE_NULL, CODEC_TYPE_OPUS, CODEC_TYPE_VORBIS,
        },
        errors::Error as ProbeError,
        formats::FormatOptions,
        io::MediaSourceStream,
        meta::MetadataOptions,
        probe::Hint,
    },
    default::get_probe,
};

const EBML: u32 = 0x1A45DFA3;
const SEGMENT: u32 = 0x18538067;
const INFO: u32 = 0x1549A966;
const TRACKS: u32 = 0x1654AE6B;
const CLUSTER: u32 = 0x1F43B675;
const CUES: u32 = 0x1C53BB6B;

#[derive(Clone, Copy)]
struct Element {
    id: u32,
    start: u64,
    data: u64,
    end: u64,
    complete: bool,
}

fn vint(input: &mut impl Read, keep_marker: bool) -> io::Result<(u64, bool)> {
    let mut first = [0];
    input.read_exact(&mut first)?;
    let width = first[0].leading_zeros() + 1;
    if width > 8 || keep_marker && width > 4 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mask = 0xffu8 >> width.min(7);
    let mask = if width == 8 { 0 } else { mask };
    let mut number = u64::from(if keep_marker {
        first[0]
    } else {
        first[0] & mask
    });
    for _ in 1..width {
        input.read_exact(&mut first)?;
        number = (number << 8) | u64::from(first[0]);
    }
    Ok((number, !keep_marker && number == (1u64 << (7 * width)) - 1))
}

fn element<R: Read + Seek>(input: &mut R, limit: u64) -> io::Result<Option<Element>> {
    let start = input.stream_position()?;
    if start >= limit {
        return Ok(None);
    }
    let (id, _) = vint(input, true)?;
    let (size, unknown) = vint(input, false)?;
    let data = input.stream_position()?;
    if data > limit {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let end = if unknown {
        limit
    } else {
        data.saturating_add(size)
    };
    Ok(Some(Element {
        id: id as u32,
        start,
        data,
        end: end.min(limit),
        complete: !unknown && end <= limit,
    }))
}

fn header(out: &mut impl Write, id: u32, size: u64) -> io::Result<()> {
    let bytes = id.to_be_bytes();
    out.write_all(&bytes[(id.leading_zeros() / 8) as usize..])?;
    let width = (1..=8)
        .find(|width| size < (1 << (7 * width)) - 1)
        .ok_or(io::ErrorKind::InvalidData)?;
    out.write_all(&(size | (1 << (7 * width))).to_be_bytes()[8 - width..])
}

fn field(out: &mut impl Write, id: u32, bytes: &[u8]) -> io::Result<()> {
    header(out, id, bytes.len() as u64)?;
    out.write_all(bytes)
}

fn integer(input: &mut impl Read, size: u64) -> io::Result<u64> {
    if !(1..=8).contains(&size) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = [0u8; 8];
    input.read_exact(&mut bytes[8 - size as usize..])?;
    Ok(u64::from_be_bytes(bytes))
}

fn jump(input: &mut impl Seek, offset: u64) -> io::Result<()> {
    input.seek(SeekFrom::Start(offset)).map(|_| ())
}

fn copy_range(
    input: &mut (impl Read + Seek),
    out: &mut impl Write,
    start: u64,
    end: u64,
) -> io::Result<()> {
    jump(input, start)?;
    if io::copy(&mut input.take(end - start), out)? != end - start {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn webm_header(input: &mut (impl Read + Seek), limit: u64) -> io::Result<(Element, Element)> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let ebml = element(input, limit)?
        .filter(|e| e.id == EBML && e.complete)
        .ok_or_else(invalid)?;
    let mut webm = false;
    while let Some(child) = element(input, ebml.end)? {
        if child.id == 0x4282 && child.end - child.data == 4 {
            let mut name = [0; 4];
            input.read_exact(&mut name)?;
            webm = name == *b"webm";
        }
        jump(input, child.end)?;
    }
    if !webm {
        return Err(invalid());
    }
    let segment = element(input, limit)?
        .filter(|e| e.id == SEGMENT)
        .ok_or_else(invalid)?;
    Ok((ebml, segment))
}

fn tracks(input: &mut (impl Read + Seek), master: Element) -> io::Result<(Option<u64>, bool)> {
    let mut video = None;
    let mut audio = false;
    while let Some(entry) = element(input, master.end)? {
        if entry.id == 0xAE && entry.complete {
            let (mut number, mut kind) = (0, 0);
            while let Some(child) = element(input, entry.end)? {
                match child.id {
                    0xD7 => number = integer(input, child.end - child.data)?,
                    0x83 => kind = integer(input, child.end - child.data)?,
                    _ => {}
                }
                jump(input, child.end)?;
            }
            if kind == 1 && number > 0 {
                video = Some(number);
            }
            audio |= kind == 2 && number > 0;
        }
        jump(input, entry.end)?;
    }
    Ok((video, audio))
}

pub fn repair_wav(path: &Path, bytes: u64) -> Result<u64> {
    let mut file = disk(OpenOptions::new().read(true).write(true).open(path))?;
    let mut wav = [0u8; 44];
    disk(file.read_exact(&mut wav))?;
    if &wav[..4] != b"RIFF"
        || &wav[8..36] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0"
        || &wav[36..40] != b"data"
    {
        return Err(ErrorKey::UnsupportedMedia.into());
    }
    let data = bytes.checked_sub(44).ok_or(ErrorKey::UnsupportedMedia)? & !1;
    let size = data.checked_add(36)
        .and_then(|size| u32::try_from(size).ok()).ok_or(ErrorKey::UnsupportedMedia)?;
    if bytes > disk(file.metadata())?.len() {
        return Err(ErrorKey::DiskIo.into());
    }
    disk(file.set_len(data + 44))?;
    disk(jump(&mut file, 4).and_then(|()| file.write_all(&size.to_le_bytes())))?;
    disk(jump(&mut file, 40).and_then(|()| file.write_all(&(data as u32).to_le_bytes())))?;
    disk(file.sync_all())?;
    Ok(data * 1000 / 96_000)
}

pub fn audio_duration(mut input: File, mime: MediaMime) -> Result<u64> {
    let invalid = || ErrorKey::UnsupportedMedia.into();
    let length = disk(input.metadata())?.len();
    let mut magic = [0u8; 12];
    input
        .read_exact(&mut magic)
        .map_err(|_| ErrorKey::UnsupportedMedia)?;
    disk(jump(&mut input, 0))?;
    let ext = match mime {
        MediaMime::AudioWav if &magic[..4] == b"RIFF" && &magic[8..] == b"WAVE" => "wav",
        MediaMime::AudioMp4 if &magic[4..8] == b"ftyp" => "m4a",
        MediaMime::AudioMpeg
            if magic.starts_with(b"ID3") || magic[0] == 0xff && magic[1] & 0xe0 == 0xe0 =>
        {
            "mp3"
        }
        MediaMime::AudioWebm if magic.starts_with(&EBML.to_be_bytes()) => {
            let (_, segment) =
                webm_header(&mut input, length).map_err(|_| ErrorKey::UnsupportedMedia)?;
            let mut audio_only = false;
            while let Some(child) =
                element(&mut input, segment.end).map_err(|_| ErrorKey::UnsupportedMedia)?
            {
                if child.id == TRACKS {
                    let (video, audio) =
                        tracks(&mut input, child).map_err(|_| ErrorKey::UnsupportedMedia)?;
                    audio_only = audio && video.is_none();
                    break;
                }
                disk(jump(&mut input, child.end))?;
            }
            if !audio_only {
                return Err(invalid());
            }
            "webm"
        }
        _ => return Err(invalid()),
    };
    disk(jump(&mut input, 0))?;
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = get_probe()
        .format(
            &hint,
            MediaSourceStream::new(Box::new(input), Default::default()),
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| ErrorKey::UnsupportedMedia)?
        .format;
    let track = format.default_track().ok_or_else(invalid)?;
    let params = &track.codec_params;
    let valid = match mime {
        MediaMime::AudioMpeg => params.codec == CODEC_TYPE_MP3,
        MediaMime::AudioWebm => matches!(params.codec, CODEC_TYPE_OPUS | CODEC_TYPE_VORBIS),
        MediaMime::AudioMp4 => {
            params.codec == CODEC_TYPE_AAC
                && format
                    .tracks()
                    .iter()
                    .all(|t| t.codec_params.codec == CODEC_TYPE_AAC)
        }
        MediaMime::AudioWav => params.codec != CODEC_TYPE_NULL,
        _ => false,
    };
    if !valid {
        return Err(invalid());
    }
    let time = params.time_base.ok_or_else(invalid)?;
    let id = track.id;
    let mut last = 0;
    loop {
        match format.next_packet() {
            Ok(packet) if packet.track_id() == id => {
                last = last.max(packet.ts().saturating_add(packet.dur()));
            }
            Ok(_) => {}
            Err(ProbeError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err(invalid()),
        }
    }
    let duration = time.calc_time(last);
    let duration = duration
        .seconds
        .saturating_mul(1000)
        .saturating_add((duration.frac * 1000.0).round() as u64);
    if duration == 0 {
        return Err(ErrorKey::EmptyRecording.into());
    }
    Ok(duration)
}

fn write_seek(out: &mut impl Write, target: u32, position: u64) -> io::Result<()> {
    header(out, 0x4dbb, 18)?;
    field(out, 0x53ab, &target.to_be_bytes())?;
    field(out, 0x53ac, &position.to_be_bytes())
}

fn write_cue(
    out: &mut impl Write,
    ts: u64,
    track: u64,
    position: u64,
    relative: u64,
) -> io::Result<()> {
    header(out, 0xbb, 42)?;
    field(out, 0xb3, &ts.to_be_bytes())?;
    header(out, 0xb7, 30)?;
    field(out, 0xf7, &track.to_be_bytes())?;
    field(out, 0xf1, &position.to_be_bytes())?;
    field(out, 0xf0, &relative.to_be_bytes())
}

fn block_info(
    input: &mut (impl Read + Seek),
    element_info: Element,
) -> io::Result<Option<(u64, i16, bool)>> {
    let block = match element_info.id {
        0xa3 => Some((element_info, true)),
        0xa0 => {
            let mut block = None;
            let mut independent = true;
            while let Some(child) = element(input, element_info.end)? {
                if child.id == 0xa1 && child.complete {
                    block = Some(child);
                }
                if child.id == 0xfb {
                    independent = false;
                }
                jump(input, child.end)?;
            }
            block.map(|block| (block, independent))
        }
        _ => None,
    };
    let Some((block, independent)) = block else {
        return Ok(None);
    };
    jump(input, block.data)?;
    let (track, _) = vint(input, false)?;
    let mut prefix = [0; 3];
    input.read_exact(&mut prefix)?;
    if input.stream_position()? > block.end {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let key = independent && (block.id != 0xa3 || prefix[2] & 0x80 != 0);
    Ok(Some((
        track,
        i16::from_be_bytes([prefix[0], prefix[1]]),
        key,
    )))
}

// Rewrite the MediaRecorder stream as a seekable WebM. Copy complete blocks and
// build cues from video keyframes, including keyframes inside a live cluster.
fn remux(source: File, target: File, limit: u64) -> io::Result<u64> {
    let mut input = BufReader::new(source);
    let mut out = BufWriter::new(target);
    let (ebml, segment) = webm_header(&mut input, limit)?;
    copy_range(&mut input, &mut out, ebml.start, ebml.end)?;
    out.write_all(&SEGMENT.to_be_bytes())?;
    out.write_all(&[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])?;
    let base = out.stream_position()?;
    header(&mut out, 0x114d9b74, 63)?;
    for target in [INFO, TRACKS, CUES] {
        write_seek(&mut out, target, 0)?;
    }

    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut scale = 1_000_000;
    let (mut info_position, mut tracks_position, mut duration_position) = (None, None, None);
    let (mut video, mut audio) = (None, false);
    let mut last_video = None;
    let mut cue_count = 0u64;

    // Cues use a separate bounded-memory spool. It is removed automatically
    // even if the process dies, by the temporary file's Windows delete flag.
    let mut cues = tempfile::tempfile()?;
    jump(&mut input, segment.data)?;
    while let Some(item) = trailing_element(&mut input, segment.end)? {
        let mut next = item.end;
        match item.id {
            INFO if item.complete && info_position.is_none() => {
                info_position = Some(out.stream_position()? - base);
                let mut info = Vec::new();
                while let Some(child) = element(&mut input, item.end)? {
                    if child.id == 0x2ad7b1 {
                        scale = integer(&mut input, child.end - child.data)?;
                    }
                    if child.complete && !matches!(child.id, 0x4489 | 0xbf) {
                        if item.end - item.data > 64 * 1024 {
                            return Err(invalid());
                        }
                        copy_range(&mut input, &mut info, child.start, child.end)?;
                    }
                    jump(&mut input, child.end)?;
                }
                header(&mut out, INFO, info.len() as u64 + 11)?;
                out.write_all(&info)?;
                out.write_all(&[0x44, 0x89, 0x88])?;
                duration_position = Some(out.stream_position()?);
                out.write_all(&[0; 8])?;
            }
            TRACKS if item.complete && tracks_position.is_none() => {
                (video, audio) = tracks(&mut input, item)?;
                tracks_position = Some(out.stream_position()? - base);
                copy_range(&mut input, &mut out, item.start, item.end)?;
            }
            CLUSTER => {
                let track = video
                    .filter(|_| audio && info_position.is_some() && scale > 0)
                    .ok_or_else(invalid)?;
                let cluster = out.stream_position()?;
                out.write_all(&CLUSTER.to_be_bytes())?;
                let size_position = out.stream_position()?;
                out.write_all(&[0; 8])?;
                let data_position = size_position + 8;
                let mut timestamp = None;
                while let Some(child) = trailing_element(&mut input, item.end)? {
                    if matches!(
                        child.id,
                        CLUSTER | INFO | TRACKS | CUES | 0x114d9b74 | 0x1254c367 | 0x1043a770
                    ) {
                        next = child.start;
                        break;
                    }
                    if !child.complete {
                        break;
                    }
                    if child.id == 0xe7 {
                        timestamp = Some(integer(&mut input, child.end - child.data)?);
                    }
                    if let Some((block_track, offset, key)) = block_info(&mut input, child)? {
                        if let Some(time) = timestamp.filter(|_| block_track == track) {
                            let ts = time.saturating_add_signed(i64::from(offset));
                            last_video = Some(last_video.unwrap_or(0u64).max(ts));
                            if key {
                                write_cue(
                                    &mut cues,
                                    ts,
                                    track,
                                    cluster - base,
                                    out.stream_position()? - data_position,
                                )?;
                                cue_count += 1;
                            }
                        }
                    }
                    if !matches!(child.id, 0xbf | 0xa7 | 0xab) {
                        copy_range(&mut input, &mut out, child.start, child.end)?;
                    }
                    jump(&mut input, child.end)?;
                }
                let end = out.stream_position()?;
                jump(&mut out, size_position)?;
                out.write_all(&((1u64 << 56) | (end - data_position)).to_be_bytes())?;
                jump(&mut out, end)?;
            }
            _ => {}
        }
        jump(&mut input, next)?;
    }
    let last = last_video.filter(|_| cue_count > 0).ok_or_else(invalid)?;
    let duration_ms = last as f64 * scale as f64 / 1_000_000.0 + 1000.0 / 30.0;
    if !duration_ms.is_finite() || !(1.0..=9_007_199_254_740_991.0).contains(&duration_ms) {
        return Err(invalid());
    }
    let cues_position = out.stream_position()? - base;
    header(&mut out, CUES, 44 * cue_count)?;
    jump(&mut cues, 0)?;
    io::copy(&mut cues, &mut out)?;
    jump(&mut out, base + 5)?;
    write_seek(&mut out, INFO, info_position.ok_or_else(invalid)?)?;
    write_seek(&mut out, TRACKS, tracks_position.ok_or_else(invalid)?)?;
    write_seek(&mut out, CUES, cues_position)?;
    jump(&mut out, duration_position.ok_or_else(invalid)?)?;
    out.write_all(&(duration_ms * 1_000_000.0 / scale as f64).to_be_bytes())?;
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(duration_ms.round() as u64)
}

fn trailing_element(input: &mut (impl Read + Seek), limit: u64) -> io::Result<Option<Element>> {
    match element(input, limit) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        result => result,
    }
}

pub fn make_seekable_webm(source: &Path, target: &Path, bytes: u64) -> Result<u64> {
    let input = disk(File::open(source))?;
    let output = disk(OpenOptions::new().write(true).create_new(true).open(target))?;
    remux(input, output, bytes).map_err(|err| match err.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
            ErrorKey::UnsupportedMedia.into()
        }
        _ => ErrorKey::DiskIo.into(),
    })
}

pub fn validate_webm(source: File, bytes: u64, directory: &Path) -> Result<u64> {
    let output = disk(tempfile::tempfile_in(directory))?;
    remux(source, output, bytes).map_err(|_| ErrorKey::InvalidRestore.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_native_pcm_to_the_durable_frame_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("native.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&wav, spec).unwrap();
        for _ in 0..960 {
            writer.write_sample(256_i16).unwrap();
        }
        writer.finalize().unwrap();
        assert_eq!(repair_wav(&wav, 44 + 960).unwrap(), 10);
        assert_eq!(hound::WavReader::open(&wav).unwrap().duration(), 480);
        assert_eq!(
            audio_duration(File::open(wav).unwrap(), MediaMime::AudioWav).unwrap(),
            10
        );
    }

    #[test]
    #[ignore = "requires Chromium media fixtures in MEETLITE_TEST_MEDIA"]
    fn chromium_screen_and_audio_fixtures() {
        let fixtures = std::env::var_os("MEETLITE_TEST_MEDIA")
            .expect("set MEETLITE_TEST_MEDIA to the fixture directory");
        let dir = Path::new(&fixtures);
        let fixture = dir.join("screen.webm");
        let length = std::fs::metadata(&fixture).unwrap().len();
        let output = tempfile::tempdir().unwrap();
        for (name, limit) in [("complete.webm", length), ("recovered.webm", length - 71)] {
            let target = output.path().join(name);
            let duration = make_seekable_webm(&fixture, &target, limit).unwrap();
            assert!((1600..=2800).contains(&duration));
        }
        let audio = File::open(dir.join("audio.webm")).unwrap();
        let duration = audio_duration(audio, MediaMime::AudioWebm).unwrap();
        assert!((1600..=2800).contains(&duration));
        let video = File::open(fixture).unwrap();
        assert!(audio_duration(video, MediaMime::AudioWebm).is_err());
    }
}
