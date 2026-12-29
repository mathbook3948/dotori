use std::cell::RefCell;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use gpui::BackgroundExecutor;
use gpui::Entity;
use gpui::Task;
use gpui::WindowHandle;
use gpui::WindowOptions;

use super::*;

const PRESS: &str = r#"
Add-Type -Namespace Win -Name Keys -MemberDefinition '
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
[DllImport("user32.dll")] public static extern uint MapVirtualKey(uint key, uint kind);'
foreach ($key in $env:KEYS.Split(' ')) {
    $scan = [Win.Keys]::MapVirtualKey([byte]$key, 0)
    [Win.Keys]::keybd_event([byte]$key, $scan, 0, [UIntPtr]::Zero)
    [Win.Keys]::keybd_event([byte]$key, $scan, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
}
"#;

const CLICK: &str = r#"
Add-Type -Namespace Win -Name Mouse -MemberDefinition '
public struct Point { public int X; public int Y; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point at);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);'
[void][Win.Mouse]::SetProcessDPIAware()
$at = New-Object Win.Mouse+Point
$at.X, $at.Y = $env:AT.Split(' ')
[void][Win.Mouse]::ClientToScreen([Win.Mouse]::GetForegroundWindow(), [ref]$at)
[void][Win.Mouse]::SetCursorPos($at.X, $at.Y)
Start-Sleep -Milliseconds 80
[Win.Mouse]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
[Win.Mouse]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
"#;

const ROW: f32 = 60.;

struct Page {
    fields: [Entity<TextInput>; 3],
}

enum Step<'a> {
    Press(&'a [u8]),
    Click(usize),
    GoTo(usize),
    OpenWindow,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = |field| div().h(px(ROW)).child(field);
        div().size_full().children(self.fields.clone().map(row))
    }
}

fn open(cx: &mut App) -> Task<gpui::Result<WindowHandle<Page>>> {
    cx.open_window(WindowOptions::default(), |window, cx| {
        let fields = [
            cx.new(|cx| TextInput::multiline("", cx)),
            cx.new(|cx| TextInput::masked("", cx)),
            cx.new(|cx| TextInput::new("", cx)),
        ];
        window.focus(&fields[0].focus_handle(cx), cx);
        window.activate_window();
        cx.new(|_| Page { fields })
    })
}

async fn press(keys: &[u8], clock: &BackgroundExecutor) {
    let keys: Vec<String> = keys.iter().map(u8::to_string).collect();
    run(PRESS, ("KEYS", keys.join(" ")), clock).await;
}

async fn click(field: usize, scale: f32, clock: &BackgroundExecutor) {
    let across = (40. * scale).round();
    let down = ((ROW * field as f32 + 12.) * scale).round();
    run(CLICK, ("AT", format!("{across} {down}")), clock).await;
}

async fn run(script: &str, (name, value): (&str, String), clock: &BackgroundExecutor) {
    let mut running = dotori_native::command("powershell")
        .args(["-NoProfile", "-Command", script])
        .env(name, value)
        .stdin(Stdio::null())
        .spawn()
        .expect("PowerShell presses the keys");
    while running.try_wait().expect("PowerShell runs").is_none() {
        clock.timer(Duration::from_millis(50)).await;
    }
    clock.timer(Duration::from_millis(300)).await;
}

fn typed(steps: &'static [Step<'static>]) -> String {
    typed_into(0, steps)
}

