use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{App, Hsla, Window, WindowAppearance, rgb};
use serde::{Deserialize, Serialize};
use singswitch_core::error::{Result, SingSwitchError};

pub const MIN_WINDOW_WIDTH: f32 = 940.0;
pub const MIN_WINDOW_HEIGHT: f32 = 440.0;
pub const DEFAULT_WINDOW_WIDTH: f32 = 960.0;
// The guided editor's three section cards measure about 600 logical px before
// the save bar; at 480 the second card was cut mid-input with no scroll cue,
// because macOS reveals scrollbars only on hover. First-run and capture sizes
// now show the whole form.
pub const DEFAULT_WINDOW_HEIGHT: f32 = 620.0;
pub const WINDOW_SIZE_EPSILON: f32 = 2.0;

/// Shortest interval that still counts as "on", in minutes.
///
/// Every auto-sync re-downloads each remote profile, and a changed active
/// profile restarts the daemon, so a one-minute interval would keep dropping
/// the tunnel. Five minutes is the shortest that cannot do that constantly.
pub const MIN_AUTO_SYNC_INTERVAL_MINUTES: u32 = 5;
/// Longest interval, in minutes: once a day.
pub const MAX_AUTO_SYNC_INTERVAL_MINUTES: u32 = 24 * 60;
pub const MIN_SPEED_TEST_BYTES: u64 = 256 * 1024;
pub const MAX_SPEED_TEST_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_SPEED_TEST_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    Light,
    Dark,
    System,
}

/// Product palette layered on top of the light/dark appearance mode.
///
/// The names describe the atmosphere, not a component or status. Every palette
/// remaps the same semantic roles, so switching it cannot change hierarchy or
/// the meaning of success, warning, and error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePalette {
    #[default]
    Aster,
    Slate,
    Ember,
}

impl ThemePalette {
    pub fn label(self) -> &'static str {
        match self {
            Self::Aster => "Aster",
            Self::Slate => "Slate",
            Self::Ember => "Ember",
        }
    }
}

impl ThemePreference {
    pub fn resolve_mode(self, appearance: WindowAppearance) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
            Self::System => match appearance {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
                _ => ThemeMode::Light,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub theme: ThemePreference,
    pub palette: ThemePalette,
    pub launch_at_login: bool,
    pub auto_refresh_ip: bool,
    pub latency_testing_enabled: bool,
    pub latency_probe_url: String,
    pub speed_testing_enabled: bool,
    pub speed_test_url: String,
    pub speed_test_bytes: u64,
    pub update_checks_enabled: bool,
    pub window_width: f32,
    pub window_height: f32,
    /// Minutes between automatic remote-profile syncs. `0` means off.
    pub auto_sync_interval_minutes: u32,
    /// Unix seconds of the last automatic sync.
    ///
    /// Persisted so a relaunch cannot re-run a sync that just happened: the
    /// interval has to hold across restarts, not only across ticks.
    pub last_auto_sync_at: Option<u64>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Light,
            palette: ThemePalette::Aster,
            launch_at_login: false,
            auto_refresh_ip: true,
            latency_testing_enabled: true,
            latency_probe_url: singswitch_core::checker::DEFAULT_LATENCY_PROBE_URL.to_string(),
            speed_testing_enabled: true,
            speed_test_url: singswitch_core::checker::DEFAULT_SPEED_TEST_URL.to_string(),
            speed_test_bytes: DEFAULT_SPEED_TEST_BYTES,
            update_checks_enabled: true,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            auto_sync_interval_minutes: 0,
            last_auto_sync_at: None,
        }
    }
}

