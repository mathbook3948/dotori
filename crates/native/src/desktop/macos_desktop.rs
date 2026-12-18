use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use block2::RcBlock;
use objc2::AllocAnyThread as _;
use objc2::rc::Retained;

use objc2_app_kit::NSApplicationActivationPolicy;
use objc2_app_kit::NSRunningApplication;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::AXError;
use objc2_application_services::AXIsProcessTrusted;
use objc2_application_services::AXIsProcessTrustedWithOptions;
use objc2_application_services::AXUIElement;
use objc2_application_services::AXValue;
use objc2_application_services::AXValueType;
use objc2_application_services::kAXTrustedCheckOptionPrompt;
use objc2_core_foundation::CFArray;
use objc2_core_foundation::CFBoolean;
use objc2_core_foundation::CFDictionary;
use objc2_core_foundation::CFIndex;
use objc2_core_foundation::CFNumber;
use objc2_core_foundation::CFRange;
use objc2_core_foundation::CFRetained;
use objc2_core_foundation::CFString;
use objc2_core_foundation::CFType;
use objc2_core_foundation::CGPoint;
use objc2_core_foundation::CGRect;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGBitmapContextCreate;
use objc2_core_graphics::CGColorSpace;
use objc2_core_graphics::CGContext;
use objc2_core_graphics::CGEvent;
use objc2_core_graphics::CGEventField;
use objc2_core_graphics::CGEventFlags;
use objc2_core_graphics::CGEventSource;
use objc2_core_graphics::CGEventSourceStateID;
use objc2_core_graphics::CGEventTapLocation;
use objc2_core_graphics::CGEventType;
use objc2_core_graphics::CGImage;
use objc2_core_graphics::CGImageAlphaInfo;
use objc2_core_graphics::CGMainDisplayID;
use objc2_core_graphics::CGMouseButton;
use objc2_core_graphics::CGPreflightScreenCaptureAccess;
use objc2_core_graphics::CGRequestScreenCaptureAccess;
use objc2_foundation::NSError;
use objc2_screen_capture_kit::SCContentFilter;
use objc2_screen_capture_kit::SCScreenshotManager;
use objc2_screen_capture_kit::SCShareableContent;
use objc2_screen_capture_kit::SCStreamConfiguration;
use objc2_screen_capture_kit::SCWindow;

use super::Act;
use super::ElementInfo;
use super::Ends;
use super::FoundWindow;
use super::Frame;
use super::Key;
use super::Kind;
use super::Pixels;
use super::Text;
use super::Unread;

const CALL_TIMEOUT_SECONDS: f32 = 1.0;
const CAPTURE_WAIT: Duration = Duration::from_secs(10);
const SECURE_FIELD: &str = "AXSecureTextField";
const MENU_ITEMS: [&str; 2] = ["AXMenuItem", "AXMenuBarItem"];
const SHOWN_DEPTH: usize = 64;
const RAISED: Duration = Duration::from_millis(250);
const COVERED: &str = "another window or element covers it on screen, so it cannot be \
                       clicked; the owner can bring its window to the front";

unsafe extern "C-unwind" {
    fn _AXUIElementGetWindow(element: &AXUIElement, window: *mut u32) -> AXError;
}

type Ax = CFRetained<AXUIElement>;

fn trusted(ask: bool) -> bool {
    if !ask {
        // ast-grep-ignore
        // SAFETY: AXIsProcessTrusted takes nothing and only answers.
        return unsafe { AXIsProcessTrusted() };
    }
    // ast-grep-ignore
    // SAFETY: kAXTrustedCheckOptionPrompt is a constant string HIServices sets up before any code runs.
    let prompt: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
    let options =
        CFDictionary::<CFString, CFBoolean>::from_slices(&[prompt], &[CFBoolean::new(true)]);
    // ast-grep-ignore
    // SAFETY: `options` is a live dictionary of the one key the call reads.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}

fn attribute(element: &AXUIElement, name: &str) -> Result<Option<CFRetained<CFType>>, Unread> {
    let name = CFString::from_str(name);
    let mut value: *const CFType = std::ptr::null();
    // ast-grep-ignore
    // SAFETY: `value` is a live pointer the call fills with a value it retained for us, or leaves null.
    let error = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
    match error {
        // ast-grep-ignore
        // SAFETY: on success the value is a CF object whose one retain is ours.
        AXError::Success => {
            Ok(NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) }))
        }
        AXError::CannotComplete => Err(Unread::Busy),
        AXError::InvalidUIElement => Err(Unread::Gone),
        _ => Ok(None),
    }
}

