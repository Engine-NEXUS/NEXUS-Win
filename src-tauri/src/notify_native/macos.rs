//! macOS Notification Center (Apple's UserNotifications).
//!
//! macOS asks the owner for permission itself, once ever. NEXUS lets it ask at the first real alert, not at start.
//! After a "no" macOS never asks again, and neither does NEXUS: the alert stays in history and `show` reports why.

use super::{clicked, Alert};
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

const REFUSED: &str = "macOS does not allow notifications from NEXUS. System Settings > Notifications > NEXUS.";
const EVENT: &str = "event";

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class holds no data.
    #[unsafe(super(NSObject))]
    #[name = "NexusNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// NEXUS is the front app: macOS would show nothing unless told to.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _n: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let info = response.notification().request().content().userInfo();
            let id = info.objectForKey(&NSString::from_str(EVENT)).and_then(|v| v.downcast::<NSString>().ok());
            if let Some(url) = id.and_then(|id| crate::notify_activation::activation_url(&id.to_string())) {
                clicked(&url);
            }
            done.call(());
        }
    }
);

/// The centre exists only for a real app bundle: asking for it from a bare binary (`cargo run`, tests) ends the process.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

pub fn start() {
    let Some(center) = center() else { return };
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The centre holds its delegate weakly; this one lives as long as NEXUS.
    std::mem::forget(delegate);
}

pub fn show(alert: Alert, done: Done) {
    let Some(center) = center() else {
        return done(Err("NEXUS runs outside its app bundle, so macOS shows no notifications.".into()));
    };
    // The blocks may be called from another thread, and in principle more than once: `done` is taken once.
    let done = Arc::new(Mutex::new(Some(done)));
    let finish = move |r: Result<(), String>| {
        if let Some(f) = done.lock().unwrap_or_else(|p| p.into_inner()).take() {
            f(r);
        }
    };
    center.getNotificationSettingsWithCompletionHandler(&RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: macOS hands over a valid settings object for the length of this call.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        if status == UNAuthorizationStatus::Denied {
            return finish(Err(REFUSED.into()));
        }
        if status != UNAuthorizationStatus::NotDetermined {
            return post_or_skip(alert.clone(), finish.clone());
        }
        let (alert, finish) = (alert.clone(), finish.clone());
        let Some(center) = self::center() else { return };
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &RcBlock::new(move |allowed: Bool, _e: *mut NSError| {
                if allowed.as_bool() {
                    post(&alert, finish.clone());
                } else {
                    finish(Err(REFUSED.into()));
                }
            }),
        );
    }));
}

/// A quiet update only touches an entry that is still in the list.
fn post_or_skip(alert: Alert, finish: impl Fn(Result<(), String>) + Clone + 'static) {
    let Some(center) = center() else { return };
    if !alert.quiet {
        return post(&alert, finish);
    }
    center.getDeliveredNotificationsWithCompletionHandler(&RcBlock::new(move |list: NonNull<NSArray<UNNotification>>| {
        // SAFETY: macOS hands over a valid array for the length of this call.
        let list = unsafe { list.as_ref() };
        if list.iter().any(|n| n.request().identifier().to_string() == alert.tag) {
            post(&alert, finish.clone());
        } else {
            finish(Ok(()));
        }
    }));
}

fn post(alert: &Alert, finish: impl Fn(Result<(), String>) + 'static) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&alert.title));
    content.setBody(&NSString::from_str(&alert.body));
    if !alert.quiet {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    let info = NSDictionary::from_slices(&[&*NSString::from_str(EVENT)], &[&*NSString::from_str(&alert.event_id)]);
    // SAFETY: a dictionary of strings, which is what a notification's user info may hold.
    unsafe { content.setUserInfo(info.cast_unchecked()) };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&alert.tag), &content, None);
    center.addNotificationRequest_withCompletionHandler(
        &request,
        Some(&RcBlock::new(move |e: *mut NSError| {
            // SAFETY: null, or a valid error for the length of this call.
            match unsafe { e.as_ref() } {
                None => finish(Ok(())),
                Some(e) => finish(Err(e.localizedDescription().to_string())),
            }
        })),
    );
}

pub fn remove(tag: &str) {
    if let Some(center) = center() {
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[NSString::from_str(tag)]));
    }
}

pub fn clear() {
    if let Some(center) = center() {
        center.removeAllDeliveredNotifications();
    }
}

/// A click starts NEXUS again and is handed to the delegate, so the entries may stay.
pub fn at_exit() {}
