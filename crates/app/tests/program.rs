#![cfg(windows)]

const PE_OFFSET: usize = 0x3c;
const SUBSYSTEM: usize = 4 + 20 + 68;
const WINDOWS_GUI: u16 = 2;

#[test]
fn the_windows_program_starts_without_a_console_window() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_dotori")).expect("the program reads");
    let at = |offset: usize, length: usize| &program[offset..offset + length];
    let header = u32::from_le_bytes(at(PE_OFFSET, 4).try_into().expect("four bytes")) as usize;
    assert_eq!(at(header, 4), b"PE\0\0", "a PE program");
    let subsystem = u16::from_le_bytes(at(header + SUBSYSTEM, 2).try_into().expect("two bytes"));
    assert_eq!(
        subsystem, WINDOWS_GUI,
        "a windowed program, which Windows opens no console for"
    );
}
