//! The window's theme and accent colour, the same ones the phone app has (Look.kt). Chosen in the
//! settings and kept in `look.json` beside the window's other file.

use std::cell::Cell;

use eframe::egui::{self, Color32, SystemTheme, Theme as EguiTheme, ViewportCommand};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Theme {
    Black,
    Dark,
    Light,
    System,
}

pub const THEMES: [(Theme, &str); 4] =
    [(Theme::Black, "AMOLED black"), (Theme::Dark, "Dark"), (Theme::Light, "Light"), (Theme::System, "Same as system")];

/// Name, light shade (for text on dark), mid shade.
pub const PRESETS: [(&str, Color32, Color32); 5] = [
    ("Barbie Pink", rgb(0xFF66B3), rgb(0xE0218A)),
    ("Moss", rgb(0x7FCB8A), rgb(0x4E9A5C)),
    ("Rose", rgb(0xF0899F), rgb(0xC2526B)),
    ("Blue", rgb(0x7DB8E8), rgb(0x4A86C0)),
    ("Lavender", rgb(0xC4B5F5), rgb(0x8E78D9)),
];

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub bg: Color32,
    /// The list on the left.
    pub side: Color32,
    pub card: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub chip: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub muted: Color32,
    pub accent: Color32,
    /// The accent as text and icons.
    pub accent_text: Color32,
    /// Behind what is chosen.
    pub accent_bg: Color32,
    /// Text on the accent.
    pub on_accent: Color32,
}

const BLACK: Palette = Palette {
    bg: rgb(0x000000),
    side: rgb(0x0D0D0D),
    card: rgb(0x0B0B0B),
    raised: rgb(0x161616),
    line: rgb(0x262626),
    chip: rgb(0x333333),
    text: rgb(0xF2F2F2),
    soft: rgb(0xD0D0D0),
    muted: rgb(0x8A8A8A),
    accent: rgb(0xE0218A),
    accent_text: rgb(0xFF8CC6),
    accent_bg: rgb(0x2A0A1B),
    on_accent: Color32::BLACK,
};
const DARK: Palette = Palette {
    bg: rgb(0x16161A),
    side: rgb(0x1B1B20),
    card: rgb(0x1E1E23),
    raised: rgb(0x26262C),
    line: rgb(0x2E2E35),
    chip: rgb(0x3C3C45),
    text: rgb(0xF5F5F7),
    soft: rgb(0xD4D4DA),
    muted: rgb(0xA1A1AA),
    ..BLACK
};
const LIGHT: Palette = Palette {
    bg: rgb(0xFFFFFF),
    side: rgb(0xF3F3F5),
    card: rgb(0xF7F7F9),
    raised: rgb(0xE8E8EC),
    line: rgb(0xE0E0E5),
    chip: rgb(0xCFCFD6),
    text: rgb(0x0B0B0C),
    soft: rgb(0x3A3A40),
    muted: rgb(0x6B6B73),
    ..BLACK
};

thread_local! {
    /// Only the window's own thread draws.
    static NOW: Cell<Palette> = const { Cell::new(BLACK) };
}

/// The colours to draw with.
pub fn pal() -> Palette {
    NOW.get()
}

/// A pixel of a wallpaper behind the list on the left: mostly the list's own colour `side`, so that
/// [over_picture]'s text reads on any picture.
pub fn behind(side: Color32, pixel: Color32) -> Color32 {
    side.lerp_to_gamma(pixel, 0.28)
}

/// While something is drawn over a wallpaper, faint text is as strong as the rest.
pub fn over_picture(draw: impl FnOnce()) {
    let before = NOW.get();
    NOW.set(Palette { muted: before.soft, ..before });
    draw();
    NOW.set(before);
}

/// Black or white, whichever reads better on `c` (WCAG contrast).
fn on(c: Color32) -> Color32 {
    let [r, g, b, _] = egui::Rgba::from(c).to_array();
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 { Color32::BLACK } else { Color32::WHITE }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub theme: Theme,
    /// The mid shade of a preset, or a colour of the user's own.
    pub accent: Color32,
    /// The Recent list is folded up.
    pub recent_folded: bool,
    /// The phone's wallpaper behind the devices.
    pub wallpaper: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { theme: Theme::Black, accent: PRESETS[0].2, recent_folded: false, wallpaper: true }
    }
}

