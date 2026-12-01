//! Failure-only desktop notifications.
//!
//! AGENTS.md's UI feedback rules reserve desktop notifications for failures the
//! user cannot see while the window is hidden (an unexpected service drop, an
//! activation failure). Routine state changes are deliberately not notified:
//! the window, the tray and the tooltip carry them, and the notification rule
//! has no routine event left to send, so this API takes a title and never a
//! bare message.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::layout::PlatformKind;

/// Sends failure notifications to the OS notification center.
pub trait Notifier: Send + Sync {
    /// Report a failure the user may not be looking at. `title` names it.
    fn notify_error(&self, title: &str, message: &str);

    /// Report an actionable non-error event, such as a security update. The
    /// default is silent so CLI callers do not gain unsolicited UI output.
    fn notify_info(&self, _title: &str, _message: &str) {}
}

/// Wraps an inner `Notifier` with a live toggle so Settings can disable desktop notifications.
pub struct ToggleableNotifier {
    enabled: Arc<AtomicBool>,
    inner: Box<dyn Notifier>,
}

impl ToggleableNotifier {
    pub fn new(inner: Box<dyn Notifier>, enabled: Arc<AtomicBool>) -> Self {
        Self { enabled, inner }
    }
}

impl Notifier for ToggleableNotifier {
    fn notify_error(&self, title: &str, message: &str) {
        if self.enabled.load(Ordering::Relaxed) {
            self.inner.notify_error(title, message);
        }
    }

    fn notify_info(&self, title: &str, message: &str) {
        if self.enabled.load(Ordering::Relaxed) {
            self.inner.notify_info(title, message);
        }
    }
}

#[derive(Debug, Default)]
pub struct AppleScriptNotifier;

impl AppleScriptNotifier {
    fn send_with_title(title: &str, message: &str) {
        let safe_title = apple_script_safe(title);
        let safe_msg = apple_script_safe(message);
        let script = format!("display notification \"{safe_msg}\" with title \"{safe_title}\"");
        std::thread::spawn(move || {
            let _ = Command::new("osascript").args(["-e", &script]).status();
        });
    }
}

impl Notifier for AppleScriptNotifier {
    fn notify_error(&self, title: &str, message: &str) {
        Self::send_with_title(title, message);
    }

    fn notify_info(&self, title: &str, message: &str) {
        Self::send_with_title(title, message);
    }
}

#[derive(Debug, Default)]
pub struct WindowsToastNotifier;

impl WindowsToastNotifier {
    fn send_toast(title: &str, message: &str) {
        let safe_title = sanitize_notification_text(title);
        let safe_body = sanitize_notification_text(message);
        std::thread::spawn(move || {
            let script = "\
                [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
                [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null; \
                $t = [Security.SecurityElement]::Escape($env:SINGSWITCH_NOTIFY_TITLE); \
                $b = [Security.SecurityElement]::Escape($env:SINGSWITCH_NOTIFY_BODY); \
                $xml = New-Object Windows.Data.Xml.Dom.XmlDocument; \
                $xml.LoadXml(\"<toast><visual><binding template='ToastGeneric'><text>$t</text><text>$b</text></binding></visual></toast>\"); \
                $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
                [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('singswitch').Show($toast)";
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                script,
            ])
            .env("SINGSWITCH_NOTIFY_TITLE", safe_title)
            .env("SINGSWITCH_NOTIFY_BODY", safe_body);

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            let _ = cmd.status();
        });
    }
}

impl Notifier for WindowsToastNotifier {
    fn notify_error(&self, title: &str, message: &str) {
        Self::send_toast(title, message);
    }

    fn notify_info(&self, title: &str, message: &str) {
        Self::send_toast(title, message);
    }
}

/// Strip quotes, backslashes, and control characters so text cannot escape an
/// AppleScript string literal.
pub fn apple_script_safe(message: &str) -> String {
    let cleaned: String = message
        .chars()
        .map(|c| {
            if !c.is_ascii() || c.is_ascii_control() || c == '\\' {
                ' '
            } else if c == '"' {
                '\''
            } else {
                c
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Collapse ASCII control characters and excess whitespace for toast payloads.
pub fn sanitize_notification_text(message: &str) -> String {
    let cleaned: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Construct the platform failure notifier for `platform`.
pub fn default_notifier(platform: PlatformKind) -> Box<dyn Notifier> {
    match platform {
        PlatformKind::Darwin => Box::new(AppleScriptNotifier),
        PlatformKind::Windows => Box::new(WindowsToastNotifier),
    }
}
