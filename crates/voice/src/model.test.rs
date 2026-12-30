use std::io::Write;

use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-voice-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    folder
}

#[test]
fn a_damaged_model_file_is_removed_so_it_is_downloaded_again() {
    let root = folder("damaged");
    let models = Models::new(&root);
    std::fs::create_dir_all(&models.folder).expect("made");
    let path = models.folder.join(KOREAN.name);
    std::fs::File::create(&path)
        .and_then(|file| file.set_len(KOREAN.unpacked.size))
        .expect("made");

    let refused = models.load(Language::Korean).err().expect("damaged");

    assert!(refused.contains("damaged"), "{refused}");
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_is_unpacked_into_place_only_when_it_is_the_right_file() {
    let folder = folder("unpacked");
    let packed = folder.join("small.gz");
    let mut packing = flate2::write::GzEncoder::new(
        std::fs::File::create(&packed).expect("made"),
        flate2::Compression::fast(),
    );
    packing.write_all(b"abc").expect("packed");
    packing.finish().expect("packed");
    let right = File {
        name: "small",
        unpacked: Pinned {
            digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            size: 3,
        },
        packed: KOREAN.packed,
    };
    let wrong = File {
        name: "other",
        unpacked: KOREAN.unpacked,
        packed: KOREAN.packed,
    };

    right.unpack(&packed, &folder).expect("unpacked");
    let refused = wrong.unpack(&packed, &folder).expect_err("another file");

    assert_eq!(std::fs::read(folder.join("small")).expect("read"), b"abc");
    assert!(refused.contains("damaged"), "{refused}");
    let mut left: Vec<_> = std::fs::read_dir(&folder)
        .expect("listed")
        .map(|entry| entry.expect("read").file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["small", "small.gz"]);
    let _ = std::fs::remove_dir_all(&folder);
}
