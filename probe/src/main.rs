use std::ops::Range;
use std::time::Duration;
use gpui::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Field { focus: FocusHandle, content: String, sel: Range<usize>, marked: Option<Range<usize>> }
fn b(s: &str, o: usize) -> usize { let (mut u8_, mut u16_) = (0,0); for c in s.chars() { if u16_ >= o {break} u16_ += c.len_utf16(); u8_ += c.len_utf8(); } u8_ }
fn u(s: &str, o: usize) -> usize { s[..o].encode_utf16().count() }
impl EntityInputHandler for Field {
    fn text_for_range(&mut self, r: Range<usize>, a: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> { a.replace(r.clone()); Some(self.content[b(&self.content,r.start)..b(&self.content,r.end)].into()) }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> { Some(UTF16Selection{range:u(&self.content,self.sel.start)..u(&self.content,self.sel.end),reversed:false}) }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> { self.marked.as_ref().map(|m| u(&self.content,m.start)..u(&self.content,m.end)) }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) { println!("    unmark"); self.marked=None; }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, t: &str, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| b(&self.content,r.start)..b(&self.content,r.end)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.content.replace_range(r.clone(), t); self.marked=None; self.sel=r.start+t.len()..r.start+t.len();
        println!("    replace {t:?} -> {:?}", self.content); cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, t: &str, s: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| b(&self.content,r.start)..b(&self.content,r.end)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.content.replace_range(r.clone(), t); self.marked=(!t.is_empty()).then(|| r.start..r.start+t.len());
        self.sel = s.map(|s| r.start+b(t,s.start)..r.start+b(t,s.end)).unwrap_or(r.start+t.len()..r.start+t.len());
        println!("    mark {t:?} -> {:?} marked {:?} sel {:?}", self.content, self.marked, self.sel); cx.notify();
    }
    fn bounds_for_range(&mut self, _: Range<usize>, e: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> { Some(e) }
    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { None }
}
impl Focusable for Field { fn focus_handle(&self,_:&App)->FocusHandle{self.focus.clone()} }
impl Render for Field { fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let e = cx.entity(); let f = self.focus.clone();
    div().size_full().bg(rgb(0xffffff)).track_focus(&self.focus).child(canvas(|_,_,_|(), move |bounds,_,window,cx| window.handle_input(&f, ElementInputHandler::new(bounds, e.clone()), cx)).size_full())
}}

