//! Where the thread that runs the windows is when it stops answering, found out from outside it.

use std::time::Duration;

/// What a watch over the windows found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stall {
    /// Windows holds a window of the thread for one that does not answer: the thread has asked
    /// for no message for five seconds.
    Began,
    /// Where the thread is, `after` the watch noticed. `worked` is how much processor time it took
    /// in all, by which two of these tell a thread that waits from one that turns round and
    /// round. `calls` are the calls it is in, the innermost first, each as a module's file name
    /// and the place in it, or none where the thread cannot be read. No value a call holds is
    /// among them, so nothing the owner wrote is either.
    Where {
        after: Duration,
        worked: Duration,
        calls: Vec<String>,
    },
    /// The thread answers again, `after` the watch noticed.
    Over { after: Duration },
}

/// From now on, tells `found` on a thread of its own whenever the windows of this thread stop
/// answering and answer again. It must be called on the thread that runs the windows, which it
/// asks for nothing. Elsewhere than on Windows with an x86-64 processor it does nothing.
pub fn watch_for_stalls(found: impl FnMut(Stall) + Send + 'static) -> Result<(), String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        watch::start(found)
    }
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        drop(found);
        Ok(())
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod watch {
    use std::ops::Range;
    use std::path::Path;
    use std::thread;
    use std::time::Duration;
    use std::time::Instant;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::System::Diagnostics::Debug::CONTEXT;
    use windows::Win32::System::Diagnostics::Debug::CONTEXT_FULL_AMD64;
    use windows::Win32::System::Diagnostics::Debug::GetThreadContext;
    use windows::Win32::System::Diagnostics::Debug::RTL_VIRTUAL_UNWIND_HANDLER_TYPE;
    use windows::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;
    use windows::Win32::System::Diagnostics::Debug::RtlVirtualUnwind;
    use windows::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows::Win32::System::LibraryLoader::GetModuleHandleExW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::System::Threading::GetCurrentThreadStackLimits;
    use windows::Win32::System::Threading::OpenThread;
    use windows::Win32::System::Threading::ResumeThread;
    use windows::Win32::System::Threading::SuspendThread;
    use windows::Win32::System::Threading::THREAD_GET_CONTEXT;
    use windows::Win32::System::Threading::THREAD_QUERY_INFORMATION;
    use windows::Win32::System::Threading::THREAD_SUSPEND_RESUME;
    use windows::Win32::UI::WindowsAndMessaging::EnumThreadWindows;
    use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
    use windows::core::BOOL;
    use windows::core::PCWSTR;

    use super::Stall;

    const PAUSE: Duration = Duration::from_secs(1);
    const LOOKS: [Duration; 3] = [
        Duration::ZERO,
        Duration::from_secs(2),
        Duration::from_secs(10),
    ];
    const DEEPEST: usize = 128;
    const WORD: usize = size_of::<u64>();

    pub(super) fn start(mut found: impl FnMut(Stall) + Send + 'static) -> Result<(), String> {
        let watched = Watched::this_thread()?;
        thread::Builder::new()
            .name(String::from("stalls"))
            .spawn(move || {
                loop {
                    thread::sleep(PAUSE);
                    if watched.hangs() {
                        follow(&watched, &mut found);
                    }
                }
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn follow(watched: &Watched, found: &mut impl FnMut(Stall)) {
        let noticed = Instant::now();
        found(Stall::Began);
        let mut looks = LOOKS.into_iter().peekable();
        while watched.hangs() {
            if looks.next_if(|at| noticed.elapsed() >= *at).is_some() {
                found(Stall::Where {
                    after: noticed.elapsed(),
                    worked: crate::windows_thread::cpu_time_of(watched.thread).unwrap_or_default(),
                    calls: watched.calls(),
                });
            }
            thread::sleep(PAUSE);
        }
        found(Stall::Over {
            after: noticed.elapsed(),
        });
    }

    pub(super) struct Watched {
        id: u32,
        thread: HANDLE,
        stack: Range<usize>,
    }

    // ast-grep-ignore
    // SAFETY: a thread handle may be used from any thread, and the rest are numbers.
    unsafe impl Send for Watched {}

    impl Drop for Watched {
        fn drop(&mut self) {
            // ast-grep-ignore
            // SAFETY: the handle is this value's own, and nothing uses it after this.
            let _ = unsafe { CloseHandle(self.thread) };
        }
    }

    impl Watched {
        pub(super) fn this_thread() -> Result<Self, String> {
            let (mut low, mut high) = (0, 0);
            // ast-grep-ignore
            // SAFETY: both limits go to live locals.
            unsafe { GetCurrentThreadStackLimits(&raw mut low, &raw mut high) };
            // ast-grep-ignore
            // SAFETY: the call takes nothing.
            let id = unsafe { GetCurrentThreadId() };
            let rights = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
            // ast-grep-ignore
            // SAFETY: the call takes only numbers, and the handle it gives is closed on drop.
            let thread =
                unsafe { OpenThread(rights, false, id) }.map_err(|error| error.to_string())?;
            Ok(Self {
                id,
                thread,
                stack: low..high,
            })
        }

        fn hangs(&self) -> bool {
            let mut hangs = false;
            // ast-grep-ignore
            // SAFETY: `one_hangs` runs only within this call, while the flag it is given lives.
            let _ = unsafe {
                EnumThreadWindows(
                    self.id,
                    Some(one_hangs),
                    LPARAM((&raw mut hangs).expose_provenance().cast_signed()),
                )
            };
            hangs
        }

        pub(super) fn calls(&self) -> Vec<String> {
            // ast-grep-ignore
            // The thread stands still only while its stack is copied, since looking a call up takes locks that it may hold.
            self.copied().map(Copied::calls).unwrap_or_default()
        }

        fn copied(&self) -> Option<Copied> {
            // ast-grep-ignore
            // Twice the stack: one step up a stack that makes no sense may read past the copy, and the zeros after it end the walk.
            let mut words = vec![0_u64; 2 * self.stack.len() / WORD];
            let mut at = Registers(CONTEXT {
                ContextFlags: CONTEXT_FULL_AMD64,
                ..CONTEXT::default()
            });
            // ast-grep-ignore
            // SAFETY: the handle has the right to stop the thread, which goes on again below.
            if unsafe { SuspendThread(self.thread) } == u32::MAX {
                return None;
            }
            // ast-grep-ignore
            // SAFETY: the registers go to a live local that is aligned as they need.
            let read = unsafe { GetThreadContext(self.thread, &raw mut at.0) }.is_ok();
            let top = usize::try_from(at.0.Rsp).unwrap_or_default();
            let inside = read && self.stack.contains(&top) && top.is_multiple_of(WORD);
            let used = if inside {
                (self.stack.end - top) / WORD
            } else {
                0
            };
            // ast-grep-ignore
            // SAFETY: from its top to its end the stack of a thread is there to read, the thread stands still and so does not write it, and there is room for the whole stack.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    std::ptr::with_exposed_provenance::<u64>(if inside { top } else { WORD }),
                    words.as_mut_ptr(),
                    used,
                );
            }
            // ast-grep-ignore
            // SAFETY: this thread stopped it above, once.
            unsafe { ResumeThread(self.thread) };
            inside.then(|| Copied::new(words, at, top..self.stack.end))
        }
    }

    unsafe extern "system" fn one_hangs(window: HWND, hangs: LPARAM) -> BOOL {
        // ast-grep-ignore
        // SAFETY: the call takes any window handle, also one that is gone.
        let hung = unsafe { IsHungAppWindow(window) }.as_bool();
        if hung {
            let hangs = std::ptr::with_exposed_provenance_mut::<bool>(hangs.0.cast_unsigned());
            // ast-grep-ignore
            // SAFETY: `hangs` is the flag of the call that runs this, which waits for it.
            unsafe { hangs.write(true) };
        }
        BOOL::from(!hung)
    }

    #[repr(C, align(16))]
    struct Registers(CONTEXT);

    struct Copied {
        words: Vec<u64>,
        at: Registers,
        from: Range<usize>,
    }

    impl Copied {
        fn new(words: Vec<u64>, at: Registers, from: Range<usize>) -> Self {
            let mut copied = Self { words, at, from };
            let moved = copied.moved();
            copied.words.iter_mut().for_each(&moved);
            let at = &mut copied.at.0;
            for register in [
                &mut at.Rsp,
                &mut at.Rbp,
                &mut at.Rbx,
                &mut at.Rsi,
                &mut at.Rdi,
                &mut at.R12,
                &mut at.R13,
                &mut at.R14,
                &mut at.R15,
            ] {
                moved(register);
            }
            copied
        }

        // ast-grep-ignore
        // Every address into the stack becomes the same place in the copy, so walking up the calls never reads the stack itself.
        fn moved(&self) -> impl Fn(&mut u64) + use<> {
            let from = self.from.start as u64..self.from.end as u64;
            let to = self.words.as_ptr().expose_provenance() as u64;
            move |word| {
                if from.contains(word) {
                    *word = *word - from.start + to;
                }
            }
        }

        fn calls(mut self) -> Vec<String> {
            let mut calls = Vec::new();
            while calls.len() < DEEPEST {
                let Some(module) = Module::at(self.at.0.Rip) else {
                    break;
                };
                calls.push(module.name(self.at.0.Rip));
                if !self.leave(calls.len() == 1) {
                    break;
                }
            }
            calls
        }

        fn leave(&mut self, innermost: bool) -> bool {
            let start = self.words.as_ptr().expose_provenance() as u64;
            let copy = start..start + self.from.len() as u64;
            let at = &mut self.at.0;
            let mut base = 0;
            // ast-grep-ignore
            // SAFETY: the call reads only the tables of the module at `Rip`, which the caller holds loaded.
            let function = unsafe { RtlLookupFunctionEntry(at.Rip, &raw mut base, None) };
            if function.is_null() {
                // ast-grep-ignore
                // Only a function that calls nothing and keeps nothing has no entry, and its caller's address is on top.
                if !innermost || !copy.contains(&at.Rsp) {
                    return false;
                }
                let on_top = usize::try_from(at.Rsp - copy.start).unwrap_or(usize::MAX) / WORD;
                let Some(caller) = self.words.get(on_top) else {
                    return false;
                };
                at.Rip = *caller;
                at.Rsp += WORD as u64;
            } else {
                // ast-grep-ignore
                // SAFETY: the entry and the unwind data it names are tables of the module at `Rip`, which the caller holds loaded, and the frame register is in the low half of the fourth byte.
                let frame_register = unsafe {
                    let data = (*function).Anonymous.UnwindInfoAddress;
                    std::ptr::with_exposed_provenance::<u8>(
                        usize::try_from(base + u64::from(data)).unwrap_or_default(),
                    )
                    .add(3)
                    .read()
                } & 0xf;
                let frame_at = match frame_register {
                    0 => at.Rsp,
                    3 => at.Rbx,
                    5 => at.Rbp,
                    6 => at.Rsi,
                    7 => at.Rdi,
                    12 => at.R12,
                    13 => at.R13,
                    14 => at.R14,
                    15 => at.R15,
                    _ => return false,
                };
                if !copy.contains(&frame_at) {
                    return false;
                }
                let mut data = std::ptr::null_mut();
                let mut frame = 0;
                // ast-grep-ignore
                // SAFETY: the entry is the one of `Rip`, in a module the caller holds loaded, and the register its frame is found by points into the copied stack, which has as many zeros after it as a stack is long.
                unsafe {
                    RtlVirtualUnwind(
                        RTL_VIRTUAL_UNWIND_HANDLER_TYPE(0),
                        base,
                        at.Rip,
                        function,
                        at,
                        &raw mut data,
                        &raw mut frame,
                        None,
                    )
                };
            }
            at.Rip != 0 && copy.contains(&at.Rsp)
        }
    }

    struct Module(HMODULE);

    impl Drop for Module {
        fn drop(&mut self) {
            // ast-grep-ignore
            // SAFETY: this value holds the module loaded once, and nothing uses it after this.
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }

    impl Module {
        fn at(address: u64) -> Option<Self> {
            let mut module = HMODULE::default();
            // ast-grep-ignore
            // SAFETY: with this flag the name is an address the call only compares, and the module goes to a live local.
            unsafe {
                GetModuleHandleExW(
                    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                    PCWSTR(std::ptr::with_exposed_provenance(
                        usize::try_from(address).ok()?,
                    )),
                    &raw mut module,
                )
            }
            .ok()?;
            Some(Self(module))
        }

        fn name(&self, address: u64) -> String {
            let mut path = [0; 1024];
            // ast-grep-ignore
            // SAFETY: the module is loaded, and the path goes to a live local.
            let length = unsafe { GetModuleFileNameW(Some(self.0), &mut path) };
            let path = String::from_utf16_lossy(&path[..usize::try_from(length).unwrap_or(0)]);
            let file = Path::new(&path).file_name().unwrap_or_default();
            let into = address.wrapping_sub(self.0.0.expose_provenance() as u64);
            format!("{}+{into:#x}", file.display())
        }
    }
}

#[cfg(all(test, target_os = "windows", target_arch = "x86_64"))]
#[path = "stall.test.rs"]
mod tests;