impl Look {
    fn palette(self, system_dark: bool) -> Palette {
        let base = match self.theme {
            Theme::Black => BLACK,
            Theme::Dark => DARK,
            Theme::Light => LIGHT,
            Theme::System if system_dark => DARK,
            Theme::System => LIGHT,
        };
        let light = base.bg == LIGHT.bg;
        let accent_text = if light {
            self.accent.lerp_to_gamma(Color32::BLACK, 0.2)
        } else {
            PRESETS.iter().find(|p| p.2 == self.accent).map_or_else(|| self.accent.lerp_to_gamma(Color32::WHITE, 0.45), |p| p.1)
        };
        let accent_bg = base.bg.lerp_to_gamma(self.accent, if light { 0.14 } else { 0.2 });
        Palette { accent: self.accent, accent_text, accent_bg, on_accent: on(self.accent), ..base }
    }

    /// Makes these the colours of the window, its frame too. Call it for each picture: the system's
    /// theme can change at any time.
    pub fn apply(self, ctx: &egui::Context) {
        let p = self.palette(ctx.input(|i| i.raw.system_theme) != Some(EguiTheme::Light));
        let dark = p.bg != LIGHT.bg;
        let id = egui::Id::unique("look");
        if ctx.data(|d| d.get_temp::<(Color32, Color32)>(id)) == Some((p.bg, p.accent)) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(id, (p.bg, p.accent)));
        NOW.set(p);
        let theme = if dark { EguiTheme::Dark } else { EguiTheme::Light };
        ctx.set_theme(theme);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.card;
        v.extreme_bg_color = p.bg;
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = p.accent.gamma_multiply(0.5);
        ctx.set_visuals_of(theme, v);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(match self.theme {
            Theme::System => SystemTheme::SystemDefault,
            _ if dark => SystemTheme::Dark,
            _ => SystemTheme::Light,
        }));
        ctx.request_repaint();
    }

    pub fn to_text(self) -> String {
        let [r, g, b, _] = self.accent.to_array();
        serde_json::json!({ "theme": format!("{:?}", self.theme), "accent": format!("#{r:02X}{g:02X}{b:02X}"), "recent_folded": self.recent_folded, "wallpaper": self.wallpaper }).to_string()
    }

    /// What is missing or unreadable is as at the first start.
    pub fn from_text(text: &str) -> Look {
        let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let old = Look::default();
        Look {
            theme: THEMES.into_iter().find(|(t, _)| v["theme"] == format!("{t:?}")).map_or(old.theme, |(t, _)| t),
            accent: v["accent"].as_str().and_then(|a| Color32::from_hex(a).ok()).unwrap_or(old.accent),
            recent_folded: v["recent_folded"] == true,
            wallpaper: v["wallpaper"].as_bool().unwrap_or(old.wallpaper),
        }
    }

    fn file() -> Option<std::path::PathBuf> {
        Some(crate::data_file()?.with_file_name("look.json"))
    }

    pub fn load() -> Look {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Look::default, |t| Look::from_text(&t))
    }

    pub fn save(self) {
        if let Some(f) = Self::file() {
            let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
            let _ = std::fs::write(f, self.to_text());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_reads_over_any_wallpaper() {
        let light = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        for p in [BLACK, DARK, LIGHT] {
            for pixel in [Color32::WHITE, Color32::BLACK, Color32::RED, Color32::GREEN, Color32::BLUE] {
                let (a, b) = (light(p.soft), light(behind(p.side, pixel)));
                let contrast = a.max(b) / a.min(b);
                assert!(contrast >= 4.5, "{contrast} on {pixel:?} over {:?}", p.side);
            }
        }
    }

    #[test]
    fn a_look_is_kept_and_readable() {
        for (theme, _) in THEMES {
            let look = Look { theme, accent: PRESETS[3].2, recent_folded: theme == Theme::Dark, wallpaper: theme == Theme::Dark };
            assert_eq!(Look::from_text(&look.to_text()), look);
        }
        assert!(Look::from_text(r#"{"theme":"Dark"}"#).wallpaper, "kept by a version without it");
        assert_eq!(Look::from_text("not json"), Look::default());
        // Text on the accent reads on dark and bright colours.
        assert_eq!((on(rgb(0xE0218A)), on(rgb(0x102060)), on(rgb(0xFFFF80))), (Color32::BLACK, Color32::WHITE, Color32::BLACK));
        // Today's look is the first choice, unchanged.
        assert_eq!(Look::default().palette(true).bg, Color32::BLACK);
    }
}