fn ranged(element: &AXUIElement, location: usize, length: usize) -> Result<Option<String>, Unread> {
    let (Ok(location), Ok(length)) = (CFIndex::try_from(location), CFIndex::try_from(length))
    else {
        return Ok(None);
    };
    let range = CFRange { location, length };
    // ast-grep-ignore
    // SAFETY: the pointer is to a live CFRange, the type the call is told it reads.
    let Some(range) = (unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&range).cast()) })
    else {
        return Ok(None);
    };
    let name = CFString::from_str("AXStringForRange");
    let mut value: *const CFType = std::ptr::null();
    // ast-grep-ignore
    // SAFETY: `value` is a live pointer the call fills with a value it retained for us, or leaves null.
    let error = unsafe {
        element.copy_parameterized_attribute_value(&name, &range, NonNull::from(&mut value))
    };
    match error {
        AXError::Success => {}
        AXError::CannotComplete => return Err(Unread::Busy),
        AXError::InvalidUIElement => return Err(Unread::Gone),
        _ => return Ok(None),
    }
    // ast-grep-ignore
    // SAFETY: on success the value is a CF object whose one retain is ours.
    Ok(NonNull::new(value.cast_mut())
        .map(|value| unsafe { CFRetained::from_raw(value) })
        .and_then(|value| value.downcast::<CFString>().ok())
        .map(|text| text.to_string()))
}

fn text(element: &AXUIElement, name: &str) -> Result<Option<String>, Unread> {
    Ok(attribute(element, name)?
        .and_then(|value| value.downcast::<CFString>().ok())
        .map(|text| text.to_string()))
}

fn flag(element: &AXUIElement, name: &str) -> Result<Option<bool>, Unread> {
    Ok(attribute(element, name)?
        .and_then(|value| value.downcast::<CFBoolean>().ok())
        .map(|flag| flag.as_bool()))
}

fn elements(element: &AXUIElement, name: &str) -> Result<Vec<Ax>, Unread> {
    Ok(attribute(element, name)?
        .and_then(|value| value.downcast::<CFArray>().ok())
        .map(listed)
        .unwrap_or_default())
}

fn running(pid: i32) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .is_some_and(|app| !app.isTerminated())
}

fn children(element: &AXUIElement, most: usize) -> Result<Vec<Ax>, Unread> {
    if most == 0 {
        return Ok(Vec::new());
    }
    let name = CFString::from_str("AXChildren");
    let mut array: *const CFArray = std::ptr::null();
    // ast-grep-ignore
    // SAFETY: `array` is a live pointer the call fills with an array it retained for us, or leaves null.
    let error = unsafe {
        element.copy_attribute_values(
            &name,
            0,
            CFIndex::try_from(most).unwrap_or(CFIndex::MAX),
            NonNull::from(&mut array),
        )
    };
    match error {
        AXError::Success => {}
        AXError::CannotComplete => return Err(Unread::Busy),
        _ => return Ok(Vec::new()),
    }
    // ast-grep-ignore
    // SAFETY: on success the array is a CF object whose one retain is ours.
    Ok(NonNull::new(array.cast_mut())
        .map(|array| listed(unsafe { CFRetained::from_raw(array) }))
        .unwrap_or_default())
}

fn listed(array: CFRetained<CFArray>) -> Vec<Ax> {
    // ast-grep-ignore
    // SAFETY: the arrays the Accessibility API gives hold only CF objects.
    let array = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(array) };
    array
        .iter()
        .filter_map(|item| item.downcast::<AXUIElement>().ok())
        .collect()
}

fn number(window: &AXUIElement) -> Option<u32> {
    let mut number = 0u32;
    // ast-grep-ignore
    // SAFETY: `window` is a live element and `number` a live u32 the call fills.
    let error = unsafe { _AXUIElementGetWindow(window, &raw mut number) };
    (error == AXError::Success).then_some(number)
}

