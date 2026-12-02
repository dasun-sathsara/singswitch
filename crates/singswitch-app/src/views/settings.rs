use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use std::rc::Rc;

use gpui_kit::{
    AnyElement, AppContext as _, ClipboardItem, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use singswitch_core::layout::Layout;

use crate::fonts;
use crate::state::{AppStore, NoticeOrigin};
use crate::theme::{ThemePalette, ThemePreference, surface};

#[derive(Clone, Copy)]
enum ProbeEndpoint {
    Latency,
    Speed,
}

impl ProbeEndpoint {
    fn default_url(self) -> &'static str {
        match self {
            Self::Latency => singswitch_core::checker::DEFAULT_LATENCY_PROBE_URL,
            Self::Speed => singswitch_core::checker::DEFAULT_SPEED_TEST_URL,
        }
    }
}

struct EndpointField {
    input: Entity<InputState>,
    dirty: bool,
    invalid: bool,
}

impl EndpointField {
    fn new(
        current: String,
        endpoint: ProbeEndpoint,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        Self {
            input: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(current)
                    .placeholder(endpoint.default_url())
            }),
            dirty: false,
            invalid: false,
        }
    }
}

pub struct SettingsView {
    store: Entity<AppStore>,
    latency_url: EndpointField,
    speed_url: EndpointField,
    _subs: [gpui_kit::Subscription; 3],
}

impl SettingsView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let latency_url = EndpointField::new(
            store.read(cx).settings.latency_probe_url.clone(),
            ProbeEndpoint::Latency,
            window,
            cx,
        );
        let speed_url = EndpointField::new(
            store.read(cx).settings.speed_test_url.clone(),
            ProbeEndpoint::Speed,
            window,
            cx,
        );
        let latency_sub =
            cx.subscribe_in(&latency_url.input, window, |this, _, event, window, cx| {
                this.handle_endpoint(ProbeEndpoint::Latency, event, window, cx);
            });
        let speed_sub = cx.subscribe_in(&speed_url.input, window, |this, _, event, window, cx| {
            this.handle_endpoint(ProbeEndpoint::Speed, event, window, cx);
        });
        let store_observer = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            latency_url,
            speed_url,
            _subs: [latency_sub, speed_sub, store_observer],
        }
    }

    fn handle_endpoint(
        &mut self,
        endpoint: ProbeEndpoint,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let settings = &self.store.read(cx).settings;
                let (field, saved) = match endpoint {
                    ProbeEndpoint::Latency => (&mut self.latency_url, &settings.latency_probe_url),
                    ProbeEndpoint::Speed => (&mut self.speed_url, &settings.speed_test_url),
                };
                field.dirty = field.input.read(cx).value().as_ref() != saved;
                field.invalid = false;
                cx.notify();
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                self.save_endpoint(endpoint, window, cx);
            }
            InputEvent::Focus => {}
        }
    }

    fn save_endpoint(
        &mut self,
        endpoint: ProbeEndpoint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = match endpoint {
            ProbeEndpoint::Latency => &mut self.latency_url,
            ProbeEndpoint::Speed => &mut self.speed_url,
        };
        if !field.dirty {
            return;
        }
        let value = field.input.read(cx).value();
        let candidate = if value.trim().is_empty() {
            endpoint.default_url()
        } else {
            value.as_ref()
        };
        let Ok(url) = singswitch_core::remote::normalise_profile_url(candidate) else {
            field.invalid = true;
            cx.notify();
            return;
        };
        field.dirty = false;
        field.invalid = false;
        if value.as_ref() != url {
            field
                .input
                .update(cx, |input, cx| input.set_value(url.clone(), window, cx));
        }
        self.store.update(cx, |store, cx| match endpoint {
            ProbeEndpoint::Latency => store.set_latency_probe_url(url, cx),
            ProbeEndpoint::Speed => store.set_speed_test_url(url, cx),
        });
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = crate::views::notice_strip(&self.store, NoticeOrigin::Settings, cx);
        let s = self.store.read(cx);
        let settings = s.settings.clone();
        let layout = s.layout();

        v_flex()
            .size_full()
            .overflow_y_scrollbar()
            .px(px(14.0))
            .py(px(10.0))
            .gap(px(8.0))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(fonts::EMPHASIS)
                            .child("Settings"),
                    )
                    .child(div().h(px(14.0)).w(px(1.0)).bg(cx.theme().border))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(cx.theme().muted_foreground)
                            .child("Preferences and daemon layout"),
                    ),
            )
            .when_some(notice, |el, notice| el.child(notice))
            .child(render_appearance_card(
                settings.theme,
                settings.palette,
                &self.store,
                cx,
            ))
            .child(render_behavior_card(
                &settings,
                &self.store,
                &self.latency_url,
                &self.speed_url,
                cx,
            ))
            .child(render_update_card(&self.store, cx))
            .child(render_paths_card(layout, cx))
    }
}

