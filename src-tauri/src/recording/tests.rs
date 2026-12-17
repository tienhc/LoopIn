use super::*;

// Minimal EBML structure for exercising the muxer, with opaque audio and video payloads.
const HEADER: &[u8] = &[
    0x1A, 0x45, 0xDF, 0xA3, 0x87, 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm', 0x18, 0x53, 0x80, 0x67,
    0xFF, // Segment of unknown size
    0x15, 0x49, 0xA9, 0x66, 0x80, // Info, default time scale
    0x16, 0x54, 0xAE, 0x6B, 0x90, // Tracks
    0xAE, 0x86, 0xD7, 0x81, 1, 0x83, 0x81, 1, // Video track 1
    0xAE, 0x86, 0xD7, 0x81, 2, 0x83, 0x81, 2, // Audio track 2
    0x1F, 0x43, 0xB6, 0x75, 0xFF, // Cluster of unknown size
    0xE7, 0x81, 100, // Cluster timestamp
];
const VIDEO_BLOCK: &[u8] = &[0xA3, 0x88, 0x81, 0, 0, 0x80, 0xDE, 0xAD, 0x00, 0xFF];
const AUDIO_BLOCK: &[u8] = &[0xA3, 0x87, 0x82, 0, 0, 0x80, 0xFE, 0xCD, 0x01];

fn start_recording(db: &Database, mode: RecordingMode, mime: MediaMime) -> (Journal, File, PathBuf) {
    let meeting = db
        .run_blocking(|conn, root| {
            Database::create_meeting(
                conn,
                root,
                CreateMeetingInput {
                    id: "00000000-0000-4000-8000-000000000001".into(),
                    title: "Capture recovery".into(),
                    spoken_language: SpokenLanguage::EnUs,
                },
            )
        })
        .unwrap();
    let journal = Journal::new(
        "00000000-0000-4000-8000-000000000002".into(),
        meeting.card.id,
        mode,
        mime,
    );
    let (file, part) = reserve(db, &journal).unwrap();
    (journal, file, part)
}

fn start(db: &Database) -> (Journal, File, PathBuf) {
    start_recording(db, RecordingMode::Screen, MediaMime::VideoWebm)
}

fn append_chunks(db: &Database, session: &str, mut file: File) {
    let mut append = |sequence, active_ms, bytes: &[u8]| {
        let digest = Sha256::digest(bytes);
        db.run_blocking(|conn, _| {
            append_screen_chunk(
                conn, &mut file, session, sequence, active_ms, bytes, &digest,
            )
        })
        .unwrap()
    };
    let mut expected_len = 0;
    // Split a block across chunks so the test covers byte streaming independent of EBML framing.
    for (index, bytes) in [HEADER, &VIDEO_BLOCK[..5], &VIDEO_BLOCK[5..], AUDIO_BLOCK]
        .into_iter()
        .enumerate()
    {
        let sequence = index as u32;
        let active_ms = index as u64 * 100;
        let ack = append(sequence, active_ms, bytes);
        expected_len += bytes.len() as u64;
        assert_eq!(ack.next_sequence, sequence + 1);
        assert_eq!(ack.bytes_committed, expected_len);
    }
    let replay = append(3, 300, AUDIO_BLOCK);
    assert_eq!(replay.bytes_committed, expected_len);
}

fn assert_published(saved: &SavedRecording, part: &Path) -> Vec<u8> {
    assert_eq!(saved.meeting.duration_ms, 133);
    let final_path = Path::new(saved.media.playback_path.as_deref().unwrap());
    assert_eq!(final_path.extension().unwrap(), "webm");
    assert!(!part.exists());
    assert!(!final_path.with_extension("publish.part").exists());
    let output = fs::read(final_path).unwrap();
    let blocks = [VIDEO_BLOCK, AUDIO_BLOCK].concat();
    assert_eq!(
        output
            .windows(blocks.len())
            .filter(|window| *window == blocks)
            .count(),
        1
    );
    output
}