fn app_element(pid: i32) -> Ax {
    // ast-grep-ignore
    // SAFETY: any process id makes an element; one with no app answers no attribute.
    unsafe { AXUIElement::new_application(pid) }
}

fn hold_every_call() {
    // ast-grep-ignore
    // SAFETY: AXUIElementCreateSystemWide takes nothing and gives a new element.
    let everything = unsafe { AXUIElement::new_system_wide() };
    // ast-grep-ignore
    // SAFETY: `everything` is a live element and the timeout a plain number of seconds.
    let _ = unsafe { everything.set_messaging_timeout(CALL_TIMEOUT_SECONDS) };
}

pub(super) fn button_held() -> bool {
    [
        CGMouseButton::Left,
        CGMouseButton::Right,
        CGMouseButton::Center,
    ]
    .into_iter()
    .any(|button| CGEventSource::button_state(CGEventSourceStateID::HIDSystemState, button))
}

pub(super) fn seconds_since_key() -> f64 {
    CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::HIDSystemState,
        CGEventType::KeyDown,
    )
}

pub(super) fn windows() -> Result<Vec<FoundWindow>, Unread> {
    if !trusted(true) {
        return Err(Unread::NotAllowed);
    }
    hold_every_call();
    let mut found = Vec::new();
    for app in NSWorkspace::sharedWorkspace()
        .runningApplications()
        .to_vec()
    {
        if app.activationPolicy() == NSApplicationActivationPolicy::Prohibited {
            continue;
        }
        let pid = app.processIdentifier();
        let Ok(id) = u32::try_from(pid) else {
            continue;
        };
        let name = app
            .localizedName()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let bundle = app.bundleIdentifier().map(|bundle| bundle.to_string());
        let executable = app
            .executableURL()
            .and_then(|url| url.path())
            .map(|path| PathBuf::from(path.to_string()));
        let active = app.isActive();
        let element = app_element(pid);
        for window in elements(&element, "AXWindows").unwrap_or_default() {
            let Some(number) = number(&window) else {
                continue;
            };
            found.push(FoundWindow {
                id: format!("{id}:{number}"),
                pid: id,
                app: name.clone(),
                title: text(&window, "AXTitle").ok().flatten().unwrap_or_default(),
                focused: active && flag(&window, "AXMain").ok().flatten().unwrap_or(false),
                executable: executable.clone(),
                bundle: bundle.clone(),
            });
        }
    }
    Ok(found)
}

pub(super) fn capture(id: &str) -> Result<Pixels, Unread> {
    on_screen(id, "the window's picture", shoot)
}

pub(super) fn frame(id: &str) -> Result<Frame, Unread> {
    on_screen(id, "where the window is", |window, sender| {
        let _ = sender.send(Ok(framed(window)));
    })
}

fn on_screen<T: Send + 'static>(
    id: &str,
    what: &'static str,
    then: fn(&SCWindow, Sender<Result<T, Unread>>),
) -> Result<T, Unread> {
    let (_, number) = id.split_once(':').ok_or(Unread::Gone)?;
    let number: u32 = number.parse().map_err(|_| Unread::Gone)?;
    if !objc2::available!(macos = 14.0) {
        return Err(Unread::NoCapture);
    }
    if !CGPreflightScreenCaptureAccess() {
        CGRequestScreenCaptureAccess();
        return Err(Unread::ScreenNotAllowed);
    }
    open_window_server_connection();
    let (sender, answer) = mpsc::channel();
    let listed = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // ast-grep-ignore
            // SAFETY: ScreenCaptureKit hands either a live content object or null, alive for this call.
            let Some(content) = (unsafe { content.as_ref() }) else {
                let _ = sender.send(Err(failed_with("macOS did not list its windows", error)));
                return;
            };
            match numbered(content, number) {
                Some(window) => then(&window, sender.clone()),
                None => {
                    let _ = sender.send(Err(Unread::Gone));
                }
            }
        },
    );
    // ast-grep-ignore
    // SAFETY: the block is a live completion handler that ScreenCaptureKit copies before returning.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&listed) };
    answer.recv_timeout(CAPTURE_WAIT).unwrap_or_else(|_| {
        Err(Unread::Failed(format!(
            "macOS did not hand over {what} in time"
        )))
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a window's place and size in points fit 32 bits"
)]
fn framed(window: &SCWindow) -> Frame {
    // ast-grep-ignore
    // SAFETY: the window is a live SCWindow, and its frame a plain property.
    let frame = unsafe { window.frame() };
    Frame {
        x: frame.origin.x.round() as i32,
        y: frame.origin.y.round() as i32,
        width: frame.size.width.round().max(0.0) as u32,
        height: frame.size.height.round().max(0.0) as u32,
    }
}

