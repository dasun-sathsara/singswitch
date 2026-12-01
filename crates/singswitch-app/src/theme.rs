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
        // Aster: restrained indigo with a cool paper white and a blue-black
        // dark canvas. The accent stays rare, reserved for action and focus.
        (ThemePalette::Aster, false) => PaletteColors {
            background: 0xF7F8FB,
            foreground: 0x171A24,
            muted: 0xECEEF5,
            muted_foreground: 0x535A6B,
            border: 0xD8DCE7,
            input: 0xC5CBD8,
            secondary: 0xE9EDF5,
            secondary_foreground: 0x171A24,
            secondary_hover: 0xDFE5F0,
            secondary_active: 0xD4DCE9,
            warning_foreground: 0xFFFFFF,
            popover: 0xFFFFFF,
            popover_foreground: 0x171A24,
            title_bar: 0xF1F3F8,
            title_bar_border: 0xD8DCE7,
            accent: 0xE8E9FF,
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
            selection: 0xDFE2FF,
            caret: 0x4338CA,
            switch: 0x6B7280,
        },
        (ThemePalette::Aster, true) => PaletteColors {
            background: 0x0E1117,
            foreground: 0xF5F7FB,
            muted: 0x1A1F2B,
            muted_foreground: 0xAEB7C7,
            border: 0x2A3241,
            input: 0x303A4C,
            secondary: 0x202734,
            secondary_foreground: 0xF5F7FB,
            secondary_hover: 0x2B3444,
            secondary_active: 0x374151,
            warning_foreground: 0x111827,
            popover: 0x161B24,
            popover_foreground: 0xF5F7FB,
            title_bar: 0x121722,
            title_bar_border: 0x242B38,
            accent: 0x20224A,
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
        // Slate: cooler, quieter blue-green neutrals. It reads well in dense
        // logs and settings surfaces without turning the whole window teal.
        (ThemePalette::Slate, false) => PaletteColors {
            background: 0xF6F8FA,
            foreground: 0x15202B,
            muted: 0xE9EFF2,
            muted_foreground: 0x4B5B66,
            border: 0xD4DEE4,
            input: 0xBECBD3,
            secondary: 0xE8EEF1,
            secondary_foreground: 0x15202B,
            secondary_hover: 0xDCE7EC,
            secondary_active: 0xD2E0E7,
            warning_foreground: 0xFFFFFF,
            popover: 0xFFFFFF,
            popover_foreground: 0x15202B,
            title_bar: 0xEFF3F5,
            title_bar_border: 0xD4DEE4,
            accent: 0xDFF3F1,
            accent_foreground: 0x115E59,
            primary: 0x0F766E,
            primary_hover: 0x0D5F59,
            primary_active: 0x134E4A,
            primary_foreground: 0xFFFFFF,
            success: 0x047857,
            warning: 0xA16207,
            danger: 0xB42318,
            button_danger: 0xFEE4E2,
            button_danger_hover: 0xFECDCA,
            button_danger_active: 0xFECACA,
            button_danger_foreground: 0x9F1239,
            ring: 0x0F766E,
            selection: 0xD1FAE5,
            caret: 0x0F766E,
            switch: 0x64748B,
        },
        (ThemePalette::Slate, true) => PaletteColors {
            background: 0x0D1518,
            foreground: 0xEAF7F5,
            muted: 0x162225,
            muted_foreground: 0xA6BBB9,
            border: 0x29383B,
            input: 0x334447,
            secondary: 0x1B292B,
            secondary_foreground: 0xEAF7F5,
            secondary_hover: 0x243536,
            secondary_active: 0x2D4143,
            warning_foreground: 0x0D1518,
            popover: 0x111C1E,
            popover_foreground: 0xEAF7F5,
            title_bar: 0x101A1D,
            title_bar_border: 0x243235,
            accent: 0x153A3B,
            accent_foreground: 0xA7F3D0,
            primary: 0x2DD4BF,
            primary_hover: 0x5EEAD4,
            primary_active: 0x99F6E4,
            primary_foreground: 0x0B2524,
            success: 0x34D399,
            warning: 0xFBBF24,
            danger: 0xFB7185,
            button_danger: 0x48212B,
            button_danger_hover: 0x5B2935,
            button_danger_active: 0x6E3240,
            button_danger_foreground: 0xFECDD3,
            ring: 0x5EEAD4,
            selection: 0x1E4A48,
            caret: 0x99F6E4,
            switch: 0x64748B,
        },
        // Ember: a restrained terracotta accent against warm stone surfaces.
        // It is intentionally not orange everywhere; warmth belongs to action
        // and focus while status colors remain shared and predictable.
        (ThemePalette::Ember, false) => PaletteColors {
            background: 0xFAF8F6,
            foreground: 0x241A17,
            muted: 0xF1ECE8,
            muted_foreground: 0x675A54,
            border: 0xE2D8D1,
            input: 0xCFC1B8,
            secondary: 0xF0EAE5,
            secondary_foreground: 0x241A17,
            secondary_hover: 0xE7DED6,
            secondary_active: 0xDDD0C7,
            warning_foreground: 0xFFFFFF,
            popover: 0xFFFFFF,
            popover_foreground: 0x241A17,
            title_bar: 0xF5F0EC,
            title_bar_border: 0xE2D8D1,
            accent: 0xFCE8DF,
            accent_foreground: 0x9A3412,
            primary: 0xC2410C,
            primary_hover: 0x9A3412,
            primary_active: 0x7C2D12,
            primary_foreground: 0xFFFFFF,
            success: 0x047857,
            warning: 0xA16207,
            danger: 0xB42318,
            button_danger: 0xFEE4E2,
            button_danger_hover: 0xFECDCA,
            button_danger_active: 0xFECACA,
            button_danger_foreground: 0x9F1239,
            ring: 0xC2410C,
            selection: 0xFDE1D3,
            caret: 0x9A3412,
            switch: 0x78716C,
        },
        (ThemePalette::Ember, true) => PaletteColors {
            background: 0x171211,
            foreground: 0xF9F3EF,
            muted: 0x241B18,
            muted_foreground: 0xC5B4A9,
            border: 0x3A2923,
            input: 0x49342A,
            secondary: 0x2B201C,
            secondary_foreground: 0xF9F3EF,
            secondary_hover: 0x382820,
            secondary_active: 0x453027,
            warning_foreground: 0x171211,
            popover: 0x1D1614,
            popover_foreground: 0xF9F3EF,
            title_bar: 0x1A1412,
            title_bar_border: 0x31231F,
            accent: 0x43241A,
            accent_foreground: 0xFED7AA,
            primary: 0xFB923C,
            primary_hover: 0xFDBA74,
            primary_active: 0xFED7AA,
            primary_foreground: 0x2A160D,
            success: 0x34D399,
            warning: 0xFBBF24,
            danger: 0xFB7185,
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

/// The success colour at text grade.
///
/// `theme().success` is tuned for fills and indicators (light `#059669` is
/// 3.77:1 on white), but several places set small text in it: the profile
/// status word, the connected state words, the "Valid JSON" footer. Small
/// text needs 4.5:1, so light theme answers with a deeper green while dark
/// keeps the fill green, which already clears 7:1 on every surface.
pub fn success_text(cx: &App) -> gpui_kit::Hsla {
    if cx.theme().is_dark() {
        cx.theme().success
    } else {
        rgb(0x047857).into()
    }
}