#[test]
fn screen_chunks_concatenate_exactly_and_finalize_to_seekable_webm() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open(directory.path().to_path_buf()).unwrap();
    let (session, file, part) = start(&db);
    append_chunks(&db, &session.session, file);
    let concatenated = [HEADER, VIDEO_BLOCK, AUDIO_BLOCK].concat();
    assert_eq!(fs::read(&part).unwrap(), concatenated);
    let reference = directory.path().join("reference-input.webm");
    let seekable = directory.path().join("reference-output.webm");
    fs::write(&reference, &concatenated).unwrap();
    containers::make_seekable_webm(&reference, &seekable, concatenated.len() as u64).unwrap();

    let journal = db
        .run_blocking(|conn, _| Journal::read(conn, &session.session))
        .unwrap();
    let saved = finalize_screen(&db, &journal, 4).unwrap();
    assert_eq!(saved.meeting.id, session.meeting);
    assert_eq!(assert_published(&saved, &part), fs::read(seekable).unwrap());
    assert_eq!(
        replay(&db, &session.session, RecordingMode::Screen)
            .unwrap()
            .media,
        saved.media
    );
}

#[test]
fn startup_recovery_publishes_the_committed_prefix_without_duplicating_media() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open(directory.path().to_path_buf()).unwrap();
    let (session, file, part) = start(&db);
    append_chunks(&db, &session.session, file);
    let uncommitted = [0xA3, 0x85, 0x81, 0x00, 0x09, 0x80, 0x99];
    // Simulate bytes reaching the file before their journal transaction committed.
    let mut orphan = OpenOptions::new().append(true).open(&part).unwrap();
    orphan.write_all(&uncommitted).unwrap();
    orphan.sync_data().unwrap();
    drop(orphan);
    drop(db);
    assert!(part.is_file());

    let reopened = Database::open(directory.path().to_path_buf()).unwrap();
    let recovered = recover(&reopened, &[]).unwrap();
    let [RecoveryEntry::Recovered { session_id, saved }] = recovered.as_slice() else {
        panic!(
            "Expected one recovered recording, got {}",
            serde_json::to_string(&recovered).unwrap()
        );
    };
    assert_eq!(session_id, &session.session);
    assert_eq!(saved.meeting.id, session.meeting);
    let output = assert_published(saved, &part);
    assert!(!output
        .windows(uncommitted.len())
        .any(|window| window == uncommitted));
    assert!(recover(&reopened, &[]).unwrap().is_empty());
}

#[test]
fn startup_repairs_zero_length_wav_header_over_the_durable_pcm_prefix() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let db = Database::open(path.to_path_buf()).unwrap();
    let (session, mut file, part) =
        start_recording(&db, RecordingMode::Wasapi, MediaMime::AudioWav);
    let samples = vec![123i16; 480];
    // Model a worker interrupted with the initial header still on disk.
    file.write_all(b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0").unwrap();
    for sample in &samples {
        file.write_all(&sample.to_le_bytes()).unwrap();
    }
    file.sync_all().unwrap();
    db.run_blocking(|conn, _| checkpoint(conn, &session.session, 44 + 960, 10))
        .unwrap();
    file.write_all(&[1, 2, 3]).unwrap();
    drop(file);
    drop(db);

    let reopened = Database::open(path.to_path_buf()).unwrap();
    let entries = recover(&reopened, &[]).unwrap();
    let [RecoveryEntry::Recovered { saved, .. }] = entries.as_slice() else {
        panic!("Expected one recovered WAV");
    };
    let published = saved.media.playback_path.as_ref().unwrap();
    assert_eq!(fs::metadata(published).unwrap().len(), 1004);
    assert_eq!(saved.meeting.duration_ms, 10);
    assert_eq!(containers::audio_duration(File::open(published).unwrap(), MediaMime::AudioWav).unwrap(), 10);
    let mut reader = hound::WavReader::open(published).unwrap();
    assert_eq!(reader.samples::<i16>().collect::<hound::Result<Vec<_>>>().unwrap(), samples);
    assert!(!part.exists());
    assert!(recover(&reopened, &[]).unwrap().is_empty());
}