fn render_appearance_card(
    current: ThemePreference,
    palette: ThemePalette,
    store: &Entity<AppStore>,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    v_flex()
        .w_full()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(surface(cx))
        .child(
            div()
                .text_xs()
                .font_weight(fonts::EMPHASIS)
                .text_color(cx.theme().muted_foreground)
                .child("APPEARANCE"),
        )
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(cx.theme().foreground)
                                .child("Theme"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Light, dark, or follow system appearance."),
                        ),
                )
                .child(
                    super::segmented_track(cx)
                        .child(theme_button(
                            "theme-light",
                            "Light",
                            Some(IconName::Sun),
                            ThemePreference::Light,
                            current,
                            store,
                            cx,
                        ))
                        .child(theme_button(
                            "theme-dark",
                            "Dark",
                            Some(IconName::Moon),
                            ThemePreference::Dark,
                            current,
                            store,
                            cx,
                        ))
                        .child(theme_button(
                            "theme-system",
                            "System",
                            Some(IconName::Monitor),
                            ThemePreference::System,
                            current,
                            store,
                            cx,
                        )),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .pt(px(10.0))
                .border_t_1()
                .border_color(cx.theme().border.opacity(0.5))
                .child(
                    v_flex()
                        .gap(px(2.0))
                        .child(div().text_sm().font_medium().child("Palette"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(
                                    "Choose the atmosphere while keeping status meanings intact.",
                                ),
                        ),
                )
                .child(
                    super::segmented_track(cx)
                        .child(palette_button(ThemePalette::Aster, palette, store, cx))
                        .child(palette_button(ThemePalette::Slate, palette, store, cx))
                        .child(palette_button(ThemePalette::Ember, palette, store, cx)),
                ),
        )
}

fn palette_button(
    target: ThemePalette,
    current: ThemePalette,
    store: &Entity<AppStore>,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    let store = store.clone();
    super::segmented_item(
        SharedString::from(format!("palette-{}", target.label().to_lowercase())),
        target.label(),
        None,
        current == target,
        cx,
    )
    .on_click(move |_, _, cx| {
        store.update(cx, |s, cx| s.set_theme_palette(target, cx));
    })
}

fn theme_button(
    id: &'static str,
    label: &'static str,
    icon: Option<IconName>,
    target: ThemePreference,
    current: ThemePreference,
    store: &Entity<AppStore>,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    let st = store.clone();
    super::segmented_item(id, label, icon, current == target, cx).on_click(move |_, _, cx| {
        st.update(cx, |s, cx| s.set_theme_preference(target, cx));
    })
}