fn open_window_server_connection() {
    let _ = CGMainDisplayID();
}

fn numbered(content: &SCShareableContent, number: u32) -> Option<Retained<SCWindow>> {
    // ast-grep-ignore
    // SAFETY: the content object is alive, and its window list is an array of SCWindow.
    let windows = unsafe { content.windows() };
    (0..windows.count())
        .map(|index| windows.objectAtIndex(index))
        // ast-grep-ignore
        // SAFETY: each window of the list is a live SCWindow.
        .find(|window| unsafe { window.windowID() } == number)
}

fn shoot(window: &SCWindow, sender: Sender<Result<Pixels, Unread>>) {
    let frame = framed(window);
    // ast-grep-ignore
    // SAFETY: the filter is made from a freshly allocated object and a live window.
    let filter = unsafe {
        SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window)
    };
    // ast-grep-ignore
    // SAFETY: the filter is alive; contentRect is a plain property, there from macOS 14, checked before.
    let size = unsafe { filter.contentRect() }.size;
    let held = super::held(
        size.width.round().max(0.0) as u64,
        size.height.round().max(0.0) as u64,
    );
    let (width, height) = match held {
        Ok(held) => held,
        Err(why) => {
            let _ = sender.send(Err(why));
            return;
        }
    };
    // ast-grep-ignore
    // SAFETY: a new configuration is set up here before it is handed over, and nothing else holds it.
    let configuration = unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(width as usize);
        configuration.setHeight(height as usize);
        configuration.setShowsCursor(false);
        configuration.setIgnoreShadowsSingleWindow(true);
        configuration
    };
    let taken = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        // ast-grep-ignore
        // SAFETY: ScreenCaptureKit hands either a live image or null, alive for this call.
        let picture = match unsafe { image.as_ref() } {
            Some(image) => drawn(image, frame),
            None => Err(failed_with(
                "macOS did not take the window's picture",
                error,
            )),
        };
        let _ = sender.send(picture);
    });
    // ast-grep-ignore
    // SAFETY: the filter, configuration and block are alive, and ScreenCaptureKit copies the block before returning.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &configuration,
            Some(&taken),
        );
    }
}

fn failed_with(what: &str, error: *mut NSError) -> Unread {
    // ast-grep-ignore
    // SAFETY: ScreenCaptureKit hands either a live error or null, alive for the call that reads it.
    match unsafe { error.as_ref() } {
        Some(error) => Unread::Failed(format!("{what}: {}", error.localizedDescription())),
        None => Unread::Failed(String::from(what)),
    }
}

fn drawn(image: &CGImage, frame: Frame) -> Result<Pixels, Unread> {
    let (width, height) = super::held(
        CGImage::width(Some(image)) as u64,
        CGImage::height(Some(image)) as u64,
    )?;
    let (across, down) = (width as usize, height as usize);
    let mut rgba = vec![0u8; across * down * 4];
    let space = CGColorSpace::new_device_rgb()
        .ok_or_else(|| Unread::Failed(String::from("no RGB color space")))?;
    // ast-grep-ignore
    // SAFETY: `rgba` holds `down` rows of `across` four-byte pixels and outlives the context, which is dropped below before `rgba` is read.
    let context = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            across,
            down,
            8,
            across * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }
    .ok_or_else(|| Unread::Failed(String::from("no bitmap to draw the window into")))?;
    CGContext::draw_image(
        Some(&context),
        CGRect::new(CGPoint::ZERO, CGSize::new(across as f64, down as f64)),
        Some(image),
    );
    drop(context);
    Ok(Pixels {
        width,
        height,
        rgba,
        frame,
    })
}

#[derive(Debug)]
pub(super) struct Reader;

