use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::PoisonError;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::NotificationSetting;
use windows::UI::Notifications::ToastNotification;
use windows::UI::Notifications::ToastNotificationManager;
use windows::UI::Notifications::ToastNotifier;
use windows::UI::Notifications::ToastTemplateType;
use windows::Win32::System::Com::COINIT_MULTITHREADED;
use windows::Win32::System::Com::CoInitializeEx;
use windows::core::HSTRING;
use windows::core::IInspectable;

use super::Clicked;

const GROUP: &str = "dotori";
const MAX_WINDOWS_TAG: usize = 64;
const KEPT: usize = 64;

thread_local! {
    static APARTMENT: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct Toasts {
    app_id: HSTRING,
    notifier: ToastNotifier,
    clicked: Clicked,
    shown: Mutex<VecDeque<(String, ToastNotification)>>,
}

impl Toasts {
    pub(super) fn new(app_id: &str, _: &str, clicked: Clicked) -> Result<Self, String> {
        in_apartment();
        let app_id = HSTRING::from(app_id);
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            app_id,
            notifier,
            clicked,
            shown: Mutex::new(VecDeque::new()),
        })
    }

    pub(super) fn show(&self, tag: &str, title: &str, body: &str) -> Result<(), String> {
        in_apartment();
        let setting = self.notifier.Setting().map_err(|error| error.to_string())?;
        if setting != NotificationSetting::Enabled {
            return Err(format!(
                "Windows does not show dotori's notifications ({setting:?})"
            ));
        }
        let toast = toast(title, body).map_err(|error| error.to_string())?;
        toast
            .SetTag(&HSTRING::from(windows_tag(tag)))
            .and_then(|()| toast.SetGroup(&HSTRING::from(GROUP)))
            .map_err(|error| error.to_string())?;
        let clicked = std::sync::Arc::clone(&self.clicked);
        let owner = tag.to_owned();
        toast
            .Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                move |_, _| {
                    clicked(owner.clone());
                    Ok(())
                },
            ))
            .map_err(|error| error.to_string())?;
        self.notifier
            .Show(&toast)
            .map_err(|error| error.to_string())?;
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        shown.retain(|(kept, _)| kept != tag);
        shown.push_back((tag.to_owned(), toast));
        while shown.len() > KEPT {
            shown.pop_front();
        }
        Ok(())
    }

    pub(super) fn withdraw(&self, tag: &str) -> Result<(), String> {
        in_apartment();
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(kept, _)| kept != tag);
        ToastNotificationManager::History()
            .and_then(|history| {
                history.RemoveGroupedTagWithId(
                    &HSTRING::from(windows_tag(tag)),
                    &HSTRING::from(GROUP),
                    &self.app_id,
                )
            })
            .map_err(|error| error.to_string())
    }

    pub(super) fn withdraw_all(&self) -> Result<(), String> {
        in_apartment();
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        ToastNotificationManager::History()
            .and_then(|history| history.ClearWithId(&self.app_id))
            .map_err(|error| error.to_string())
    }
}

fn toast(title: &str, body: &str) -> windows::core::Result<ToastNotification> {
    let xml: XmlDocument =
        ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
    let texts = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    for (n, words) in [title, body].into_iter().enumerate() {
        let text = xml.CreateTextNode(&HSTRING::from(words))?;
        texts.Item(n as u32)?.AppendChild(&text)?;
    }
    ToastNotification::CreateToastNotification(&xml)
}

fn windows_tag(tag: &str) -> String {
    if tag.encode_utf16().count() <= MAX_WINDOWS_TAG {
        return tag.to_owned();
    }
    let hash = tag.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

fn in_apartment() {
    APARTMENT.with(|joined| {
        if !joined.replace(true) {
            // ast-grep-ignore
            // SAFETY: the call takes no pointers, and a thread that already has an apartment of another kind only gets an error back, which leaves that apartment as it was.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        }
    });
}
