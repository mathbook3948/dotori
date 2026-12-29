use std::ops::Range;
use std::time::Duration;
use gpui::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Field { idle: FocusHandle, masked: std::cell::Cell<bool>, refuse: bool, held: std::cell::Cell<bool>, hwnd: isize, quiet: bool, focus: FocusHandle, content: String, sel: Range<usize>, marked: Option<Range<usize>> }
fn b(s: &str, o: usize) -> usize { let (mut u8_, mut u16_) = (0,0); for c in s.chars() { if u16_ >= o {break} u16_ += c.len_utf16(); u8_ += c.len_utf8(); } u8_ }
fn u(s: &str, o: usize) -> usize { s[..o].encode_utf16().count() }
impl EntityInputHandler for Field {
    fn text_for_range(&mut self, r: Range<usize>, a: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> { a.replace(r.clone()); Some(self.content[b(&self.content,r.start)..b(&self.content,r.end)].into()) }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> { Some(UTF16Selection{range:u(&self.content,self.sel.start)..u(&self.content,self.sel.end),reversed:false}) }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> { self.marked.as_ref().map(|m| u(&self.content,m.start)..u(&self.content,m.end)) }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) { if !self.quiet { println!("    unmark"); } self.marked=None; }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, t: &str, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| b(&self.content,r.start)..b(&self.content,r.end)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.content.replace_range(r.clone(), t); self.marked=None; self.sel=r.start+t.len()..r.start+t.len();
        if !self.quiet { println!("    replace {t:?} -> {:?}", self.content); } cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, t: &str, s: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| b(&self.content,r.start)..b(&self.content,r.end)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.content.replace_range(r.clone(), t); self.marked=(!t.is_empty()).then(|| r.start..r.start+t.len());
        self.sel = s.map(|s| r.start+b(t,s.start)..r.start+b(t,s.end)).unwrap_or(r.start+t.len()..r.start+t.len());
        if !self.quiet { println!("    mark {t:?} -> {:?} marked {:?} sel {:?}", self.content, self.marked, self.sel); } cx.notify();
    }
    #[cfg(feature="g3")] fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool { !self.refuse }
    fn bounds_for_range(&mut self, _: Range<usize>, e: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> { Some(e) }
    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { None }
}
impl Focusable for Field { fn focus_handle(&self,_:&App)->FocusHandle{self.focus.clone()} }
impl Render for Field { fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    { use std::sync::atomic::Ordering::Relaxed; FRAMES.fetch_add(1,Relaxed); let load=LOAD.load(Relaxed); let t=std::time::Instant::now(); while t.elapsed()<Duration::from_millis(load) { std::hint::spin_loop(); } }
    let e = cx.entity(); let f = self.focus.clone(); let (idle, e2) = (self.idle.clone(), cx.entity());
    div().size_full().bg(rgb(0xffffff)).child(div().size(px(10.)).track_focus(&idle)).track_focus(&self.focus).child(canvas(|_,_,_|(), move |bounds,_,window,cx| { window.handle_input(&f, ElementInputHandler::new(bounds, e.clone()), cx); let v=e2.read(cx); let want=v.masked.get() && f.is_focused(window); if want!=v.held.get() { v.held.set(want); let r=unsafe{ImmAssociateContextEx(HWND(v.hwnd as _), HIMC::default(), if want {0} else {IACE_DEFAULT})}; println!("  hold plain keys {want} {r:?}"); } }).size_full())
}}

