use windows::Win32::Foundation::COLORREF;

#[derive(Clone, Copy, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn argb(self, a: u8) -> u32 {
        ((a as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub const fn colorref(self) -> COLORREF {
        COLORREF((self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16))
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            ((a as f32) + ((b as f32) - (a as f32)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub name: &'static str,
    pub winter: bool,
    pub is_dark: bool,
    pub bg_window: Rgb,
    pub bg_window_grad: Rgb,
    pub bg_toolbar: Rgb,
    pub bg_tab_active: Rgb,
    pub bg_tab_inactive: Rgb,
    pub bg_tab_hover: Rgb,
    pub bg_input: Rgb,
    pub bg_button: Rgb,
    pub bg_button_hover: Rgb,
    pub border_subtle: Rgb,
    pub text_primary: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub accent_secondary: Rgb,
    pub amber: Rgb,
    pub red: Rgb,
}

impl ThemePalette {
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            name: b.name,
            winter: b.winter,
            is_dark: if t >= 0.5 { b.is_dark } else { a.is_dark },
            bg_window: a.bg_window.lerp(b.bg_window, t),
            bg_window_grad: a.bg_window_grad.lerp(b.bg_window_grad, t),
            bg_toolbar: a.bg_toolbar.lerp(b.bg_toolbar, t),
            bg_tab_active: a.bg_tab_active.lerp(b.bg_tab_active, t),
            bg_tab_inactive: a.bg_tab_inactive.lerp(b.bg_tab_inactive, t),
            bg_tab_hover: a.bg_tab_hover.lerp(b.bg_tab_hover, t),
            bg_input: a.bg_input.lerp(b.bg_input, t),
            bg_button: a.bg_button.lerp(b.bg_button, t),
            bg_button_hover: a.bg_button_hover.lerp(b.bg_button_hover, t),
            border_subtle: a.border_subtle.lerp(b.border_subtle, t),
            text_primary: a.text_primary.lerp(b.text_primary, t),
            text_muted: a.text_muted.lerp(b.text_muted, t),
            accent: a.accent.lerp(b.accent, t),
            accent_secondary: a.accent_secondary.lerp(b.accent_secondary, t),
            amber: a.amber.lerp(b.amber, t),
            red: a.red.lerp(b.red, t),
        }
    }

    /// JS-вызов для мгновенной перекраски локальной стартовой страницы под активную тему.
    pub fn startpage_sync_script(&self) -> String {
        format!(
            "if (window.__opticApplyTheme) {{ window.__opticApplyTheme({{ \
                bg: '{}', bgGrad: '{}', surface: '{}', surfaceHover: '{}', \
                border: '{}', accent: '{}', accent2: '{}', text: '{}', muted: '{}', winter: {}, isDark: {} \
            }}); }}",
            self.bg_window.hex(),
            self.bg_window_grad.hex(),
            self.bg_toolbar.hex(),
            self.bg_tab_active.hex(),
            self.border_subtle.hex(),
            self.accent.hex(),
            self.accent_secondary.hex(),
            self.text_primary.hex(),
            self.text_muted.hex(),
            self.winter,
            if self.is_dark { "true" } else { "false" }
        )
    }
}

pub const THEMES: &[ThemePalette] = &[
    // 0: Optic
    ThemePalette {
        name: "Optic",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(16, 19, 17),
        bg_window_grad: Rgb::new(27, 35, 26),
        bg_toolbar: Rgb::new(24, 29, 25),
        bg_tab_active: Rgb::new(35, 43, 35),
        bg_tab_inactive: Rgb::new(24, 29, 25),
        bg_tab_hover: Rgb::new(30, 37, 31),
        bg_input: Rgb::new(16, 19, 17),
        bg_button: Rgb::new(24, 29, 25),
        bg_button_hover: Rgb::new(39, 49, 40),
        border_subtle: Rgb::new(48, 59, 49),
        text_primary: Rgb::new(240, 243, 235),
        text_muted: Rgb::new(164, 175, 160),
        accent: Rgb::new(196, 241, 121),
        accent_secondary: Rgb::new(133, 185, 110),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    // 1: Obsidian Violet (глубокий чёрный + неоновая лаванда)
    ThemePalette {
        name: "Обсидиан",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(13, 11, 20),
        bg_window_grad: Rgb::new(28, 20, 46),
        bg_toolbar: Rgb::new(21, 18, 32),
        bg_tab_active: Rgb::new(39, 32, 60),
        bg_tab_inactive: Rgb::new(20, 17, 30),
        bg_tab_hover: Rgb::new(31, 26, 48),
        bg_input: Rgb::new(14, 12, 22),
        bg_button: Rgb::new(30, 25, 46),
        bg_button_hover: Rgb::new(46, 38, 70),
        border_subtle: Rgb::new(62, 50, 92),
        text_primary: Rgb::new(244, 240, 255),
        text_muted: Rgb::new(158, 146, 188),
        accent: Rgb::new(167, 139, 250),
        accent_secondary: Rgb::new(232, 121, 249),
        amber: Rgb::new(251, 191, 36),
        red: Rgb::new(248, 113, 113),
    },
    // 2: Emerald Carbon (тёмный графит + изумруд)
    ThemePalette {
        name: "Изумруд",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(11, 17, 16),
        bg_window_grad: Rgb::new(17, 33, 30),
        bg_toolbar: Rgb::new(17, 25, 24),
        bg_tab_active: Rgb::new(26, 42, 39),
        bg_tab_inactive: Rgb::new(16, 23, 22),
        bg_tab_hover: Rgb::new(22, 34, 32),
        bg_input: Rgb::new(11, 17, 16),
        bg_button: Rgb::new(22, 34, 32),
        bg_button_hover: Rgb::new(32, 50, 47),
        border_subtle: Rgb::new(42, 66, 62),
        text_primary: Rgb::new(236, 250, 246),
        text_muted: Rgb::new(136, 168, 160),
        accent: Rgb::new(52, 211, 153),
        accent_secondary: Rgb::new(45, 212, 191),
        amber: Rgb::new(251, 191, 36),
        red: Rgb::new(248, 113, 113),
    },
    // 3: Sunset Amber (тёплый тёмный + коралловый янтарь)
    ThemePalette {
        name: "Закат",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(20, 14, 15),
        bg_window_grad: Rgb::new(38, 23, 22),
        bg_toolbar: Rgb::new(29, 20, 21),
        bg_tab_active: Rgb::new(49, 34, 33),
        bg_tab_inactive: Rgb::new(27, 19, 20),
        bg_tab_hover: Rgb::new(39, 27, 27),
        bg_input: Rgb::new(20, 14, 15),
        bg_button: Rgb::new(40, 28, 28),
        bg_button_hover: Rgb::new(58, 40, 39),
        border_subtle: Rgb::new(78, 54, 52),
        text_primary: Rgb::new(253, 244, 240),
        text_muted: Rgb::new(186, 154, 148),
        accent: Rgb::new(251, 146, 60),
        accent_secondary: Rgb::new(244, 114, 182),
        amber: Rgb::new(251, 191, 36),
        red: Rgb::new(248, 113, 113),
    },
    // 4: Snow Light (чистая светлая тема в стиле Arc/macOS)
    ThemePalette {
        name: "Светлая",
        winter: false,
        is_dark: false,
        bg_window: Rgb::new(232, 236, 244),
        bg_window_grad: Rgb::new(242, 245, 251),
        bg_toolbar: Rgb::new(247, 249, 253),
        bg_tab_active: Rgb::new(255, 255, 255),
        bg_tab_inactive: Rgb::new(236, 240, 247),
        bg_tab_hover: Rgb::new(245, 247, 252),
        bg_input: Rgb::new(255, 255, 255),
        bg_button: Rgb::new(240, 243, 250),
        bg_button_hover: Rgb::new(227, 233, 245),
        border_subtle: Rgb::new(205, 213, 228),
        text_primary: Rgb::new(24, 30, 44),
        text_muted: Rgb::new(102, 114, 138),
        accent: Rgb::new(37, 99, 235),
        accent_secondary: Rgb::new(124, 58, 237),
        amber: Rgb::new(217, 119, 6),
        red: Rgb::new(220, 38, 38),
    },
    ThemePalette {
        name: "Полярная ночь",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(12, 24, 38),
        bg_window_grad: Rgb::new(23, 52, 74),
        bg_toolbar: Rgb::new(18, 35, 55),
        bg_tab_active: Rgb::new(33, 59, 80),
        bg_tab_inactive: Rgb::new(21, 40, 56),
        bg_tab_hover: Rgb::new(33, 59, 77),
        bg_input: Rgb::new(12, 25, 38),
        bg_button: Rgb::new(28, 50, 68),
        bg_button_hover: Rgb::new(41, 68, 86),
        border_subtle: Rgb::new(51, 78, 97),
        text_primary: Rgb::new(231, 242, 252),
        text_muted: Rgb::new(162, 185, 203),
        accent: Rgb::new(134, 223, 237),
        accent_secondary: Rgb::new(109, 141, 217),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Розовый кварц",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(35, 22, 32),
        bg_window_grad: Rgb::new(65, 37, 54),
        bg_toolbar: Rgb::new(48, 32, 44),
        bg_tab_active: Rgb::new(68, 47, 64),
        bg_tab_inactive: Rgb::new(51, 35, 49),
        bg_tab_hover: Rgb::new(64, 45, 60),
        bg_input: Rgb::new(37, 25, 35),
        bg_button: Rgb::new(56, 39, 51),
        bg_button_hover: Rgb::new(75, 52, 66),
        border_subtle: Rgb::new(96, 65, 83),
        text_primary: Rgb::new(249, 238, 245),
        text_muted: Rgb::new(209, 179, 196),
        accent: Rgb::new(255, 178, 202),
        accent_secondary: Rgb::new(204, 160, 232),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Новогодняя",
        winter: true,
        is_dark: true,
        bg_window: Rgb::new(11, 28, 32),
        bg_window_grad: Rgb::new(24, 69, 56),
        bg_toolbar: Rgb::new(16, 42, 42),
        bg_tab_active: Rgb::new(33, 68, 63),
        bg_tab_inactive: Rgb::new(19, 46, 45),
        bg_tab_hover: Rgb::new(32, 64, 57),
        bg_input: Rgb::new(11, 32, 33),
        bg_button: Rgb::new(25, 54, 50),
        bg_button_hover: Rgb::new(41, 71, 61),
        border_subtle: Rgb::new(54, 87, 74),
        text_primary: Rgb::new(246, 247, 238),
        text_muted: Rgb::new(177, 203, 191),
        accent: Rgb::new(255, 219, 149),
        accent_secondary: Rgb::new(117, 199, 166),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Тихий океан",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(11, 24, 35),
        bg_window_grad: Rgb::new(21, 60, 82),
        bg_toolbar: Rgb::new(17, 38, 54),
        bg_tab_active: Rgb::new(32, 63, 82),
        bg_tab_inactive: Rgb::new(20, 41, 57),
        bg_tab_hover: Rgb::new(29, 56, 75),
        bg_input: Rgb::new(13, 29, 43),
        bg_button: Rgb::new(25, 51, 69),
        bg_button_hover: Rgb::new(39, 73, 93),
        border_subtle: Rgb::new(49, 81, 105),
        text_primary: Rgb::new(237, 247, 252),
        text_muted: Rgb::new(172, 198, 215),
        accent: Rgb::new(118, 217, 250),
        accent_secondary: Rgb::new(57, 154, 172),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Шафран",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(33, 27, 19),
        bg_window_grad: Rgb::new(68, 52, 33),
        bg_toolbar: Rgb::new(45, 37, 26),
        bg_tab_active: Rgb::new(69, 56, 38),
        bg_tab_inactive: Rgb::new(48, 40, 29),
        bg_tab_hover: Rgb::new(61, 50, 36),
        bg_input: Rgb::new(37, 30, 21),
        bg_button: Rgb::new(55, 44, 32),
        bg_button_hover: Rgb::new(80, 64, 43),
        border_subtle: Rgb::new(94, 77, 53),
        text_primary: Rgb::new(251, 243, 228),
        text_muted: Rgb::new(207, 188, 160),
        accent: Rgb::new(242, 204, 113),
        accent_secondary: Rgb::new(221, 148, 101),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Черника",
        winter: false,
        is_dark: true,
        bg_window: Rgb::new(21, 20, 38),
        bg_window_grad: Rgb::new(41, 36, 68),
        bg_toolbar: Rgb::new(30, 28, 50),
        bg_tab_active: Rgb::new(52, 48, 79),
        bg_tab_inactive: Rgb::new(35, 32, 54),
        bg_tab_hover: Rgb::new(48, 44, 70),
        bg_input: Rgb::new(23, 22, 40),
        bg_button: Rgb::new(40, 36, 60),
        bg_button_hover: Rgb::new(61, 54, 87),
        border_subtle: Rgb::new(74, 67, 100),
        text_primary: Rgb::new(243, 239, 255),
        text_muted: Rgb::new(190, 182, 213),
        accent: Rgb::new(198, 175, 255),
        accent_secondary: Rgb::new(144, 166, 238),
        amber: Rgb::new(251, 191, 111),
        red: Rgb::new(244, 142, 142),
    },
    ThemePalette {
        name: "Фарфор",
        winter: false,
        is_dark: false,
        bg_window: Rgb::new(245, 240, 232),
        bg_window_grad: Rgb::new(234, 224, 210),
        bg_toolbar: Rgb::new(250, 246, 239),
        bg_tab_active: Rgb::new(255, 252, 246),
        bg_tab_inactive: Rgb::new(241, 236, 227),
        bg_tab_hover: Rgb::new(248, 242, 233),
        bg_input: Rgb::new(255, 253, 247),
        bg_button: Rgb::new(240, 234, 222),
        bg_button_hover: Rgb::new(232, 223, 209),
        border_subtle: Rgb::new(209, 197, 181),
        text_primary: Rgb::new(48, 40, 32),
        text_muted: Rgb::new(106, 96, 85),
        accent: Rgb::new(135, 80, 45),
        accent_secondary: Rgb::new(160, 103, 66),
        amber: Rgb::new(166, 94, 15),
        red: Rgb::new(174, 56, 49),
    },
];

pub const CUSTOM_THEME_INDEX: usize = THEMES.len();

pub fn build_custom_theme(c1: Rgb, c2: Rgb, is_dark: bool) -> ThemePalette {
    if is_dark {
        let base_dark = Rgb::new(12, 14, 20);
        let bg_window = base_dark.lerp(c1, 0.14);
        let bg_window_grad = base_dark.lerp(c2, 0.24);
        let bg_toolbar = Rgb::new(19, 22, 30).lerp(c1, 0.10);
        let bg_tab_active = Rgb::new(32, 36, 48).lerp(c1, 0.16);
        let bg_tab_inactive = Rgb::new(18, 21, 29).lerp(c1, 0.08);
        let bg_tab_hover = Rgb::new(27, 31, 42).lerp(c2, 0.14);
        let bg_input = Rgb::new(13, 15, 22).lerp(c1, 0.07);
        let bg_button = Rgb::new(25, 29, 40).lerp(c1, 0.11);
        let bg_button_hover = Rgb::new(38, 44, 60).lerp(c2, 0.18);
        let border_subtle = Rgb::new(48, 54, 72).lerp(c1, 0.22);
        ThemePalette {
            name: "Своя тема",
            winter: false,
            is_dark: true,
            bg_window,
            bg_window_grad,
            bg_toolbar,
            bg_tab_active,
            bg_tab_inactive,
            bg_tab_hover,
            bg_input,
            bg_button,
            bg_button_hover,
            border_subtle,
            text_primary: Rgb::new(240, 244, 252),
            text_muted: Rgb::new(152, 162, 186),
            accent: c1,
            accent_secondary: c2,
            amber: Rgb::new(251, 191, 36),
            red: Rgb::new(248, 113, 113),
        }
    } else {
        let base_light = Rgb::new(244, 246, 250);
        let bg_window = base_light.lerp(c1, 0.13);
        let bg_window_grad = base_light.lerp(c2, 0.20);
        let bg_toolbar = Rgb::new(250, 251, 254).lerp(c1, 0.06);
        let bg_tab_active = Rgb::new(255, 255, 255);
        let bg_tab_inactive = Rgb::new(238, 241, 248).lerp(c1, 0.08);
        let bg_tab_hover = Rgb::new(246, 248, 253).lerp(c2, 0.10);
        let bg_input = Rgb::new(255, 255, 255);
        let bg_button = Rgb::new(240, 243, 250).lerp(c1, 0.08);
        let bg_button_hover = Rgb::new(228, 234, 246).lerp(c2, 0.14);
        let border_subtle = Rgb::new(204, 212, 226).lerp(c1, 0.22);
        ThemePalette {
            name: "Своя тема",
            winter: false,
            is_dark: false,
            bg_window,
            bg_window_grad,
            bg_toolbar,
            bg_tab_active,
            bg_tab_inactive,
            bg_tab_hover,
            bg_input,
            bg_button,
            bg_button_hover,
            border_subtle,
            text_primary: Rgb::new(24, 30, 44),
            text_muted: Rgb::new(98, 110, 134),
            accent: c1,
            accent_secondary: c2,
            amber: Rgb::new(217, 119, 6),
            red: Rgb::new(220, 38, 38),
        }
    }
}

pub fn resolve_theme(idx: usize, custom_c1: &str, custom_c2: &str, custom_dark: bool) -> ThemePalette {
    if idx == CUSTOM_THEME_INDEX {
        let c1 = Rgb::from_hex(custom_c1).unwrap_or(Rgb::new(88, 196, 246));
        let c2 = Rgb::from_hex(custom_c2).unwrap_or(Rgb::new(167, 139, 250));
        build_custom_theme(c1, c2, custom_dark)
    } else {
        THEMES[idx % THEMES.len()]
    }
}