fn typed_into(read_field: usize, steps: &'static [Step<'static>]) -> String {
    let read = Rc::new(RefCell::new(String::new()));
    let kept = Rc::clone(&read);
    gpui_platform::application().run(move |cx| {
        cx.bind_keys(bindings(cx));
        crate::window::focus::install(cx);
        crate::window::password::install(cx);
        crate::window::compose::install(cx);
        let opening = open(cx);
        cx.activate(true);
        cx.spawn(async move |cx| {
            let page = opening.await.expect("a window");
            let clock = cx.background_executor().clone();
            clock.timer(Duration::from_secs(1)).await;
            for step in steps {
                match step {
                    Step::Press(keys) => press(keys, &clock).await,
                    Step::Click(field) => {
                        let scale = page
                            .update(cx, |_, window, _| window.scale_factor())
                            .expect("an open window");
                        click(*field, scale, &clock).await;
                    }
                    Step::GoTo(field) => {
                        let _ = page.update(cx, |page, window, cx| {
                            window.activate_window();
                            window.focus(&page.fields[*field].focus_handle(cx), cx);
                        });
                    }
                    Step::OpenWindow => {
                        cx.update(open).await.expect("another window");
                    }
                }
                clock.timer(Duration::from_millis(300)).await;
            }
            let _ = page.update(cx, |page, _, cx| {
                *kept.borrow_mut() = page.fields[read_field].read(cx).text().to_owned();
            });
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    read.take()
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn korean_and_english_typed_in_turn_keep_their_order_and_every_letter() {
    let text = typed(&[Step::Press(b"\x15TO\x15AB\x15FH ")]);
    assert_eq!(text, "새ab로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_with_an_end_consonant_is_whole_once_english_starts() {
    let text = typed(&[Step::Press(b"\x15EKF\x15AB ")]);
    assert_eq!(text, "달ab ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn backspace_after_switching_takes_the_whole_syllable() {
    let text = typed(&[Step::Press(b"\x15TO\x15\x08\x15FH ")]);
    assert_eq!(text, "로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn moving_the_caret_first_finishes_the_syllable() {
    let text = typed(&[Step::Press(b"\x15TO\x25FH ")]);
    assert_eq!(text, "로 새");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_for_a_password_field_stays_and_is_not_written_over() {
    let text = typed(&[
        Step::Press(b"\x15TO"),
        Step::GoTo(1),
        Step::GoTo(0),
        Step::Press(b"\x08FH "),
    ]);
    assert_eq!(text, "로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_for_another_window_stays_once() {
    let text = typed(&[
        Step::Press(b"\x15TO"),
        Step::OpenWindow,
        Step::GoTo(0),
        Step::Press(b"FH "),
    ]);
    assert_eq!(text, "새로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_password_takes_plain_letters_while_korean_is_on() {
    let text = typed_into(
        1,
        &[Step::Press(b"\x15TO"), Step::GoTo(1), Step::Press(b"TO1A")],
    );
    assert_eq!(text, "to1a");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn korean_goes_on_after_a_password_was_typed() {
    let text = typed(&[
        Step::Press(b"\x15TO"),
        Step::GoTo(1),
        Step::Press(b"TO1A"),
        Step::GoTo(0),
        Step::Press(b"FH "),
    ]);
    assert_eq!(text, "새로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_for_another_field_stays_once() {
    let text = typed(&[
        Step::Press(b"\x15TO"),
        Step::GoTo(2),
        Step::GoTo(0),
        Step::Press(b"FH "),
    ]);
    assert_eq!(text, "새로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_behind_is_not_written_in_the_next_field() {
    let text = typed_into(
        2,
        &[Step::Press(b"\x15TO"), Step::GoTo(2), Step::Press(b"FH ")],
    );
    assert_eq!(text, "로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_by_a_click_stays_once() {
    let steps = &[
        Step::Press(b"\x15TO"),
        Step::Click(2),
        Step::Press(b"FH "),
        Step::Click(0),
        Step::Press(b"\x23FH "),
    ];
    assert_eq!(typed_into(0, steps), "새로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_by_a_click_is_not_written_where_the_owner_clicked() {
    let steps = &[Step::Press(b"\x15TO"), Step::Click(2), Step::Press(b"FH ")];
    assert_eq!(typed_into(2, steps), "로 ");
}

#[test]
#[ignore = "needs the Korean input method of Windows and the keyboard; see docs/engineering/testing.md"]
fn a_syllable_left_by_tab_is_not_written_in_the_next_field() {
    let steps = &[Step::GoTo(2), Step::Press(b"\x15TO\x09FH ")];
    assert_eq!(typed_into(0, steps), "로 ");
}