impl UiSettings {
    pub fn settings_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("singswitch").join("ui-settings.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::settings_path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let mut settings: Self = serde_json::from_str(&raw).unwrap_or_default();
                settings.clamp_auto_sync_interval();
                settings.normalise_network_tests();
                settings
            }
            Err(_) => Self::default(),
        }
    }

    /// Hold the interval to the range the rest of the app assumes.
    ///
    /// The file is hand-editable, so a persisted `1` (constant syncing) or a
    /// huge value (never syncing again) has to be corrected on the way in
    /// rather than trusted.
    fn clamp_auto_sync_interval(&mut self) {
        let minutes = self.auto_sync_interval_minutes;
        if minutes != 0 {
            self.auto_sync_interval_minutes = minutes.clamp(
                MIN_AUTO_SYNC_INTERVAL_MINUTES,
                MAX_AUTO_SYNC_INTERVAL_MINUTES,
            );
        }
    }

    fn normalise_network_tests(&mut self) {
        if !self.latency_probe_url.starts_with("https://")
            && !self.latency_probe_url.starts_with("http://")
        {
            self.latency_probe_url =
                singswitch_core::checker::DEFAULT_LATENCY_PROBE_URL.to_string();
        }
        if !self.speed_test_url.starts_with("https://")
            && !self.speed_test_url.starts_with("http://")
        {
            self.speed_test_url = singswitch_core::checker::DEFAULT_SPEED_TEST_URL.to_string();
        }
        self.speed_test_bytes = self
            .speed_test_bytes
            .clamp(MIN_SPEED_TEST_BYTES, MAX_SPEED_TEST_BYTES);
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::settings_path() else {
            return Err(SingSwitchError::general(
                "could not resolve config directory",
            ));
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                SingSwitchError::general(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|e| {
            SingSwitchError::general(format!("failed to serialize UI settings: {e}"))
        })?;
        // Atomic: a crash or kill mid-write would otherwise leave truncated
        // JSON, and `load` silently resets every setting on a parse failure.
        singswitch_core::activator::write_file_atomic(&path, body.as_bytes(), 0o644).map_err(|e| {
            SingSwitchError::general(format!("failed to write {}: {e}", path.display()))
        })
    }
}

#[derive(Clone, Copy)]
struct PaletteColors {
    background: u32,
    foreground: u32,
    muted: u32,
    muted_foreground: u32,
    border: u32,
    input: u32,
    secondary: u32,
    secondary_foreground: u32,
    secondary_hover: u32,
    secondary_active: u32,
    warning_foreground: u32,
    popover: u32,
    popover_foreground: u32,
    title_bar: u32,
    title_bar_border: u32,
    accent: u32,
    accent_foreground: u32,
    primary: u32,
    primary_hover: u32,
    primary_active: u32,
    primary_foreground: u32,
    success: u32,
    warning: u32,
    danger: u32,
    button_danger: u32,
    button_danger_hover: u32,
    button_danger_active: u32,
    button_danger_foreground: u32,
    ring: u32,
    selection: u32,
    caret: u32,
    switch: u32,
    switch_thumb: u32,
}

