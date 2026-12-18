use dotori_secret::Secret;

use super::*;

#[test]
fn a_key_pair_reads_back_from_what_it_wrote() {
    let made = Identity::generate().expect("made");

    let kept = Identity::read(made.written().expose()).expect("read");

    assert_eq!(made.public, kept.public);
    assert_eq!(made.private_key(), kept.private_key());
    assert_ne!(&made.public, made.private_key());
    assert!(!format!("{made:?}").contains(&format!("{:?}", made.private_key())));
    assert!(Identity::read("not a key").is_none());
}

#[test]
fn a_code_reads_back_with_several_addresses_one_or_none() {
    let code = Code {
        public_key: [7; KEY],
        secret: Secret::new([9; SECRET]),
        addresses: vec![
            String::from("100.101.102.103:47820"),
            String::from("192.168.0.5:47820"),
        ],
    };
    let written = code.write().into_inner();
    assert!(written.starts_with("dotori://100.101.102.103:47820,192.168.0.5:47820#"));
    assert_eq!(Code::read(&format!(" {written}\n")), Some(code.clone()));
    let one = Code {
        addresses: vec![String::from("laptop.tail.ts.net:47820")],
        ..code.clone()
    };
    assert_eq!(Code::read(one.write().expose()), Some(one));
    let bare = Code {
        addresses: Vec::new(),
        ..code
    };
    assert_eq!(Code::read(bare.write().expose()), Some(bare));
    assert_eq!(Code::read(written.trim_start_matches("dotori://")), None);
    assert_eq!(Code::read("dotori://10.0.0.1:1#short"), None);
    assert_eq!(Code::read("short"), None);
    assert_eq!(Code::read("not base64!"), None);
}

#[test]
fn hex_reads_back() {
    assert_eq!(unhex(&hex(&[0, 1, 254, 255])), Some(vec![0, 1, 254, 255]));
    assert_eq!(unhex("abc"), None);
    assert_eq!(unhex("zz"), None);
}

#[test]
fn a_code_keeps_its_secret_out_of_debug_output() {
    let code = Code {
        public_key: [7; KEY],
        secret: Secret::new([9; SECRET]),
        addresses: Vec::new(),
    };
    assert_eq!(format!("{:?}", code.secret), "***");
    assert!(format!("{code:?}").contains("secret: ***"));
}
