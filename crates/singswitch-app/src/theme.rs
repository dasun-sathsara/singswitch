use std::fs;
use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{App, Window, WindowAppearance, rgb};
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
}

fn palette_colors(palette: ThemePalette, dark: bool) -> PaletteColors {
    match (palette, dark) {
        // Aster: restrained indigo with a cool slate-paper canvas and an
        // obsidian-navy dark canvas.
        (ThemePalette::Aster, false) => PaletteColors {
            background: 0xEEF1F8,
            foreground: 0x171A24,
            muted: 0xE4E8F4,
            muted_foreground: 0x4E566A,
            border: 0xCBD3E6,
            input: 0xBAC4DC,
            secondary: 0xE2E7F5,
            secondary_foreground: 0x171A24,
            secondary_hover: 0xD6DDF0,
            secondary_active: 0xC9D2EA,
            warning_foreground: 0xFFFFFF,
            popover: 0xFFFFFF,
            popover_foreground: 0x171A24,
            title_bar: 0xE6EAF4,
            title_bar_border: 0xCBD3E6,
            accent: 0xE5E7FF,
            accent_foreground: 0x3730A3,
            primary: 0x4F46E5,
            primary_hover: 0x4338CA,
            primary_active: 0x3730A3,
            primary_foreground: 0xFFFFFF,
            success: 0x047857,
            warning: 0xA16207,
            danger: 0xB42318,
            button_danger: 0xFEE4E2,
            button_danger_hover: 0xFECDCA,
            button_danger_active: 0xFECACA,
            button_danger_foreground: 0x9F1239,
            ring: 0x4F46E5,
            selection: 0xDCE0FF,
            caret: 0x4338CA,
            switch: 0x6B7280,
        },
        (ThemePalette::Aster, true) => PaletteColors {
            background: 0x0B0E16,
            foreground: 0xF5F7FB,
            muted: 0x1A2030,
            muted_foreground: 0xAEB7C7,
            border: 0x2A334A,
            input: 0x343F5A,
            secondary: 0x1E2538,
            secondary_foreground: 0xF5F7FB,
            secondary_hover: 0x28314A,
            secondary_active: 0x333E5C,
            warning_foreground: 0x111827,
            popover: 0x131824,
            popover_foreground: 0xF5F7FB,
            title_bar: 0x0F131E,
            title_bar_border: 0x242D42,
            accent: 0x222552,
            accent_foreground: 0xC7D2FE,
            primary: 0x818CF8,
            primary_hover: 0xA5B4FC,
            primary_active: 0xC7D2FE,
            primary_foreground: 0x111827,
            success: 0x34D399,
            warning: 0xFBBF24,
            danger: 0xFB7185,
            button_danger: 0x4B1D2D,
            button_danger_hover: 0x5A2336,
            button_danger_active: 0x6B2840,
            button_danger_foreground: 0xFECDD3,
            ring: 0xA5B4FC,
            selection: 0x303A69,
            caret: 0xC7D2FE,
            switch: 0x64748B,
        },
        // Slate: mineral sea-glass neutrals with steel-teal action color and
        // deep pine-slate dark mode.
        (ThemePalette::Slate, false) => PaletteColors {
            background: 0xE6EFEF,
            foreground: 0x132225,
            muted: 0xD8E6E6,
            muted_foreground: 0x425B5E,
            border: 0xB8CECE,
            input: 0xA4C0C0,
            secondary: 0xD5E4E4,
            secondary_foreground: 0x132225,
            secondary_hover: 0xC6DBDB,
            secondary_active: 0xB6D0D0,
            warning_foreground: 0xFFFFFF,
            popover: 0xF7FBFA,
            popover_foreground: 0x132225,
            title_bar: 0xDCE8E8,
            title_bar_border: 0xB8CECE,
            accent: 0xD2EEF2,
            accent_foreground: 0x0E5A6D,
            primary: 0x0E7490,
            primary_hover: 0x0B5D74,
            primary_active: 0x155E75,
            primary_foreground: 0xFFFFFF,
            success: 0x0F766E,
            warning: 0xA16207,
            danger: 0xB42318,
            button_danger: 0xFEE4E2,
            button_danger_hover: 0xFECDCA,
            button_danger_active: 0xFECACA,
            button_danger_foreground: 0x9F1239,
            ring: 0x0E7490,
            selection: 0xCBEBF0,
            caret: 0x0E7490,
            switch: 0x64748B,
        },
        (ThemePalette::Slate, true) => PaletteColors {
            background: 0x081315,
            foreground: 0xEAF7F5,
            muted: 0x14272B,
            muted_foreground: 0x9DB8B5,
            border: 0x233B3F,
            input: 0x2D4B50,
            secondary: 0x172D31,
            secondary_foreground: 0xEAF7F5,
            secondary_hover: 0x1F3B40,
            secondary_active: 0x27494F,
            warning_foreground: 0x0D1518,
            popover: 0x0E1D20,
            popover_foreground: 0xEAF7F5,
            title_bar: 0x0B1719,
            title_bar_border: 0x1E3438,
            accent: 0x143842,
            accent_foreground: 0xBAE6FD,
            primary: 0x38BDF8,
            primary_hover: 0x7DD3FC,
            primary_active: 0xBAE6FD,
            primary_foreground: 0x082F49,
            success: 0x2DD4BF,
            warning: 0xFBBF24,
            danger: 0xFB7185,
            button_danger: 0x48212B,
            button_danger_hover: 0x5B2935,
            button_danger_active: 0x6E3240,
            button_danger_foreground: 0xFECDD3,
            ring: 0x7DD3FC,
            selection: 0x194652,
            caret: 0xBAE6FD,
            switch: 0x64748B,
        },
        // Ember: warm cream parchment and ivory surfaces with terracotta action
        // color, paired with an espresso-charcoal dark mode.
        (ThemePalette::Ember, false) => PaletteColors {
            background: 0xF4ECE3,
            foreground: 0x261914,
            muted: 0xE9DDD0,
            muted_foreground: 0x65544B,
            border: 0xD4C1AE,
            input: 0xC2AA93,
            secondary: 0xE7D9CB,
            secondary_foreground: 0x261914,
            secondary_hover: 0xDECBB9,
            secondary_active: 0xD2BBA5,
            warning_foreground: 0xFFFFFF,
            popover: 0xFFFDF8,
            popover_foreground: 0x261914,
            title_bar: 0xECE1D5,
            title_bar_border: 0xD4C1AE,
            accent: 0xFCE2D2,
            accent_foreground: 0x9A3412,
            primary: 0xC2410C,
            primary_hover: 0x9A3412,
            primary_active: 0x7C2D12,
            primary_foreground: 0xFFFFFF,
            success: 0x166534,
            warning: 0xB45309,
            danger: 0xB91C1C,
            button_danger: 0xFEE4E2,
            button_danger_hover: 0xFECDCA,
            button_danger_active: 0xFECACA,
            button_danger_foreground: 0x9F1239,
            ring: 0xC2410C,
            selection: 0xFBD9C6,
            caret: 0x9A3412,
            switch: 0x78716C,
        },
        (ThemePalette::Ember, true) => PaletteColors {
            background: 0x16100E,
            foreground: 0xF9F3EF,
            muted: 0x2B1F1A,
            muted_foreground: 0xC5B4A9,
            border: 0x453229,
            input: 0x573E33,
            secondary: 0x31231D,
            secondary_foreground: 0xF9F3EF,
            secondary_hover: 0x3E2D25,
            secondary_active: 0x4C372D,
            warning_foreground: 0x171211,
            popover: 0x211815,
            popover_foreground: 0xF9F3EF,
            title_bar: 0x1C1411,
            title_bar_border: 0x3A2922,
            accent: 0x472518,
            accent_foreground: 0xFED7AA,
            primary: 0xFB923C,
            primary_hover: 0xFDBA74,
            primary_active: 0xFED7AA,
            primary_foreground: 0x2A160D,
            success: 0x4ADE80,
            warning: 0xF59E0B,
            danger: 0xF87171,
            button_danger: 0x48212B,
            button_danger_hover: 0x5B2935,
            button_danger_active: 0x6E3240,
            button_danger_foreground: 0xFECDD3,
            ring: 0xFDBA74,
            selection: 0x5A3023,
            caret: 0xFED7AA,
            switch: 0x78716C,
        },
    }
}