fn palette_colors(palette: ThemePalette, dark: bool) -> PaletteColors {
    match (palette, dark) {
        // Aster: muted slate-indigo with cool paper light mode and deep
        // obsidian-slate dark mode.
        (ThemePalette::Aster, false) => PaletteColors {
            background: 0xF1F3F7,
            foreground: 0x1B1F2A,
            muted: 0xE6E9F0,
            muted_foreground: 0x575F73,
            border: 0xCFD5E2,
            input: 0xBEC6D8,
            secondary: 0xE3E7F0,
            secondary_foreground: 0x1B1F2A,
            secondary_hover: 0xD8DDEA,
            secondary_active: 0xCCD3E3,
            warning_foreground: 0xFFFFFF,
            popover: 0xFCFCFE,
            popover_foreground: 0x1B1F2A,
            title_bar: 0xECEFF5,
            title_bar_border: 0xCFD5E2,
            accent: 0xE7EAF5,
            accent_foreground: 0x3A4470,
            primary: 0x4C588C,
            primary_hover: 0x404B79,
            primary_active: 0x353E66,
            primary_foreground: 0xFFFFFF,
            success: 0x4C588C,
            warning: 0x8F6224,
            danger: 0xA63A3A,
            button_danger: 0xF7E4E4,
            button_danger_hover: 0xF1D5D5,
            button_danger_active: 0xEBC5C5,
            button_danger_foreground: 0x8F2D36,
            ring: 0x5B6799,
            selection: 0xDCE1F0,
            caret: 0x404B79,
            switch: 0x7A8296,
            switch_thumb: 0xFFFFFF,
        },
        (ThemePalette::Aster, true) => PaletteColors {
            background: 0x10131A,
            foreground: 0xEDEFF5,
            muted: 0x1F2430,
            muted_foreground: 0x9CA4B8,
            border: 0x2C3344,
            input: 0x374055,
            secondary: 0x222836,
            secondary_foreground: 0xEDEFF5,
            secondary_hover: 0x2B3243,
            secondary_active: 0x353D52,
            warning_foreground: 0x131722,
            popover: 0x171B24,
            popover_foreground: 0xEDEFF5,
            title_bar: 0x131720,
            title_bar_border: 0x262D3C,
            accent: 0x252B3F,
            accent_foreground: 0xC6CEE8,
            primary: 0x909CC9,
            primary_hover: 0xA4AFD6,
            primary_active: 0xB8C1E2,
            primary_foreground: 0x131722,
            success: 0x909CC9,
            warning: 0xD4A857,
            danger: 0xD9777F,
            button_danger: 0x3D2227,
            button_danger_hover: 0x4A2930,
            button_danger_active: 0x573139,
            button_danger_foreground: 0xEABCC2,
            ring: 0x9CA8D2,
            selection: 0x2F3752,
            caret: 0xB8C1E2,
            switch: 0x626B82,
            switch_thumb: 0x131722,
        },
        // Slate: muted mineral stone-teal with misty neutrals and calm
        // deep slate-pine dark mode.
        (ThemePalette::Slate, false) => PaletteColors {
            background: 0xEDF2F2,
            foreground: 0x182426,
            muted: 0xE1E9E9,
            muted_foreground: 0x4E6163,
            border: 0xC4D3D3,
            input: 0xB0C2C2,
            secondary: 0xDDE6E6,
            secondary_foreground: 0x182426,
            secondary_hover: 0xD1DDDD,
            secondary_active: 0xC4D2D2,
            warning_foreground: 0xFFFFFF,
            popover: 0xFAFDFC,
            popover_foreground: 0x182426,
            title_bar: 0xE7EDED,
            title_bar_border: 0xC4D3D3,
            accent: 0xDFECEE,
            accent_foreground: 0x26545C,
            primary: 0x336D77,
            primary_hover: 0x2B5C65,
            primary_active: 0x234D54,
            primary_foreground: 0xFFFFFF,
            success: 0x336D77,
            warning: 0x8F6224,
            danger: 0xA63A3A,
            button_danger: 0xF7E4E4,
            button_danger_hover: 0xF1D5D5,
            button_danger_active: 0xEBC5C5,
            button_danger_foreground: 0x8F2D36,
            ring: 0x3D7882,
            selection: 0xD4E5E7,
            caret: 0x2B5C65,
            switch: 0x718588,
            switch_thumb: 0xFFFFFF,
        },
        (ThemePalette::Slate, true) => PaletteColors {
            background: 0x0E1416,
            foreground: 0xE8F0F0,
            muted: 0x1B272A,
            muted_foreground: 0x92A7A8,
            border: 0x28393D,
            input: 0x33474C,
            secondary: 0x1E2C30,
            secondary_foreground: 0xE8F0F0,
            secondary_hover: 0x26373C,
            secondary_active: 0x2F4349,
            warning_foreground: 0x0D1D22,
            popover: 0x141D20,
            popover_foreground: 0xE8F0F0,
            title_bar: 0x11191B,
            title_bar_border: 0x233336,
            accent: 0x1D3035,
            accent_foreground: 0xB8DCE2,
            primary: 0x72A6B0,
            primary_hover: 0x87B6BF,
            primary_active: 0x9DC6CE,
            primary_foreground: 0x0D1D22,
            success: 0x72A6B0,
            warning: 0xD4A857,
            danger: 0xD9777F,
            button_danger: 0x3D2227,
            button_danger_hover: 0x4A2930,
            button_danger_active: 0x573139,
            button_danger_foreground: 0xEABCC2,
            ring: 0x7FB1BA,
            selection: 0x253E45,
            caret: 0x9DC6CE,
            switch: 0x526A70,
            switch_thumb: 0x0D1D22,
        },
        // Ember: restrained warm linen parchment with dusty clay action
        // color, paired with a warm charcoal dark mode.
        (ThemePalette::Ember, false) => PaletteColors {
            background: 0xF4F0EC,
            foreground: 0x241D19,
            muted: 0xEAE3DC,
            muted_foreground: 0x675B53,
            border: 0xD6CBBF,
            input: 0xC4B6A8,
            secondary: 0xE7DFD7,
            secondary_foreground: 0x241D19,
            secondary_hover: 0xDCD2C8,
            secondary_active: 0xCFC3B7,
            warning_foreground: 0xFFFFFF,
            popover: 0xFDFCFB,
            popover_foreground: 0x241D19,
            title_bar: 0xEFEAE4,
            title_bar_border: 0xD6CBBF,
            accent: 0xF0E2DA,
            accent_foreground: 0x7D412A,
            primary: 0x9E5438,
            primary_hover: 0x86452D,
            primary_active: 0x703925,
            primary_foreground: 0xFFFFFF,
            success: 0x9E5438,
            warning: 0x8F6224,
            danger: 0xA33B46,
            button_danger: 0xF7E4E4,
            button_danger_hover: 0xF1D5D5,
            button_danger_active: 0xEBC5C5,
            button_danger_foreground: 0x8F2D36,
            ring: 0xA85F43,
            selection: 0xEAD7CD,
            caret: 0x86452D,
            switch: 0x857A73,
            switch_thumb: 0xFFFFFF,
        },
        (ThemePalette::Ember, true) => PaletteColors {
            background: 0x151210,
            foreground: 0xF2ECE8,
            muted: 0x261F1C,
            muted_foreground: 0xB0A299,
            border: 0x3B2F2A,
            input: 0x4A3B35,
            secondary: 0x2B2320,
            secondary_foreground: 0xF2ECE8,
            secondary_hover: 0x352B27,
            secondary_active: 0x413530,
            warning_foreground: 0x221510,
            popover: 0x1D1816,
            popover_foreground: 0xF2ECE8,
            title_bar: 0x191513,
            title_bar_border: 0x332824,
            accent: 0x362721,
            accent_foreground: 0xE9C9B8,
            primary: 0xCE8E70,
            primary_hover: 0xD9A288,
            primary_active: 0xE3B7A1,
            primary_foreground: 0x221510,
            success: 0xCE8E70,
            warning: 0xD4A857,
            danger: 0xD9777F,
            button_danger: 0x3D2227,
            button_danger_hover: 0x4A2930,
            button_danger_active: 0x573139,
            button_danger_foreground: 0xEABCC2,
            ring: 0xD4997D,
            selection: 0x453129,
            caret: 0xE3B7A1,
            switch: 0x726158,
            switch_thumb: 0x221510,
        },
    }
}