unsafe extern "system" fn spy(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, fix: usize) -> LRESULT { unsafe {
    let name = match m { WM_KEYDOWN=>"KEYDOWN", WM_KEYUP=>"KEYUP", WM_CHAR=>"CHAR", WM_IME_STARTCOMPOSITION=>"IME_START", WM_IME_ENDCOMPOSITION=>"IME_END", WM_IME_COMPOSITION=>"IME_COMP", WM_IME_NOTIFY=>"IME_NOTIFY", WM_IME_CHAR=>"IME_CHAR", WM_IME_REQUEST=>"IME_REQUEST", WM_IME_SETCONTEXT=>"SETCONTEXT", WM_KILLFOCUS=>"KILLFOCUS", WM_SETFOCUS=>"SETFOCUS", WM_INPUTLANGCHANGE=>"LANGCHANGE", WM_LBUTTONDOWN=>"LDOWN", _=>"" };
    if !name.is_empty() && !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        let v = if m==WM_KEYDOWN && w.0==0xE5 { ImmGetVirtualKey(h) } else { 0 };
        println!("  {name} w={:#x} l={:#x} vk={v:#x} sent={}", w.0, l.0, InSendMessage().as_bool());
    }
    if fix==1 {
        if m==WM_KEYDOWN && w.0==0xE5 {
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
#[cfg(feature="g3")] fn app() -> Application { gpui_platform::application() }
#[cfg(not(feature="g3"))] fn app() -> Application { Application::new() }
#[cfg(feature="g3")] macro_rules! focus { ($w:expr,$f:expr,$cx:expr) => { $w.focus($f,$cx) } }
#[cfg(not(feature="g3"))] macro_rules! focus { ($w:expr,$f:expr,$cx:expr) => { { let _=&$cx; $w.focus($f) } } }
static LOAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WORST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn main() {
    let fix = std::env::args().nth(1).as_deref()==Some("fix");
    std::panic::set_hook(Box::new(|i| println!("PANIC {i}")));
    app().run(move |cx| {
        unsafe { let r = LoadKeyboardLayoutW(windows::core::w!("00000412"), KLF_ACTIVATE); println!("layout {r:?}"); }
        cx.spawn(async move |cx| {
            let opened = cx.update(|cx| cx.open_window(WindowOptions::default(), |window, cx| {
                let e = cx.new(|cx| Field{idle:cx.focus_handle(),masked:Default::default(),refuse:false,held:Default::default(),hwnd:0,quiet:false,focus:cx.focus_handle(),content:String::new(),sel:0..0,marked:None});
                let f = e.read(cx).focus.clone(); focus!(window,&f,cx); window.activate_window(); e
            }));
            #[cfg(feature="g3")] let handle = opened.await.unwrap();
            #[cfg(not(feature="g3"))] let handle = opened.unwrap().unwrap();
            let hwnd = handle.update(cx, |f, w, _| { let h = raw_window_handle::HasWindowHandle::window_handle(w).unwrap(); let raw_window_handle::RawWindowHandle::Win32(h)=h.as_raw() else {panic!()}; f.hwnd=h.hwnd.get() as isize; h.hwnd.get() }).unwrap();
            unsafe { println!("subclass {:?}", SetWindowSubclass(HWND(hwnd as _), Some(spy), 1, fix as usize)); let _ = SetForegroundWindow(HWND(hwnd as _)); }
            let timers = cx.background_executor().clone();
            let wait = |ms: u64| timers.timer(Duration::from_millis(ms));
            wait(2000).await;
            unsafe { let h=HWND(hwnd as _); println!("foreground ours {} focus {:?} layout {:?}", GetForegroundWindow()==h, GetFocus(), GetKeyboardLayout(0)); 
              let c=ImmGetContext(h); let (mut a,mut s)=(IME_CONVERSION_MODE(0),IME_SENTENCE_MODE(0)); let _=ImmGetConversionStatus(c,Some(&mut a),Some(&mut s)); println!("open {:?} conv {:?} ctx {:?}", ImmGetOpenStatus(c), a, c); let _=ImmReleaseContext(h,c); }
            const H: u16 = 0x15;
            let k = |s: &str| s.chars().map(|c| match c { '~'=>H, '<'=>0x25, '_'=>0x20, '!'=>0x0d, '^'=>0x08, '@'=>0xFFFF, '|'=>0xFFFE, c=>c.to_ascii_uppercase() as u16}).collect::<Vec<_>>();
            let hw = hwnd;
            let state = move || unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let (mut a,mut s)=(IME_CONVERSION_MODE(0),IME_SENTENCE_MODE(0)); let _=ImmGetConversionStatus(c,Some(&mut a),Some(&mut s)); let o=ImmGetOpenStatus(c); let _=ImmReleaseContext(h,c); format!("open {} conv {}", o.0, a.0) };
            for gap in [120u64, 40] { for script in ["so~pc~dptj_", "so~pc~~dptj_", "so~pc_~", "dkssud~pc~dptj_", "so~~so_", "so~<~so_", "so~@~so_", "so~|~so_", "so~!pc~so_", "so~^^~so_", "gksrmf dlqfur_"] {
                println!("=== {script} gap {gap}");
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); println!("set {:?} {:?}", ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)), ImmSetOpenStatus(c, true)); let _=ImmReleaseContext(h,c); }
                wait(200).await; println!("{}", state());
                for vk in k(script) { println!(" key {vk:#x}"); key(vk); wait(gap).await; println!("  [{}]", state()); }
                wait(500).await;
                let _ = handle.update(cx, |f,_,_| { println!("RESULT {script} gap {gap}: {:?} marked {:?}", f.content, f.marked); f.content.clear(); f.sel=0..0; f.marked=None; });
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let _=ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0); let _=ImmReleaseContext(h,c); }
                wait(200).await;
                let _ = handle.update(cx, |f,_,_| { f.content.clear(); f.sel=0..0; f.marked=None; });
            }}
            // password field: focus comes from a part that takes no text
            for (name, masked, refuse) in [("plain field after a part without text",false,false),("password held as dotori does",true,false),("password that refuses text input",false,true)] {
                let _ = handle.update(cx, |f,w,cx| { f.content.clear(); f.marked=None; f.sel=0..0; let i=f.idle.clone(); focus!(w,&i,cx); cx.notify(); });
                wait(500).await;
                let _ = handle.update(cx, |f,w,cx| { f.masked.set(masked); f.refuse=refuse; let i=f.focus.clone(); focus!(w,&i,cx); cx.notify(); });
                wait(500).await;
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); println!("=== {name}: context {:?}", c); let _=(ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)), ImmSetOpenStatus(c, true)); let _=ImmReleaseContext(h,c); }
                for vk in k("so1a") { key(vk); wait(100).await; }
                wait(300).await;
                let _ = handle.update(cx, |f,_,_| println!("RESULT {name}: {:?} marked {:?}", f.content, f.marked));
                let _ = handle.update(cx, |f,_,cx| { f.masked.set(false); f.refuse=false; cx.notify(); });
                wait(300).await;
            }
            // speed: keys from another thread, order must hold
            QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = handle.update(cx, |f,_,_| f.quiet=true);
            let wd = hwnd as isize;
            std::thread::spawn(move || loop { let t=std::time::Instant::now(); let r=unsafe{SendMessageTimeoutW(HWND(wd as _), WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, 3000, None)}; if r.0==0 { println!("HANG the window answers nothing for 3 s"); } WORST.fetch_max(t.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed); if r.0!=0 && t.elapsed()>Duration::from_millis(300) { println!("SLOW {:?}", t.elapsed()); } std::thread::sleep(Duration::from_millis(100)); });
            for gap in [20u64, 5, 0] {
                let _ = handle.update(cx, |f,_,_| { f.content.clear(); f.sel=0..0; f.marked=None; });
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let _=(ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)), ImmSetOpenStatus(c, true)); let _=ImmReleaseContext(h,c); }
                let keys = k(&"so~pc~dptj_".repeat(40));
                let (done, finished) = std::sync::mpsc::channel();
                std::thread::spawn(move || { for vk in keys { key(vk); if gap>0 { std::thread::sleep(Duration::from_millis(gap)); } } let _=done.send(()); });
                while finished.try_recv().is_err() { wait(100).await; }
                wait(1500).await;
                let _ = handle.update(cx, |f,_,_| { let want="내pc에서 ".repeat(40); println!("RESULT speed gap {gap}: {} {:?}", if f.content==want {"ORDER KEPT"} else {"DIFFERS"}, f.content.chars().take(60).collect::<String>()); });
            }
            // random keys, clicks and window switches
            let keys: Vec<u16> = { let all=k("rsfaqtdwczxvgkojpuhynbml~~~~~___^^<<!@@|1a"); let mut x=0x9e3779b97f4a7c15u64; (0..4000).map(|_| { x^=x<<13; x^=x>>7; x^=x<<17; all[(x%all.len() as u64) as usize] }).collect() };
            let (done, finished) = std::sync::mpsc::channel();
            std::thread::spawn(move || { for vk in keys { key(vk); std::thread::sleep(Duration::from_millis(8)); } let _=done.send(()); });
            while finished.try_recv().is_err() { wait(200).await; }
            wait(1000).await;
            let _ = handle.update(cx, |f,_,_| println!("RESULT random: alive, {} letters", f.content.chars().count()));
            // an answer keeps coming in and the window draws again and again while a syllable is composed
            for (load, tasks, moves) in [(0u64, 0usize, false), (5, 50, false), (30, 200, false), (5, 50, true)] {
                use std::sync::atomic::Ordering::Relaxed;
                LOAD.store(load, Relaxed); WORST.store(0, Relaxed); FRAMES.store(0, Relaxed);
                let _ = handle.update(cx, |f,w,cx| { f.content.clear(); f.sel=0..0; f.marked=None; let i=f.focus.clone(); focus!(w,&i,cx); });
                unsafe { let h=HWND(hw as _); let c=ImmGetContext(h); let _=(ImmSetConversionStatus(c, IME_CONVERSION_MODE(1), IME_SENTENCE_MODE(0)), ImmSetOpenStatus(c, true)); let _=ImmReleaseContext(h,c); }
                let keys = k(&"so~pc~dptj_".repeat(25));
                let (done, finished) = std::sync::mpsc::channel();
                std::thread::spawn(move || { for vk in keys { key(vk); std::thread::sleep(Duration::from_millis(30)); } let _=done.send(()); });
                let mut tick=0u64;
                loop {
                    let over = finished.try_recv().is_ok();
                    for _ in 0..tasks { cx.spawn(async move |cx| { let _ = handle.update(cx, |_,_,cx| cx.notify()); }).detach(); }
                    let _ = handle.update(cx, |f,w,cx| { if moves && tick%40==20 { let i=f.idle.clone(); focus!(w,&i,cx); } if moves && tick%40==24 { let i=f.focus.clone(); focus!(w,&i,cx); } cx.notify(); });
                    tick+=1; if over { break; } wait(4).await;
                }
                LOAD.store(0, Relaxed); wait(2500).await;
                let _ = handle.update(cx, |f,_,_| { let want="내pc에서 ".repeat(25); println!("RESULT redraw load {load} ms, {tasks} tasks, focus moves {moves}: {} worst answer {} ms, {} frames {:?}", if f.content==want {"ORDER KEPT"} else {"DIFFERS"}, WORST.load(Relaxed), FRAMES.load(Relaxed), f.content.chars().take(50).collect::<String>()); });
            }
            std::process::exit(0);
        }).detach();
    });
}
