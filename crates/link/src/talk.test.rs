use super::*;

#[test]
fn frames_come_whole_however_their_bytes_arrive() {
    let sent = [
        framed(b"first").expect("framed"),
        framed(b"").expect("framed"),
        framed(&[7; FRAME]).expect("framed"),
    ]
    .concat();

    for cut in [1, 2, 3, 1000, sent.len()] {
        let mut frames = Frames::default();
        let mut heard = Vec::new();
        for bytes in sent.chunks(cut) {
            frames.add(bytes);
            while let Some(frame) = frames.next() {
                heard.push(frame);
            }
        }
        assert_eq!(heard, [b"first".to_vec(), Vec::new(), vec![7; FRAME]]);
    }
}

#[test]
fn a_frame_longer_than_its_length_can_say_is_not_sent() {
    assert!(framed(&vec![0; FRAME + 1]).is_err());
}