fn apply_palette(theme: &mut Theme, palette: ThemePalette) {
    let dark = theme.mode.is_dark();
    let c = palette_colors(palette, dark);
    let bg: Hsla = rgb(c.background).into();
    let fg: Hsla = rgb(c.foreground).into();
    let muted: Hsla = rgb(c.muted).into();
    let muted_fg: Hsla = rgb(c.muted_foreground).into();
    let border: Hsla = rgb(c.border).into();
    let secondary: Hsla = rgb(c.secondary).into();
    let secondary_fg: Hsla = rgb(c.secondary_foreground).into();
    let secondary_hover: Hsla = rgb(c.secondary_hover).into();
    let secondary_active: Hsla = rgb(c.secondary_active).into();
    let popover: Hsla = rgb(c.popover).into();
    let popover_fg: Hsla = rgb(c.popover_foreground).into();
    let accent: Hsla = rgb(c.accent).into();
    let accent_fg: Hsla = rgb(c.accent_foreground).into();
    let primary: Hsla = rgb(c.primary).into();
    let primary_hover: Hsla = rgb(c.primary_hover).into();
    let primary_active: Hsla = rgb(c.primary_active).into();
    let primary_fg: Hsla = rgb(c.primary_foreground).into();
    let success: Hsla = rgb(c.success).into();
    let warning: Hsla = rgb(c.warning).into();
    let danger: Hsla = rgb(c.danger).into();
    let selection: Hsla = rgb(c.selection).into();
    let ring: Hsla = rgb(c.ring).into();

    theme.background = bg;
    theme.foreground = fg;
    theme.muted = muted;
    theme.muted_foreground = muted_fg;
    theme.border = border;
    theme.window_border = border;
    theme.input = rgb(c.input).into();

    theme.secondary = secondary;
    theme.secondary_foreground = secondary_fg;
    theme.secondary_hover = secondary_hover;
    theme.secondary_active = secondary_active;
    theme.button = secondary;
    theme.button_foreground = secondary_fg;
    theme.button_hover = secondary_hover;
    theme.button_active = secondary_active;
    theme.button_secondary = secondary;
    theme.button_secondary_foreground = secondary_fg;
    theme.button_secondary_hover = secondary_hover;
    theme.button_secondary_active = secondary_active;

    theme.popover = popover;
    theme.popover_foreground = popover_fg;
    theme.accordion = popover;
    theme.group_box = muted;
    theme.group_box_foreground = fg;
    theme.description_list_label = muted;
    theme.description_list_label_foreground = muted_fg;
    theme.skeleton = muted;

    theme.title_bar = rgb(c.title_bar).into();
    theme.title_bar_border = rgb(c.title_bar_border).into();
    theme.status_bar = theme.title_bar;
    theme.status_bar_border = theme.title_bar_border;

    theme.sidebar = bg;
    theme.sidebar_foreground = fg;
    theme.sidebar_border = border;
    theme.sidebar_accent = accent;
    theme.sidebar_accent_foreground = accent_fg;
    theme.sidebar_primary = primary;
    theme.sidebar_primary_foreground = primary_fg;

    theme.accent = accent;
    theme.accent_foreground = accent_fg;

    theme.primary = primary;
    theme.primary_hover = primary_hover;
    theme.primary_active = primary_active;
    theme.primary_foreground = primary_fg;
    theme.button_primary = primary;
    theme.button_primary_hover = primary_hover;
    theme.button_primary_active = primary_active;
    theme.button_primary_foreground = primary_fg;

    theme.link = primary;
    theme.link_hover = primary_hover;
    theme.link_active = primary_active;
    theme.progress_bar = primary;
    theme.slider_bar = primary;
    theme.slider_thumb = popover;

    theme.success = success;
    theme.success_foreground = primary_fg;
    theme.success_hover = primary_hover;
    theme.success_active = primary_active;
    theme.button_success = accent;
    theme.button_success_hover = selection;
    theme.button_success_active = selection;
    theme.button_success_foreground = accent_fg;

    theme.info = primary;
    theme.info_foreground = primary_fg;
    theme.info_hover = primary_hover;
    theme.info_active = primary_active;
    theme.button_info = accent;
    theme.button_info_hover = selection;
    theme.button_info_active = selection;
    theme.button_info_foreground = accent_fg;

    theme.warning = warning;
    theme.warning_foreground = rgb(c.warning_foreground).into();
    theme.warning_hover = warning.opacity(0.85);
    theme.warning_active = warning.opacity(0.7);
    theme.button_warning = warning.opacity(0.16);
    theme.button_warning_hover = warning.opacity(0.24);
    theme.button_warning_active = warning.opacity(0.32);
    theme.button_warning_foreground = warning;

    theme.danger = danger;
    theme.danger_foreground = primary_fg;
    theme.danger_hover = danger.opacity(0.85);
    theme.danger_active = danger.opacity(0.7);
    theme.button_danger = rgb(c.button_danger).into();
    theme.button_danger_hover = rgb(c.button_danger_hover).into();
    theme.button_danger_active = rgb(c.button_danger_active).into();
    theme.button_danger_foreground = rgb(c.button_danger_foreground).into();

    theme.tab = bg.opacity(0.0);
    theme.tab_bar = muted;
    theme.tab_bar_segmented = muted;
    theme.tab_active = popover;
    theme.tab_active_foreground = fg;
    theme.tab_foreground = muted_fg;

    theme.colors.list = popover;
    theme.list_even = bg;
    theme.list_head = muted;
    theme.list_hover = secondary_hover.opacity(0.65);
    theme.list_active = selection;
    theme.list_active_border = ring;
    theme.list_highlight_foreground = primary;

    theme.table = popover;
    theme.table_even = bg;
    theme.table_head = muted;
    theme.table_head_foreground = muted_fg;
    theme.table_foot = muted;
    theme.table_foot_foreground = muted_fg;
    theme.table_hover = secondary_hover.opacity(0.65);
    theme.table_active = selection;
    theme.table_active_border = ring;
    theme.table_row_border = border;

    theme.scrollbar = bg.opacity(0.0);
    theme.scrollbar_thumb = muted_fg.opacity(0.35);
    theme.scrollbar_thumb_hover = muted_fg.opacity(0.55);

    theme.overlay =
        if dark { rgb(0x000000).into() } else { fg }.opacity(if dark { 0.55 } else { 0.22 });

    theme.ring = ring;
    theme.drag_border = ring;
    theme.drop_target = selection.opacity(0.45);
    theme.selection = selection;
    theme.caret = rgb(c.caret).into();
    theme.switch = rgb(c.switch).into();
    theme.switch_thumb = rgb(c.switch_thumb).into();

    let highlight = Arc::make_mut(&mut theme.highlight_theme);
    highlight.appearance = theme.mode;
    highlight.style.editor_background = Some(popover);
    highlight.style.editor_gutter_background = Some(popover);
    highlight.style.editor_active_line = Some(muted);
    highlight.style.editor_foreground = Some(fg);
    highlight.style.editor_line_number = Some(muted_fg);
    highlight.style.editor_active_line_number = Some(fg);
    highlight.style.editor_invisible = Some(muted_fg.opacity(0.45));
}

