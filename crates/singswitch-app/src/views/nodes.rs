//! Active-connection outbound group controls for Clash-style `selector`/`urltest` groups.
//!
//! Renders inside the connection card so outbound selection stays attached to
//! the active connection. State and switching live in `AppStore` so the tray
//! menu and the desktop window stay in sync even while the window is hidden.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

use singswitch_core::clash_groups::{GroupInfo, GroupKind};

use crate::actions::SwitchGroup;
use crate::fonts;
use crate::state::AppStore;

/// Render the connection card's secondary row for Clash outbound groups.
///
/// Returns `None` when the active config declares no `selector`/`urltest`
/// groups, so profiles without groups add zero height to the card.
pub fn render_connection_groups(store: &AppStore, cx: &App) -> Option<AnyElement> {
    if store.clash_groups.is_empty() {
        return None;
    }

    let running = store.snapshot.running;
    let busy = store.is_busy();

    Some(
        h_flex()
            .w_full()
            .items_center()
            .gap(px(8.0))
            .pt(px(10.0))
            .mt(px(2.0))
            .border_t_1()
            .border_color(cx.theme().border.opacity(0.6))
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .font_weight(fonts::EMPHASIS)
                    .text_color(cx.theme().muted_foreground)
                    .child("Nodes"),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .children(
                        store
                            .clash_groups
                            .iter()
                            .map(|group| render_group(group, running, busy, cx)),
                    ),
            )
            .when_some(store.clash_groups_error.clone(), |row, reason| {
                row.child(
                    div()
                        .flex_none()
                        .max_w(px(320.0))
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(reason),
                )
            })
            .into_any_element(),
    )
}

fn render_group(group: &GroupInfo, running: bool, busy: bool, cx: &App) -> AnyElement {
    let label = match &group.selected {
        Some(selected) => format!("{} · {selected}", group.tag),
        None => group.tag.clone(),
    };

    match group.kind {
        GroupKind::Urltest => h_flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .bg(cx.theme().muted.opacity(0.35))
            .border_1()
            .border_color(cx.theme().border)
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(IconName::Gauge).small())
            .child(div().max_w(px(180.0)).truncate().child(label))
            .into_any_element(),
        GroupKind::Selector => {
            let tag = group.tag.clone();
            let members = group.members.clone();
            let selected = group.selected.clone();
            Button::new(SharedString::from(format!("node-group-{tag}")))
                .ghost()
                .h(px(28.0))
                .px(px(10.0))
                .gap(px(6.0))
                .rounded(px(6.0))
                .bg(cx.theme().muted.opacity(0.5))
                .border_1()
                .border_color(cx.theme().border)
                .text_xs()
                .font_weight(fonts::EMPHASIS)
                .text_color(if running {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .label(label)
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = if members.len() > 10 {
                        menu.scrollable(true).max_h(px(320.0))
                    } else {
                        menu
                    };
                    for member in &members {
                        let checked = selected.as_deref() == Some(member.as_str());
                        let action = SwitchGroup {
                            group: tag.clone(),
                            member: member.clone(),
                        };
                        menu = menu.item(
                            PopupMenuItem::new(member.clone())
                                .checked(checked)
                                // Without a running daemon the API is not
                                // listening, so the item would only produce
                                // an avoidable error.
                                .disabled(!running || busy)
                                .on_click(move |_, window, cx| {
                                    window.dispatch_action(Box::new(action.clone()), cx);
                                }),
                        );
                    }
                    menu
                })
                .into_any_element()
        }
    }
}