impl Reader {
    pub(super) fn open(id: &str) -> Result<(Self, Ax), Unread> {
        if !trusted(false) {
            return Err(Unread::NotAllowed);
        }
        let (pid, number) = id.split_once(':').ok_or(Unread::Gone)?;
        let pid: i32 = pid.parse().map_err(|_| Unread::Gone)?;
        let number: u32 = number.parse().map_err(|_| Unread::Gone)?;
        hold_every_call();
        let app = app_element(pid);
        let manual = CFString::from_str("AXManualAccessibility");
        // ast-grep-ignore
        // SAFETY: `app` is a live element, and the value a CF boolean, as the attribute takes.
        let _ = unsafe { app.set_attribute_value(&manual, CFBoolean::new(true)) };
        let windows = elements(&app, "AXWindows").map_err(|unread| {
            if unread == Unread::Busy && !running(pid) {
                Unread::Gone
            } else {
                unread
            }
        })?;
        windows
            .into_iter()
            .find(|window| self::number(window) == Some(number))
            .map(|window| (Self, window))
            .ok_or(Unread::Gone)
    }

    pub(super) fn info(&self, element: &AXUIElement, keep: Ends) -> Result<ElementInfo, Unread> {
        let role = text(element, "AXRole")?.ok_or(Unread::Gone)?;
        let subrole = text(element, "AXSubrole")?;
        let secret = subrole.as_deref() == Some(SECURE_FIELD);
        let name = match text(element, "AXTitle")?.filter(|title| !title.is_empty()) {
            Some(title) => title,
            None => text(element, "AXDescription")?.unwrap_or_default(),
        };
        let checked = if !secret && matches!(role.as_str(), "AXCheckBox" | "AXRadioButton") {
            attribute(element, "AXValue")?
                .and_then(|value| value.downcast::<CFNumber>().ok())
                .and_then(|value| value.as_i64())
                .and_then(|value| match value {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                })
        } else {
            None
        };
        let value = if secret || checked.is_some() {
            None
        } else {
            value(element, keep)?
        };
        let expanded = match flag(element, "AXExpanded")? {
            Some(expanded) => Some(expanded),
            None => flag(element, "AXDisclosing")?,
        };
        Ok(ElementInfo {
            kind: Kind::Ax { role, subrole },
            name,
            value,
            focused: flag(element, "AXFocused")?.unwrap_or(false),
            enabled: flag(element, "AXEnabled")?.unwrap_or(true),
            selected: flag(element, "AXSelected")?.unwrap_or(false),
            checked,
            expanded,
            secret,
        })
    }

    pub(super) fn children(&self, element: &AXUIElement, most: usize) -> Result<Vec<Ax>, Unread> {
        children(element, most)
    }

    pub(super) fn act(&self, element: &AXUIElement, act: Act<'_>) -> Result<(), Unread> {
        let _ = perform(element, "AXScrollToVisible");
        match act {
            Act::Press => {
                let menu_item = text(element, "AXRole")
                    .ok()
                    .flatten()
                    .is_some_and(|role| MENU_ITEMS.contains(&role.as_str()));
                let presses: &[&str] = if menu_item {
                    &["AXPress", "AXPick"]
                } else {
                    &["AXPress"]
                };
                for action in presses {
                    match perform(element, action) {
                        AXError::Success => return Ok(()),
                        AXError::ActionUnsupported => {}
                        AXError::CannotComplete => return Err(Unread::Unanswered),
                        error => return Err(refused("press", error)),
                    }
                }
                click(shown_at(element)?, 1)
            }
            Act::SetText(text) => {
                if !settable(element, "AXValue") {
                    return Err(Unread::NoAction(String::from(
                        "the element's text cannot be changed",
                    )));
                }
                set(element, "AXValue", &CFString::from_str(text))
                    .map_err(|error| refused("set the text of", error))
            }
            Act::Focus => set(element, "AXFocused", CFBoolean::new(true))
                .map_err(|error| refused("focus", error)),
            Act::PressKey(key) => press_key(element, key),
            Act::DoubleClick => match perform(element, "AXOpen") {
                AXError::Success => Ok(()),
                AXError::CannotComplete => Err(Unread::Unanswered),
                _ => click(shown_at(element)?, 2),
            },
        }
    }
}