/// Apply the desktop palette to the window and GPUI components.
pub fn apply_theme(
    pref: ThemePreference,
    palette: ThemePalette,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let appearance = window
        .as_ref()
        .map(|w| w.appearance())
        .unwrap_or_else(|| cx.window_appearance());
    let mode = pref.resolve_mode(appearance);

    Theme::change(mode, window, cx);
    Theme::update(cx, |theme| {
        theme.focus_ring = false;
        // These set the *vendor widgets'* geometry (input groups, dialogs,
        // grids read `theme.radius`/`radius_lg`), not an app-side token the
        // views read: the app's own cards hand-type `.rounded(px(..))`
        // per-surface. Keeping the two scales visually equal (6/10) is
        // deliberate so vendor surfaces and app cards agree without every
        // view carrying a token lookup.
        theme.radius = gpui_kit::px(6.0);
        theme.radius_lg = gpui_kit::px(10.0);
        theme.font_size = gpui_kit::px(14.0);
        theme.font_family = crate::fonts::ui_family();
        theme.mono_font_family = crate::fonts::mono_family();
        apply_palette(theme, palette);
    });
}

/// Fill for cards and panels.
pub fn surface(cx: &App) -> gpui_kit::Hsla {
    cx.theme().popover
}

/// Fill for chips, pills, and row hover: a whisper tint, not a boundary.
///
/// The role is derived from each palette's secondary hover surface, so it
/// carries atmosphere without introducing a second ad-hoc color scale. The
/// fill alone does not delineate anything, by design:
/// every pill that needs an edge carries `border_1` in `theme().border`
/// (nodes chips, log count pills), and the hover usage (log rows) is meant
/// to be quieter than the selected-row tint. Do not rely on this fill alone
/// to communicate state.
pub fn subtle_pill_bg(cx: &App) -> gpui_kit::Hsla {
    cx.theme().secondary_hover
}

/// Selection tint for log rows: `theme.selection` itself, with a large accent
/// edge (`logs.rs` paints `theme.ring` beside it) so a selected row cannot
/// masquerade as a hovered one even where the fill reads as a subtle tint.
/// Kept as a named helper so the row and every other selection surface stay
/// one token: it previously re-defined the same two hex values, and any
/// palette edit touching only `theme.selection` would desynchronise it.
pub fn selection_tint(cx: &App) -> gpui_kit::Hsla {
    cx.theme().selection
}

/// The success colour at text grade. Each palette sets its light `success`
/// token at >= 4.5:1 on its card surface so small text (Connected, latency,
/// download speed) follows the active theme cleanly.
pub fn success_text(cx: &App) -> gpui_kit::Hsla {
    cx.theme().success
}