fn apply_palette(theme: &mut Theme, palette: ThemePalette) {
    let c = palette_colors(palette, theme.mode.is_dark());
    theme.background = rgb(c.background).into();
    theme.foreground = rgb(c.foreground).into();
    theme.muted = rgb(c.muted).into();
    theme.muted_foreground = rgb(c.muted_foreground).into();
    theme.border = rgb(c.border).into();
    theme.input = rgb(c.input).into();
    theme.secondary = rgb(c.secondary).into();
    theme.secondary_foreground = rgb(c.secondary_foreground).into();
    theme.secondary_hover = rgb(c.secondary_hover).into();
    theme.secondary_active = rgb(c.secondary_active).into();
    theme.button_secondary = rgb(c.secondary).into();
    theme.button_secondary_foreground = rgb(c.secondary_foreground).into();
    theme.button_secondary_hover = rgb(c.secondary_hover).into();
    theme.button_secondary_active = rgb(c.secondary_active).into();
    theme.warning_foreground = rgb(c.warning_foreground).into();
    theme.popover = rgb(c.popover).into();
    theme.popover_foreground = rgb(c.popover_foreground).into();
    theme.title_bar = rgb(c.title_bar).into();
    theme.title_bar_border = rgb(c.title_bar_border).into();
    theme.accent = rgb(c.accent).into();
    theme.accent_foreground = rgb(c.accent_foreground).into();
    theme.primary = rgb(c.primary).into();
    theme.primary_hover = rgb(c.primary_hover).into();
    theme.primary_active = rgb(c.primary_active).into();
    theme.primary_foreground = rgb(c.primary_foreground).into();
    theme.button_primary = rgb(c.primary).into();
    theme.button_primary_hover = rgb(c.primary_hover).into();
    theme.button_primary_active = rgb(c.primary_active).into();
    theme.button_primary_foreground = rgb(c.primary_foreground).into();
    theme.link = rgb(c.primary).into();
    theme.link_hover = rgb(c.primary_hover).into();
    theme.link_active = rgb(c.primary_active).into();
    theme.progress_bar = rgb(c.primary).into();
    theme.slider_bar = rgb(c.primary).into();
    theme.success = rgb(c.success).into();
    theme.warning = rgb(c.warning).into();
    theme.danger = rgb(c.danger).into();
    theme.button_danger = rgb(c.button_danger).into();
    theme.button_danger_hover = rgb(c.button_danger_hover).into();
    theme.button_danger_active = rgb(c.button_danger_active).into();
    theme.button_danger_foreground = rgb(c.button_danger_foreground).into();
    theme.ring = rgb(c.ring).into();
    theme.selection = rgb(c.selection).into();
    theme.caret = rgb(c.caret).into();
    theme.switch = rgb(c.switch).into();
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