fn render_behavior_card(
    settings: &crate::theme::UiSettings,
    store: &Entity<AppStore>,
    latency_url: &EndpointField,
    speed_url: &EndpointField,
    cx: &Context<SettingsView>,
) -> impl IntoElement {
    let store_login = store.clone();
    let store_ip = store.clone();

    v_flex()
        .w_full()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(surface(cx))
        .child(
            div()
                .text_xs()
                .font_weight(fonts::EMPHASIS)
                .text_color(cx.theme().muted_foreground)
                .child("BEHAVIOR AND NETWORK TESTS"),
        )
        .child(setting_switch_row(
            SwitchRowSpec {
                id: "set-launch-login",
                title: "Open at login",
                description: "Start SingSwitch in the menu bar or tray when you sign in.",
                checked: settings.launch_at_login,
                border_top: false,
            },
            move |checked, _, cx| {
                store_login.update(cx, |s, cx| s.toggle_launch_at_login(*checked, cx));
            },
            cx,
        ))
        .child(setting_switch_row(
            SwitchRowSpec {
                id: "set-auto-ip",
                title: "Refresh the public IP after connect",
                description: "Look up the public IP at launch and after each switch.",
                checked: settings.auto_refresh_ip,
                border_top: true,
            },
            move |checked, _, cx| {
                store_ip.update(cx, |s, cx| s.set_auto_refresh_ip(*checked, cx));
            },
            cx,
        ))
        .child(setting_switch_row(
            SwitchRowSpec {
                id: "set-update-checks",
                title: "Check for sing-box updates",
                description: "Check the official stable release feed every six hours.",
                checked: settings.update_checks_enabled,
                border_top: true,
            },
            {
                let store = store.clone();
                move |checked, _, cx| {
                    store.update(cx, |s, cx| s.set_update_checks_enabled(*checked, cx));
                }
            },
            cx,
        ))
        .child(setting_switch_row(
            SwitchRowSpec {
                id: "set-latency-testing",
                title: "Enable latency tests",
                description: "Allow profile rows to measure round-trip time through an outbound.",
                checked: settings.latency_testing_enabled,
                border_top: true,
            },
            {
                let store = store.clone();
                move |checked, _, cx| {
                    store.update(cx, |s, cx| s.set_latency_testing_enabled(*checked, cx));
                }
            },
            cx,
        ))
        .child(network_test_url_row(
            "Latency endpoint",
            "A small 204/empty response used for round-trip timing.",
            latency_url,
            ProbeEndpoint::Latency,
            cx,
        ))
        .child(setting_switch_row(
            SwitchRowSpec {
                id: "set-speed-testing",
                title: "Enable speed tests",
                description: "Allow profile rows to measure bounded download throughput.",
                checked: settings.speed_testing_enabled,
                border_top: true,
            },
            {
                let store = store.clone();
                move |checked, _, cx| {
                    store.update(cx, |s, cx| s.set_speed_testing_enabled(*checked, cx));
                }
            },
            cx,
        ))
        .child(network_test_url_row(
            "Speed endpoint",
            "Use {bytes} to request the selected sample size.",
            speed_url,
            ProbeEndpoint::Speed,
            cx,
        ))
        .child(render_speed_size_row(settings.speed_test_bytes, store, cx))
        // Desktop notifications are reserved for failures (AGENTS.md); there is
        // no routine event left to toggle, so the row is gone.
        .child(render_auto_sync_row(settings, store, cx))
}

fn render_speed_size_row(bytes: u64, store: &Entity<AppStore>, cx: &gpui_kit::App) -> AnyElement {
    use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
    const CHOICES: [(u64, &str); 4] = [
        (1024 * 1024, "1 MiB"),
        (4 * 1024 * 1024, "4 MiB"),
        (16 * 1024 * 1024, "16 MiB"),
        (64 * 1024 * 1024, "64 MiB"),
    ];
    let label = CHOICES
        .iter()
        .find(|(value, _)| *value == bytes)
        .map(|(_, label)| *label)
        .unwrap_or("Custom");
    let store_for_menu = store.clone();
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .pt(px(8.0))
        .child(
            v_flex()
                .flex_1()
                .pr(px(12.0))
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .child("Download sample size"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Larger samples are steadier but use more data."),
                ),
        )
        .child(
            Button::new("set-speed-size")
                .secondary()
                .small()
                .min_w(px(90.0))
                .label(label)
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for (value, label) in CHOICES {
                        let store = store_for_menu.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label.to_string())
                                .checked(value == bytes)
                                .on_click(move |_, _, cx| {
                                    store.update(cx, |s, cx| s.set_speed_test_bytes(value, cx));
                                }),
                        );
                    }
                    menu
                }),
        )
        .into_any_element()
}