#[test]
fn multiple_recordings_seal_replay_and_delete_independently_on_one_meeting() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open(directory.path().to_path_buf()).unwrap();
    let (s1, file1, _) = start(&db);
    append_chunks(&db, &s1.session, file1);
    let journal1 = db
        .run_blocking(|conn, _| Journal::read(conn, &s1.session))
        .unwrap();
    let saved1 = finalize_screen(&db, &journal1, 4).unwrap();
    assert_eq!(saved1.recording.id, s1.session);

    let s2_id = "00000000-0000-4000-8000-000000000003".to_owned();
    let s2 = Journal::new(
        s2_id.clone(),
        s1.meeting.clone(),
        RecordingMode::Wasapi,
        MediaMime::AudioWav,
    );
    let (mut file2, _) = reserve(&db, &s2).unwrap();
    file2
        .write_all(b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0")
        .unwrap();
    for sample in vec![321i16; 480] {
        file2.write_all(&sample.to_le_bytes()).unwrap();
    }
    file2.sync_all().unwrap();
    drop(file2);
    db.run_blocking(|conn, _| checkpoint(conn, &s2_id, 44 + 960, 10))
        .unwrap();
    let journal2 = db.run_blocking(|conn, _| Journal::read(conn, &s2_id)).unwrap();
    let saved2 = seal(&db, &journal2).unwrap();

    assert_eq!(saved2.meeting.duration_ms, 133 + 10);
    assert_eq!(saved2.recording.id, s2_id);
    assert_eq!(replay(&db, &s1.session, RecordingMode::Screen).unwrap().recording.id, s1.session);
    assert_eq!(replay(&db, &s2_id, RecordingMode::Wasapi).unwrap().recording.id, s2_id);

    let snapshot = db
        .run_blocking(|conn, root| {
            Database::get_meeting(conn, root, MeetingRef { meeting_id: s1.meeting.clone() })
        })
        .unwrap();
    assert_eq!(snapshot.recordings.len(), 2);
    assert_eq!(snapshot.recordings[0].id, s1.session);
    assert_eq!(snapshot.recordings[1].id, s2_id);

    let path1 = PathBuf::from(saved1.media.playback_path.unwrap());
    let path2 = PathBuf::from(saved2.media.playback_path.unwrap());
    assert!(path1.exists() && path2.exists());

    let after_delete = db
        .run_blocking(|conn, root| {
            Database::delete_recording(
                conn,
                root,
                ChildRef {
                    meeting_id: s1.meeting.clone(),
                    id: s1.session.clone(),
                },
            )
        })
        .unwrap();
    assert_eq!(after_delete.recordings.len(), 1);
    assert_eq!(after_delete.recordings[0].id, s2_id);
    assert_eq!(after_delete.card.duration_ms, 10);
    assert!(!path1.exists());
    assert!(path2.exists());
}

#[test]
fn reads_and_downsamples_wasapi_live_slices_and_skips_silence() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open(directory.path().to_path_buf()).unwrap();
    let (session, mut file, _) =
        start_recording(&db, RecordingMode::Wasapi, MediaMime::AudioWav);

    file.write_all(
        b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0",
    )
    .unwrap();
    // 5s silence followed by 5s active tone at 48kHz mono 16-bit.
    let silence = vec![0u8; 48_000 * 5 * 2];
    file.write_all(&silence).unwrap();
    db.run_blocking(|conn, _| {
        checkpoint(conn, &session.session, 44 + silence.len() as u64, 5_000)
    })
    .unwrap();

    // Less than min_ms=6000 -> None
    assert!(
        read_wasapi_live_wav(&db, &session.meeting, &session.session, 0, 6_000, 15_000)
            .unwrap()
            .is_none()
    );

    // >= min_ms=4500 of silence -> Some((empty, 0, 5000))
    let (silent_wav, s_start, s_end) =
        read_wasapi_live_wav(&db, &session.meeting, &session.session, 0, 4_500, 15_000)
            .unwrap()
            .unwrap();
    assert!(silent_wav.is_empty());
    assert_eq!(s_start, 0);
    assert_eq!(s_end, 5_000);

    // Append 5s non-zero samples and commit checkpoint.
    let tone: Vec<u8> = (0..(48_000 * 5))
        .flat_map(|i| (((i % 100) as i16 - 50) * 200).to_le_bytes())
        .collect();
    file.write_all(&tone).unwrap();
    file.sync_all().unwrap();
    db.run_blocking(|conn, _| {
        checkpoint(
            conn,
            &session.session,
            44 + (silence.len() + tone.len()) as u64,
            10_000,
        )
    })
    .unwrap();

    let (wav_bytes, a_start, a_end) = read_wasapi_live_wav(
        &db,
        &session.meeting,
        &session.session,
        s_end,
        4_500,
        15_000,
    )
    .unwrap()
    .unwrap();
    assert_eq!(a_start, 5_000);
    assert_eq!(a_end, 10_000);
    let reader = hound::WavReader::new(std::io::Cursor::new(&wav_bytes)).unwrap();
    assert_eq!(reader.spec().channels, 1);
    assert_eq!(reader.spec().sample_rate, 16_000);
    assert_eq!(reader.duration(), 80_000);
}