fn press_key(element: &AXUIElement, key: Key) -> Result<(), Unread> {
    let pid = raise(element)?;
    let _ = set(element, "AXFocused", CFBoolean::new(true));
    let app = app_element(pid);
    if flag(&app, "AXFrontmost")? != Some(true) {
        return Err(Unread::NoAction(String::from(
            "the app could not be brought to the front, so no key was pressed",
        )));
    }
    let focused = attribute(&app, "AXFocusedUIElement")?
        .and_then(|focused| focused.downcast::<AXUIElement>().ok());
    if focused.is_none_or(|focused| *focused != *element) {
        return Err(Unread::NoAction(String::from(
            "the keyboard stayed on another element of the window, so no key was pressed",
        )));
    }
    let code = key_code(key);
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, code, down)
            .ok_or_else(|| Unread::Failed(String::from("macOS made no key event")))?;
        CGEvent::set_flags(Some(&event), CGEventFlags(0));
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

fn key_code(key: Key) -> u16 {
    match key {
        Key::Enter => 36,
        Key::Tab => 48,
        Key::Escape => 53,
        Key::Backspace => 51,
        Key::Delete => 117,
        Key::Space => 49,
        Key::Up => 126,
        Key::Down => 125,
        Key::Left => 123,
        Key::Right => 124,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
    }
}

pub(super) fn click_on(id: &str, x: i32, y: i32, times: usize) -> Result<(), Unread> {
    let (_, window) = Reader::open(id)?;
    let mut pid: i32 = 0;
    // ast-grep-ignore
    // SAFETY: `pid` is a live number the call fills.
    if unsafe { window.pid(NonNull::from(&mut pid)) } != AXError::Success {
        return Err(Unread::Gone);
    }
    let _ = set(&app_element(pid), "AXFrontmost", CFBoolean::new(true));
    let _ = set(&window, "AXMain", CFBoolean::new(true));
    let _ = perform(&window, "AXRaise");
    std::thread::sleep(RAISED);
    let point = CGPoint {
        x: f64::from(x),
        y: f64::from(y),
    };
    if !shows(&window, point)? {
        return Err(Unread::NoAction(String::from(COVERED)));
    }
    click(point, i64::try_from(times).unwrap_or(1))
}

fn raise(element: &AXUIElement) -> Result<i32, Unread> {
    let mut pid: i32 = 0;
    // ast-grep-ignore
    // SAFETY: `pid` is a live number the call fills.
    if unsafe { element.pid(NonNull::from(&mut pid)) } != AXError::Success {
        return Err(Unread::Gone);
    }
    let _ = set(&app_element(pid), "AXFrontmost", CFBoolean::new(true));
    if let Some(window) =
        attribute(element, "AXWindow")?.and_then(|window| window.downcast::<AXUIElement>().ok())
    {
        let _ = set(&window, "AXMain", CFBoolean::new(true));
        let _ = perform(&window, "AXRaise");
    }
    std::thread::sleep(RAISED);
    Ok(pid)
}

fn shown_at(element: &AXUIElement) -> Result<CGPoint, Unread> {
    raise(element)?;
    let (Some(origin), Some(size)) = (
        ax_value::<CGPoint>(element, "AXPosition", AXValueType::CGPoint)?,
        ax_value::<CGSize>(element, "AXSize", AXValueType::CGSize)?,
    ) else {
        return Err(Unread::NoAction(String::from(
            "the element does not tell where it shows, so it cannot be clicked",
        )));
    };
    if size.width < 1.0 || size.height < 1.0 {
        return Err(Unread::NoAction(String::from(
            "the element does not show on screen, so it cannot be clicked",
        )));
    }
    let point = CGPoint {
        x: origin.x + size.width / 2.0,
        y: origin.y + size.height / 2.0,
    };
    if shows(element, point)? {
        Ok(point)
    } else {
        Err(Unread::NoAction(String::from(COVERED)))
    }
}