fn network_test_url_row(
    title: &'static str,
    description: &'static str,
    field: &EndpointField,
    endpoint: ProbeEndpoint,
    cx: &Context<SettingsView>,
) -> impl IntoElement {
    v_flex()
        .w_full()
        .gap(px(4.0))
        .pt(px(8.0))
        .child(
            div()
                .text_sm()
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(title),
        )
        .child(
            div()
                .text_xs()
                .when(!field.invalid, |label| {
                    label
                        .text_color(cx.theme().muted_foreground)
                        .child(description)
                })
                .when(field.invalid, |label| {
                    label
                        .text_color(cx.theme().danger)
                        .child("Enter a complete HTTP or HTTPS URL.")
                }),
        )
        .child(
            h_flex()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(Input::new(&field.input).cleanable(true)),
                )
                .when(field.dirty, |row| {
                    row.child(
                        Button::new(match endpoint {
                            ProbeEndpoint::Latency => "save-latency-endpoint",
                            ProbeEndpoint::Speed => "save-speed-endpoint",
                        })
                        .secondary()
                        .small()
                        .label("Save")
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.save_endpoint(endpoint, window, cx);
                            },
                        )),
                    )
                }),
        )
}

fn render_update_card(store: &Entity<AppStore>, cx: &gpui_kit::App) -> AnyElement {
    let notice = super::notice_strip(store, NoticeOrigin::Update, cx);
    let snapshot = store.read(cx);
    let current_version = snapshot.singbox_version.clone();
    let update = snapshot.singbox_update.clone();
    let checking = snapshot.update_check_in_flight;
    let up_to_date = snapshot.singbox_up_to_date;
    let installing_version = snapshot.update_install_version.clone();
    let installed_version = snapshot.update_installed_version.clone();
    let installing = installing_version.is_some();
    let busy = snapshot.is_busy();
    let can_install = cfg!(windows) || cfg!(target_os = "macos");
    let store_install = store.clone();
    let store_check = store.clone();

    let badge = if installing {
        Some((
            "Installing…".to_string(),
            cx.theme().accent,
            cx.theme().accent_foreground,
        ))
    } else if update.is_some() {
        Some((
            "Update available".to_string(),
            cx.theme().accent,
            cx.theme().accent_foreground,
        ))
    } else if let Some(ver) = &installed_version {
        Some((
            format!("Updated to {ver}"),
            cx.theme().success.opacity(0.14),
            crate::theme::success_text(cx),
        ))
    } else {
        current_version.as_ref().map(|ver| {
            (
                format!("v{ver}"),
                cx.theme().muted,
                cx.theme().muted_foreground,
            )
        })
    };

    let headline = if let Some(ver) = &installing_version {
        format!("Installing sing-box {ver}…")
    } else if checking {
        "Checking for sing-box updates…".to_string()
    } else if let Some(update) = &update {
        format!("sing-box {} is available", update.version)
    } else if let Some(ver) = &installed_version {
        format!("Updated to sing-box {ver}")
    } else if let Some(ver) = &current_version {
        if up_to_date {
            format!("sing-box {ver} is up to date")
        } else {
            format!("Installed sing-box {ver}")
        }
    } else {
        "sing-box updates".to_string()
    };

    let detail = if installing {
        "Downloading, verifying SHA-256 checksum, and replacing the managed binary.".to_string()
    } else if checking {
        "Checking official stable GitHub releases…".to_string()
    } else if update.is_some() {
        let cur = current_version
            .as_deref()
            .map(|ver| format!("Current version: {ver} · "))
            .unwrap_or_default();
        if can_install {
            format!("{cur}Downloads are SHA-256 verified before replacement.")
        } else {
            format!(
                "{cur}Downloads are verified; replace the managed binary manually on this platform."
            )
        }
    } else if installed_version.is_some() {
        "The new binary is verified and active.".to_string()
    } else if up_to_date {
        "Verified against official stable GitHub releases.".to_string()
    } else {
        "Check for the latest stable release from GitHub.".to_string()
    };

    v_flex()
        .w_full()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(surface(cx))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(fonts::EMPHASIS)
                        .text_color(cx.theme().muted_foreground)
                        .child("SING-BOX UPDATES"),
                )
                .when_some(badge, |row, (label, bg, fg)| {
                    row.child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded_full()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(bg)
                            .text_size(px(11.0))
                            .font_weight(fonts::EMPHASIS)
                            .text_color(fg)
                            .child(label),
                    )
                }),
        )
        .when_some(notice, |card, notice| card.child(notice))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    v_flex()
                        .flex_1()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(cx.theme().foreground)
                                .child(headline),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(detail),
                        ),
                )
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("check-singbox-update")
                                .secondary()
                                .small()
                                .label(if checking { "Checking…" } else { "Check now" })
                                .loading(checking)
                                .disabled(busy || checking || installing)
                                .on_click(move |_, _, cx| {
                                    store_check
                                        .update(cx, |s, cx| s.check_singbox_update(true, cx));
                                }),
                        )
                        .when(update.is_some() || installing, |row| {
                            row.child(
                                Button::new("install-singbox-update")
                                    .primary()
                                    .small()
                                    .label(if installing {
                                        "Installing…"
                                    } else if can_install {
                                        "Install"
                                    } else {
                                        "Manual only"
                                    })
                                    .loading(installing)
                                    .disabled(busy || checking || !can_install || installing)
                                    .on_click(move |_, _, cx| {
                                        store_install
                                            .update(cx, |s, cx| s.install_singbox_update(cx));
                                    }),
                            )
                        }),
                ),
        )
        .into_any_element()
}