thread_local! { static DEPTH: std::cell::Cell<i32> = const { std::cell::Cell::new(0) }; }
unsafe extern "system" fn spy(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, fix: usize) -> LRESULT { unsafe {
    let name = match m { WM_KEYDOWN=>"KEYDOWN", WM_KEYUP=>"KEYUP", WM_CHAR=>"CHAR", WM_SYSKEYDOWN=>"SYSKEYDOWN", WM_SYSKEYUP=>"SYSKEYUP", WM_IME_STARTCOMPOSITION=>"IME_START", WM_IME_ENDCOMPOSITION=>"IME_END", WM_IME_COMPOSITION=>"IME_COMP", WM_IME_NOTIFY=>"IME_NOTIFY", WM_IME_CHAR=>"IME_CHAR", WM_IME_REQUEST=>"IME_REQUEST", WM_IME_SETCONTEXT=>"SETCONTEXT", WM_KILLFOCUS=>"KILLFOCUS", WM_SETFOCUS=>"SETFOCUS", WM_INPUTLANGCHANGE=>"LANGCHANGE", WM_LBUTTONDOWN=>"LDOWN", _=>"" };
    if !name.is_empty() {
        let v = if m==WM_KEYDOWN && w.0==0xE5 { ImmGetVirtualKey(h) } else { 0 };
        println!("  {name} w={:#x} l={:#x} vk={v:#x} depth={}", w.0, l.0, DEPTH.get());
    }
    DEPTH.set(DEPTH.get()+1);
    struct D; impl Drop for D { fn drop(&mut self) { DEPTH.set(DEPTH.get()-1); } } let _d = D;
    if fix==1 {
        if (m==WM_KEYDOWN || m==WM_SYSKEYDOWN) && w.0==0xE5 {
            let msg = MSG{hwnd:h,message:m,wParam:w,lParam:l,..Default::default()};
            let _ = TranslateMessage(&msg);
            return LRESULT(0);
        }
        if m==WM_IME_COMPOSITION && l.0 as u32 & GCS_RESULTSTR.0 != 0 && l.0 as u32 & GCS_COMPSTR.0 != 0 {
            let r = (GCS_RESULTSTR.0|GCS_RESULTREADSTR.0|GCS_RESULTCLAUSE.0|GCS_RESULTREADCLAUSE.0) as isize;
            DefSubclassProc(h,m,w,LPARAM(l.0 & r));
            return DefSubclassProc(h,m,w,LPARAM(l.0 & !r));
        }
    }
    DefSubclassProc(h,m,w,l)
}}
fn key(vk: u16) { unsafe {
    if vk==0xFFFF { let k=|f| INPUT{r#type:INPUT_MOUSE,Anonymous:INPUT_0{mi:MOUSEINPUT{dx:0,dy:0,mouseData:0,dwFlags:f,time:0,dwExtraInfo:0}}}; let h=GetForegroundWindow(); let mut r=RECT::default(); let _=GetWindowRect(h,&mut r); let _=SetCursorPos((r.left+r.right)/2,(r.top+r.bottom)/2); SendInput(&[k(MOUSEEVENTF_LEFTDOWN),k(MOUSEEVENTF_LEFTUP)], size_of::<INPUT>() as i32); return; }
    if vk==0xFFFE { let h=GetForegroundWindow(); let _=ShowWindow(h,SW_MINIMIZE); let _=ShowWindow(h,SW_RESTORE); let _=SetForegroundWindow(h); return; }
    let scan = if vk==0x15 {0x72} else { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let ext = if matches!(vk, 0x25..=0x28) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let k = |f| INPUT{r#type:INPUT_KEYBOARD,Anonymous:INPUT_0{ki:KEYBDINPUT{wVk:VIRTUAL_KEY(vk),wScan:scan,dwFlags:f|ext,time:0,dwExtraInfo:0}}};
    let n = SendInput(&[k(KEYBD_EVENT_FLAGS(0)),k(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
    if n!=2 { println!("SendInput {n} {:?}", GetLastError()); }
}}
fn raw(keys: &[(u16,u16,bool,bool)]) { for &(vk,scan,ext,up) in keys {
    let mut f=KEYBD_EVENT_FLAGS(0); if ext {f|=KEYEVENTF_EXTENDEDKEY} if up {f|=KEYEVENTF_KEYUP}
    unsafe { SendInput(&[INPUT{r#type:INPUT_KEYBOARD,Anonymous:INPUT_0{ki:KEYBDINPUT{wVk:VIRTUAL_KEY(vk),wScan:scan,dwFlags:f,time:0,dwExtraInfo:0}}}], size_of::<INPUT>() as i32); }
}}
fn main() {
    let fix = std::env::args().nth(1).as_deref()==Some("fix");
    std::panic::set_hook(Box::new(|i| println!("PANIC {i}")));
    Application::new().run(move |cx| {
        unsafe { let r = LoadKeyboardLayoutW(windows::core::w!("00000412"), KLF_ACTIVATE); println!("layout {r:?}"); }
        let handle = cx.open_window(WindowOptions::default(), |window, cx| {
            let e = cx.new(|cx| Field{focus:cx.focus_handle(),content:String::new(),sel:0..0,marked:None});
            window.focus(&e.read(cx).focus.clone()); window.activate_window(); e
        }).unwrap();
        let hwnd = handle.update(cx, |_, w, _| { let h = raw_window_handle::HasWindowHandle::window_handle(w).unwrap(); let raw_window_handle::RawWindowHandle::Win32(h)=h.as_raw() else {panic!()}; h.hwnd.get() }).unwrap();
        unsafe { println!("subclass {:?}", SetWindowSubclass(HWND(hwnd as _), Some(spy), 1, fix as usize)); let _ = SetForegroundWindow(HWND(hwnd as _)); }
        cx.spawn(async move |cx| {
            let timers = cx.background_executor().clone();
            let wait = |ms: u64| timers.timer(Duration::from_millis(ms));
            wait(2000).await;
            unsafe { let h=HWND(hwnd as _); println!("foreground ours {} focus {:?} layout {:?}", GetForegroundWindow()==h, GetFocus(), GetKeyboardLayout(0)); 
              let c=ImmGetContext(h); let (mut a,mut s)=(IME_CONVERSION_MODE(0),IME_SENTENCE_MODE(0)); let _=ImmGetConversionStatus(c,Some(&mut a),Some(&mut s)); println!("open {:?} conv {:?} ctx {:?}", ImmGetOpenStatus(c), a, c); let _=ImmReleaseContext(h,c); }
            const H: u16 = 0x15;
            let k = |s: &str| s.chars().map(|c| match c { '~'=>H, '<'=>0x25, '_'=>0x20, '!'=>0x0d, '^'=>0x08, '@'=>0xFFFF, '|'=>0xFFFE, 'E'=>0xF001, 'H'=>0xF002, 'C'=>0xF003, 'O'=>0xF004, 'X'=>0xF005, 'R'=>0xF006, 'S'=>0xF007, 'M'=>0xF008, 'P'=>0xF009, c=>c.to_ascii_uppercase() as u16}).collect::<Vec<_>>();
            let hw = hwnd;
            let state = move || unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let (mut a,mut s)=(IME_CONVERSION_MODE(0),IME_SENTENCE_MODE(0)); let _=ImmGetConversionStatus(c,Some(&mut a),Some(&mut s)); let o=ImmGetOpenStatus(c); let _=ImmReleaseContext(h,c); format!("open {} conv {}", o.0, a.0) };
            for gap in [200u64, 60] { for script in ["soEpcHdptj_", "soXpcOdptj_", "soEpcH", "soRpcRdptj_", "soSpcSdptj_", "soMpcMdptj_", "soCdptj_", "soPso_", "soEPso_", "so~pc~d"] {
                println!("=== {script} gap {gap}");
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); println!("set {:?} {:?}", ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)), ImmSetOpenStatus(c, true)); let _=ImmReleaseContext(h,c); }
                wait(200).await; println!("{}", state());
                for vk in k(script) { println!(" key {vk:#x}");
                    match vk {
                        0xF001..=0xF005 => unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); match vk {
                            0xF001 => { let _=ImmSetConversionStatus(c, IME_CONVERSION_MODE(0), IME_SENTENCE_MODE(0)); }
                            0xF002 => { let _=ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)); }
                            0xF003 => { let _=ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_COMPLETE, 0); }
                            0xF004 => { let _=ImmSetOpenStatus(c, true); }
                            _ => { let _=ImmSetOpenStatus(c, false); } } let _=ImmReleaseContext(h,c); },
                        0xF006 => raw(&[(0x15,0x38,true,false),(0x15,0x38,true,true)]),
                        0xF007 => raw(&[(0x10,0x2a,false,false),(0x20,0x39,false,false),(0x20,0x39,false,true),(0x10,0x2a,false,true)]),
                        0xF008 => raw(&[(0xA5,0x38,true,false),(0xA5,0x38,true,true)]),
                        0xF009 => { let _ = handle.update(cx, |_,_,_| unsafe { let h=HWND(hw as _); let _=ImmAssociateContextEx(h, HIMC::default(), 0); println!("  associated none"); let _=ImmAssociateContextEx(h, HIMC::default(), IACE_DEFAULT); }); }
                        _ => key(vk),
                    }
                    wait(gap).await; println!("  [{}]", state()); }
                wait(500).await;
                let _ = handle.update(cx, |f,_,_| { println!("RESULT {script} gap {gap}: {:?} marked {:?}", f.content, f.marked); f.content.clear(); f.sel=0..0; f.marked=None; });
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let _=ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0); let _=ImmReleaseContext(h,c); }
                wait(200).await;
                let _ = handle.update(cx, |f,_,_| { f.content.clear(); f.sel=0..0; f.marked=None; });
            }}
            std::process::exit(0);
        }).detach();
    });
}
