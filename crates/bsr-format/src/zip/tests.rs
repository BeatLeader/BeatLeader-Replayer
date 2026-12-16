use super::*;

#[test]
fn crc_known_value() {
    assert_eq!(crc32_update(0, b"123456789"), 0xCBF4_3926);
    let a = crc32_update(0, b"12345");
    assert_eq!(crc32_update(a, b"6789"), 0xCBF4_3926);
}

/// One stored entry, one deflate entry with a signed data descriptor (with `slack`: no descriptor, junk after the
/// deflate stream inside the declared size).
fn sample_zip_with(slack: usize) -> Vec<u8> {
    let stored = b"hello stored".to_vec();
    let text = b"deflated text deflated text deflated text".repeat(20);
    let mut deflated = miniz_oxide::deflate::compress_to_vec(&text, 6);
    deflated.extend(std::iter::repeat_n(0xAAu8, slack));
    let deflate_flags = if slack > 0 { 0 } else { FLAG_DATA_DESCRIPTOR };
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut put = |name: &str,
                   method: u16,
                   flags: u16,
                   data: &[u8],
                   crc: u32,
                   size: usize,
                   out: &mut Vec<u8>| {
        let offset = out.len() as u32;
        let descriptor = flags & FLAG_DATA_DESCRIPTOR != 0;
        out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        for v in if descriptor {
            [0, 0, 0]
        } else {
            [crc, data.len() as u32, size as u32]
        } {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        if descriptor {
            out.extend_from_slice(&DATA_DESCRIPTOR_SIG.to_le_bytes());
            for v in [crc, data.len() as u32, size as u32] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        central.extend_from_slice(&CENTRAL_HEADER_SIG.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0]);
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0; 4]);
        for v in [crc, data.len() as u32, size as u32] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    };
    put(
        "a.txt",
        METHOD_STORED,
        0,
        &stored,
        crc32_update(0, &stored),
        stored.len(),
        &mut out,
    );
    put(
        "dir/b.txt",
        METHOD_DEFLATE,
        deflate_flags,
        &deflated,
        crc32_update(0, &text),
        text.len(),
        &mut out,
    );
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&END_OF_CENTRAL_SIG.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn sample_zip() -> Vec<u8> {
    sample_zip_with(0)
}

#[test]
fn deflate_shorter_than_declared() {
    let zip = sample_zip_with(5);
    let whole = read_zip(&zip).unwrap();
    assert_eq!(whole.len(), 2);
    for chunk in [1, 3, zip.len()] {
        let mut s = ZipStream::new();
        for c in zip.chunks(chunk) {
            s.push(c).unwrap();
        }
        assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
    }
}

#[test]
fn entry_by_name_with_limit() {
    let zip = sample_zip();
    let text = b"deflated text deflated text deflated text".repeat(20);
    let b = read_zip_entry(&zip, "dir/b.txt", text.len())
        .unwrap()
        .unwrap();
    assert_eq!(b.data, text);
    assert!(b.crc_ok);
    assert_eq!(
        read_zip_entry(&zip, "a.txt", 64).unwrap().unwrap().data,
        b"hello stored"
    );
    assert!(read_zip_entry(&zip, "b.txt", 1 << 20).unwrap().is_none());
    assert!(matches!(
        read_zip_entry(&zip, "dir/b.txt", text.len() - 1),
        Err(ZipError::TooLarge(_))
    ));
    assert!(matches!(
        read_zip_entry(&zip, "a.txt", 4),
        Err(ZipError::TooLarge(_))
    ));
}

#[test]
fn truncated_stream_is_an_error() {
    let zip = sample_zip();
    let mut s = ZipStream::new();
    s.push(&zip[..zip.len() / 2]).unwrap();
    assert!(s.finish().is_err());
}

#[test]
fn stream_matches_whole() {
    let zip = sample_zip();
    let whole = read_zip(&zip).unwrap();
    assert_eq!(whole.len(), 2);
    assert!(whole.iter().all(|e| e.crc_ok));
    for chunk in [1, 2, 3, 7, 64, zip.len()] {
        let mut s = ZipStream::new();
        for c in zip.chunks(chunk) {
            s.push(c).unwrap();
        }
        assert!(!s.is_buffering());
        assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
    }
}

#[test]
fn current_entry_is_a_prefix() {
    let zip = sample_zip();
    let whole = read_zip(&zip).unwrap();
    let mut s = ZipStream::new();
    let mut seen = 0;
    for c in zip.chunks(3) {
        s.push(c).unwrap();
        if let Some((name, data)) = s.current_entry() {
            let entry = whole.iter().find(|e| e.name == name).unwrap();
            assert!(entry.data.starts_with(data), "{name}");
            seen += 1;
        }
    }
    assert!(seen > 10);
    assert!(s.current_entry().is_none());
}

#[test]
fn prefixed_archive_falls_back_to_directory() {
    let mut zip = b"MZ junk before the archive".to_vec();
    zip.extend_from_slice(&sample_zip());
    let whole = read_zip(&zip).unwrap();
    let mut s = ZipStream::new();
    for c in zip.chunks(5) {
        s.push(c).unwrap();
    }
    assert!(s.is_buffering());
    assert_eq!(s.finish().unwrap(), whole);
}

#[test]
fn stored_zip_reads_back() {
    let zip = stored_zip([
        ("preset.json", &b"{}"[..]),
        ("geometry/a.glb", &[1u8, 2, 3][..]),
    ]);
    let entries = read_zip(&zip).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| e.crc_ok));
    assert_eq!(
        (entries[1].name.as_str(), entries[1].data.as_slice()),
        ("geometry/a.glb", &[1u8, 2, 3][..])
    );
}
