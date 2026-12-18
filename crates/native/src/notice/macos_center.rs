use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use block2::DynBlock;
use block2::RcBlock;
use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::define_class;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::runtime::NSObject;
use objc2::runtime::NSObjectProtocol;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSArray;
use objc2_foundation::NSBundle;
use objc2_foundation::NSError;
use objc2_foundation::NSString;
use objc2_user_notifications::UNAuthorizationOptions;
use objc2_user_notifications::UNMutableNotificationContent;
use objc2_user_notifications::UNNotification;
use objc2_user_notifications::UNNotificationPresentationOptions;
use objc2_user_notifications::UNNotificationRequest;
use objc2_user_notifications::UNNotificationResponse;
use objc2_user_notifications::UNUserNotificationCenter;
use objc2_user_notifications::UNUserNotificationCenterDelegate;

use super::Clicked;

const ASKING_FOR: Duration = Duration::from_secs(120);

struct Hearing {
    clicked: Clicked,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "DotoriNoticeDelegate"]
    #[ivars = Hearing]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let tag = response.notification().request().identifier().to_string();
            (self.ivars().clicked)(tag);
            done.call(());
        }
    }
);

impl Delegate {
    fn new(clicked: Clicked) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Hearing { clicked });
        // ast-grep-ignore
        // SAFETY: NSObject's init takes nothing and returns the object it was given.
        unsafe { msg_send![super(this), init] }
    }
}

fn described(error: *mut NSError) -> Option<String> {
    // ast-grep-ignore
    // SAFETY: a completion handler gets either null or an error that lives through the call.
    let error = unsafe { error.as_ref() }?;
    Some(error.localizedDescription().to_string())
}

pub(super) struct Center {
    center: Retained<UNUserNotificationCenter>,
    _delegate: Retained<Delegate>,
    failed: Arc<AtomicBool>,
}

// ast-grep-ignore
// SAFETY: UNUserNotificationCenter documents its methods as callable from any thread, and the delegate only holds a `Send + Sync` callback that is never changed after it is made.
unsafe impl Send for Center {}

// ast-grep-ignore
// SAFETY: as for `Send`, nothing in a `Center` is changed after it is made.
unsafe impl Sync for Center {}

impl Center {
    pub(super) fn new(_: &str, _: &str, clicked: Clicked) -> Result<Self, String> {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err(String::from(
                "macOS shows notifications only for an app in a bundle",
            ));
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::new(clicked);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let (answers, answered) = mpsc::channel();
        let asked = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            let _ = answers.send((granted.as_bool(), described(error)));
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &asked,
        );
        match answered.recv_timeout(ASKING_FOR) {
            Ok((true, _)) => {}
            Ok((false, Some(why))) => {
                return Err(format!("macOS did not allow notifications: {why}"));
            }
            Ok((false, None)) => {
                return Err(String::from(
                    "notifications are not allowed for dotori in the system settings",
                ));
            }
            Err(_) => {
                return Err(String::from(
                    "macOS did not answer whether dotori may show notifications",
                ));
            }
        }
        Ok(Self {
            center,
            _delegate: delegate,
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(super) fn show(&self, tag: &str, title: &str, body: &str) -> Result<(), String> {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(tag),
            &content,
            None,
        );
        let failed = Arc::clone(&self.failed);
        let added = RcBlock::new(move |error: *mut NSError| {
            if let Some(why) = described(error)
                && !failed.swap(true, Ordering::Relaxed)
            {
                eprintln!("dotori: macOS did not show a notification: {why}");
            }
        });
        self.center
            .addNotificationRequest_withCompletionHandler(&request, Some(&added));
        Ok(())
    }

    pub(super) fn withdraw(&self, tag: &str) -> Result<(), String> {
        let tag = NSString::from_str(tag);
        self.center
            .removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[tag]));
        Ok(())
    }

    pub(super) fn withdraw_all(&self) -> Result<(), String> {
        self.center.removeAllDeliveredNotifications();
        Ok(())
    }
}