/// One row presenting the auto-sync interval as a labeled value with a menu
/// of the supported choices. An interval's natural representation is a
/// duration, not a toggle, so it is not a `SwitchRowSpec`.
fn render_auto_sync_row(
    settings: &crate::theme::UiSettings,
    store: &Entity<AppStore>,
    cx: &gpui_kit::App,
) -> AnyElement {
    use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
    const CHOICES: [(u32, &str); 5] = [
        (0, "Off"),
        (15, "Every 15 minutes"),
        (60, "Every hour"),
        (360, "Every 6 hours"),
        (1440, "Daily"),
    ];
    let store_for_menu = store.clone();
    let minutes = settings.auto_sync_interval_minutes;
    let label = CHOICES
        .iter()
        .find(|(value, _)| *value == minutes)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| format!("Custom ({minutes} min)"));

    // The same divider weight as the switch rows above it; a full-opacity
    // rule here made the sync row read as a section bolted onto the card
    // rather than its fourth row.
    h_flex()
        .w_full()
        .pt(px(10.0))
        .mt(px(2.0))
        .border_t_1()
        .border_color(cx.theme().border.opacity(0.5))
        .justify_between()
        .items_center()
        .child(
            v_flex()
                .flex_1()
                .pr(px(12.0))
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .child("Sync remote profiles"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Re-fetch subscriptions in the background. The service only restarts when a profile actually changes."),
                ),
        )
        .child(
            // A trailing chevron names it as a disclosure: without one, the
            // wide grey slab read as a status badge, which is what the rows
            // above teach a grey pill means.
            Button::new("set-auto-sync")
                .secondary()
                .small()
                .min_w(px(130.0))
                .label(label)
                .dropdown_caret(true)
                .disabled(false)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for (value, label) in CHOICES {
                        let checked = value == minutes;
                        let store = store_for_menu.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label.to_string())
                                .checked(checked)
                                .on_click(move |_, _, cx| {
                                    store.update(cx, |s, cx| {
                                        s.set_auto_sync_interval_minutes(value, cx)
                                    });
                                }),
                        );
                    }
                    menu
                }),
        )
        .into_any_element()
}