fn shows(element: &AXUIElement, point: CGPoint) -> Result<bool, Unread> {
    // ast-grep-ignore
    // SAFETY: the system-wide element is made here and lives through the call below.
    let system = unsafe { AXUIElement::new_system_wide() };
    let mut found: *const AXUIElement = std::ptr::null();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "screen points fit a float, as the call takes them"
    )]
    // ast-grep-ignore
    // SAFETY: `found` is a live pointer the call fills with an element it retained for us, or leaves null.
    let error = unsafe {
        system.copy_element_at_position(point.x as f32, point.y as f32, NonNull::from(&mut found))
    };
    if error == AXError::CannotComplete {
        return Err(Unread::Busy);
    }
    // ast-grep-ignore
    // SAFETY: on success the element is one whose one retain is ours.
    let mut shown = NonNull::new(found.cast_mut())
        .filter(|_| error == AXError::Success)
        .map(|found| unsafe { CFRetained::from_raw(found) });
    for _ in 0..SHOWN_DEPTH {
        let Some(at) = shown else {
            break;
        };
        if *at == *element {
            return Ok(true);
        }
        shown =
            attribute(&at, "AXParent")?.and_then(|parent| parent.downcast::<AXUIElement>().ok());
    }
    Ok(false)
}

fn ax_value<T: Default>(
    element: &AXUIElement,
    name: &str,
    kind: AXValueType,
) -> Result<Option<T>, Unread> {
    let Some(value) = attribute(element, name)?.and_then(|value| value.downcast::<AXValue>().ok())
    else {
        return Ok(None);
    };
    let mut read = T::default();
    // ast-grep-ignore
    // SAFETY: `read` is a live value of the type `kind` names, which the call fills.
    let filled = unsafe { value.value(kind, NonNull::from(&mut read).cast()) };
    Ok(filled.then_some(read))
}

fn click(point: CGPoint, times: i64) -> Result<(), Unread> {
    for click in 1..=times {
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            let event = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left)
                .ok_or_else(|| Unread::Failed(String::from("macOS made no click")))?;
            CGEvent::set_integer_value_field(
                Some(&event),
                CGEventField::MouseEventClickState,
                click,
            );
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        }
    }
    Ok(())
}

fn perform(element: &AXUIElement, action: &str) -> AXError {
    let action = CFString::from_str(action);
    // ast-grep-ignore
    // SAFETY: `element` is a live element and `action` a live string naming an action.
    unsafe { element.perform_action(&action) }
}

fn settable(element: &AXUIElement, name: &str) -> bool {
    let name = CFString::from_str(name);
    let mut settable: u8 = 0;
    // ast-grep-ignore
    // SAFETY: `settable` is a live byte the call fills.
    let error = unsafe { element.is_attribute_settable(&name, NonNull::from(&mut settable)) };
    error == AXError::Success && settable != 0
}

fn set(element: &AXUIElement, name: &str, value: &CFType) -> Result<(), AXError> {
    let name = CFString::from_str(name);
    // ast-grep-ignore
    // SAFETY: `element` is a live element, and `value` a live CF object of the kind the attribute takes.
    match unsafe { element.set_attribute_value(&name, value) } {
        AXError::Success => Ok(()),
        error => Err(error),
    }
}

fn refused(what: &str, error: AXError) -> Unread {
    match error {
        AXError::AttributeUnsupported | AXError::ActionUnsupported | AXError::IllegalArgument => {
            Unread::NoAction(format!("the app does not let dotori {what} this element"))
        }
        AXError::InvalidUIElement => Unread::Failed(String::from(
            "the element went away before dotori could act on it",
        )),
        AXError::CannotComplete => Unread::Unanswered,
        error => Unread::Failed(format!(
            "macOS refused to {what} this element ({})",
            error.0
        )),
    }
}

fn value(element: &AXUIElement, keep: Ends) -> Result<Option<Text>, Unread> {
    let count = attribute(element, "AXNumberOfCharacters")?
        .and_then(|count| count.downcast::<CFNumber>().ok())
        .and_then(|count| count.as_i64())
        .and_then(|count| usize::try_from(count).ok());
    if let Some(count) = count
        && count > keep.head + keep.tail
    {
        let Some(head) = ranged(element, 0, keep.head)? else {
            return Ok(None);
        };
        return Ok(Some(Text::Ends {
            head,
            cut: Some(count - keep.head - keep.tail),
            tail: ranged(element, count - keep.tail, keep.tail)?.unwrap_or_default(),
        }));
    }
    Ok(text(element, "AXValue")?
        .filter(|value| !value.is_empty())
        .map(|value| keep.of(&value)))
}