/// A single settings toggle row: title, description, and a bound switch.
struct SwitchRowSpec {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    checked: bool,
    border_top: bool,
}

fn setting_switch_row(
    spec: SwitchRowSpec,
    on_change: impl Fn(&bool, &mut Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    // Title and switch are two disjoint click targets for the same value.
    // They must not nest: when the whole row was one mouse-down target with
    // the switch inside it, one click toggled twice — the row's press
    // handler wrote the new value (and notified), the next frame's switch
    // re-rendered with the inverted `checked`, and its own release handler
    // wrote the old value back. The text column keeps its own handler so a
    // title that answers a click does something; the switch stays the
    // framework's, so keyboard activation still works.
    let on_change = Rc::new(on_change);
    let text_on_change = on_change.clone();
    let checked_now = spec.checked;
    h_flex()
        .id(SharedString::from(format!("switch-row-{}", spec.id)))
        .w_full()
        .justify_between()
        .items_center()
        .pt(if spec.border_top { px(10.0) } else { px(0.0) })
        .when(spec.border_top, |row| {
            row.border_t_1()
                .border_color(cx.theme().border.opacity(0.5))
        })
        .child(
            v_flex()
                .id(SharedString::from(format!("switch-label-{}", spec.id)))
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .py(px(4.0))
                .ml(px(-6.0))
                .mr(px(12.0))
                .gap(px(2.0))
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().muted.opacity(0.45)))
                .rounded(px(6.0))
                .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                    let next = !checked_now;
                    text_on_change(&next, window, cx);
                })
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .child(spec.title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(spec.description),
                ),
        )
        .child(
            Switch::new(spec.id)
                .checked(spec.checked)
                .accessibility_label(spec.title)
                .on_change(move |checked, window, cx| on_change(checked, window, cx)),
        )
}

fn render_paths_card(layout: &Layout, cx: &gpui_kit::App) -> impl IntoElement {
    let mono_font = cx.theme().mono_font_family.clone();
    let paths = [
        ("Platform", layout.platform.as_str().to_string()),
        (
            "Profiles directory",
            layout.profiles_dir.display().to_string(),
        ),
        (
            "Active configuration",
            layout.active_config_path.display().to_string(),
        ),
        ("Error log", layout.error_log_path.display().to_string()),
        ("Access log", layout.access_log_path.display().to_string()),
        (
            "Service",
            if layout.launchd_label.is_empty() {
                layout.service_name.clone()
            } else {
                layout.launchd_label.clone()
            },
        ),
        (
            "Control pipe",
            if layout.pipe_name.is_empty() {
                "—".to_string()
            } else {
                layout.pipe_name.clone()
            },
        ),
    ];

    v_flex()
        .w_full()
        .p(px(12.0))
        .gap(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(cx.theme().border)
        .bg(surface(cx))
        .child(
            h_flex()
                .gap(px(8.0))
                .items_center()
                .child(
                    Icon::new(IconName::FolderCog)
                        .small()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(fonts::EMPHASIS)
                        .text_color(cx.theme().muted_foreground)
                        .child("SYSTEM PATHS"),
                ),
        )
        .children(paths.into_iter().enumerate().map(|(ix, (label, value))| {
            let val_copy = value.clone();
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap(px(12.0))
                .py(px(4.0))
                .border_t_1()
                .border_color(cx.theme().border.opacity(0.4))
                .child(
                    div()
                        .w(px(160.0))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.0))
                        .font_family(mono_font.clone())
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .child(value),
                )
                .child(
                    Button::new(SharedString::from(format!("copy-path-{ix}")))
                        .ghost()
                        .h(px(24.0))
                        .w(px(24.0))
                        .icon(IconName::Copy)
                        .accessibility_label("Copy path")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(val_copy.clone()));
                            // Clipboard writes need no confirmation strip.
                        }),
                )
        }))
}
