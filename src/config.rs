use std::fs;
use std::path::Path;

pub const START_PAGE_URL: &str = "https://optic.local/startpage.html";
pub const SETTINGS_PAGE_URL: &str = "https://optic.local/settings.html";

#[derive(Clone, Debug)]
pub struct Config {
    pub home_url: String,
    pub search_template: String,
    pub theme_index: usize,
    pub max_ram_budget_mb: u32,
    pub renderer_process_limit: u32,
    pub v8_max_old_space_mb: u32,
    pub disk_cache_size_bytes: u32,
    pub media_cache_size_bytes: u32,
    pub suspend_after_sec: u64,
    pub discard_after_sec: u64,
    pub auto_trim_interval_sec: u64,
    pub adblock_enabled: bool,
    pub lite_mode_enabled: bool,
    pub disable_gpu: bool,
    pub enable_low_end_device_mode: bool,
    pub zapret_enabled: bool,
    pub zapret_profile: String,
    pub zapret_scope: String,
    pub custom_color1: String,
    pub custom_color2: String,
    pub custom_dark: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            home_url: START_PAGE_URL.to_string(),
            search_template: "https://duckduckgo.com/?q={0}".to_string(),
            theme_index: 0,
            max_ram_budget_mb: 500,
            renderer_process_limit: 4,
            v8_max_old_space_mb: 384,
            disk_cache_size_bytes: 128 * 1024 * 1024,
            media_cache_size_bytes: 64 * 1024 * 1024,
            suspend_after_sec: 45,
            discard_after_sec: 240,
            auto_trim_interval_sec: 30,
            adblock_enabled: true,
            lite_mode_enabled: false,
            disable_gpu: false,
            enable_low_end_device_mode: false,
            zapret_enabled: false,
            zapret_profile: "alt1".to_string(),
            zapret_scope: "browser".to_string(),
            custom_color1: "#58c4f6".to_string(),
            custom_color2: "#a78bfa".to_string(),
            custom_dark: true,
        }
    }
}

impl Config {
    pub fn load_from_dir(exe_dir: &Path) -> Self {
        let mut cfg = Self::default();
        let ini_path = exe_dir.join("optic.ini");
        let Ok(content) = fs::read_to_string(ini_path) else {
            return cfg;
        };

        for raw in content.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            cfg.apply_key(k.trim(), v.trim());
        }
        cfg
    }

    pub fn save_theme_index(&self, exe_dir: &Path, theme_idx: usize) {
        self.save_key(exe_dir, "ThemeIndex", &theme_idx.to_string());
    }

    pub fn save_key(&self, exe_dir: &Path, key: &str, value: &str) {
        let ini_path = exe_dir.join("optic.ini");
        let content = fs::read_to_string(&ini_path).unwrap_or_default();
        let needle = format!("{}=", key.to_ascii_lowercase());
        let mut found = false;
        let mut lines: Vec<String> = content
            .lines()
            .map(|l| {
                let trim = l.trim();
                if trim.to_ascii_lowercase().starts_with(&needle) {
                    found = true;
                    format!("{key}={value}")
                } else {
                    l.to_string()
                }
            })
            .collect();
        if !found {
            lines.push(format!("{key}={value}"));
        }
        let _ = fs::write(&ini_path, lines.join("\r\n"));
    }

    fn apply_key(&mut self, key: &str, val: &str) {
        match key.to_ascii_lowercase().as_str() {
            "homeurl" if !val.is_empty() => self.home_url = val.to_string(),
            "searchtemplate" if !val.is_empty() => self.search_template = val.to_string(),
            "themeindex" => {
                if let Ok(v) = val.parse::<usize>() {
                    self.theme_index = v;
                }
            }
            "maxrambudgetmb" => {
                if let Ok(v) = val.parse::<u32>() {
                    self.max_ram_budget_mb = v.clamp(100, 4000);
                }
            }
            "rendererprocesslimit" => {
                if let Ok(v) = val.parse::<u32>() {
                    self.renderer_process_limit = v.clamp(1, 16);
                }
            }
            "v8maxoldspacemb" => {
                if let Ok(v) = val.parse::<u32>() {
                    self.v8_max_old_space_mb = v.clamp(64, 4096);
                }
            }
            "suspendafterseconds" => {
                if let Ok(v) = val.parse::<u64>() {
                    self.suspend_after_sec = v.max(5);
                }
            }
            "discardafterseconds" => {
                if let Ok(v) = val.parse::<u64>() {
                    self.discard_after_sec = v.max(15);
                }
            }
            "autotrimintervalseconds" => {
                if let Ok(v) = val.parse::<u64>() {
                    self.auto_trim_interval_sec = v;
                }
            }
            "adblockenabledbydefault" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.adblock_enabled = v;
                }
            }
            "litemodeenabledbydefault" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.lite_mode_enabled = v;
                }
            }
            "disablegpu" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.disable_gpu = v;
                }
            }
            "enablelowenddevicemode" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.enable_low_end_device_mode = v;
                }
            }
            "zapretenabled" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.zapret_enabled = v;
                }
            }
            "zapretprofile" if !val.is_empty() => {
                self.zapret_profile = val.to_ascii_lowercase();
            }
            "zapretscope" if !val.is_empty() => {
                self.zapret_scope = val.to_ascii_lowercase();
            }
            "customcolor1" if !val.is_empty() => {
                self.custom_color1 = val.to_string();
            }
            "customcolor2" if !val.is_empty() => {
                self.custom_color2 = val.to_string();
            }
            "customdark" => {
                if let Ok(v) = val.parse::<bool>() {
                    self.custom_dark = v;
                }
            }
            _ => {}
        }
    }

    pub fn build_chromium_args(&self, proxy_port: Option<u16>) -> String {
        let mut args = format!(
            "--renderer-process-limit={} \
             --js-flags=\"--max-old-space-size={}\" \
             --disk-cache-size={} \
             --media-cache-size={} \
             --process-per-site \
             --enable-quic \
             --enable-zero-copy \
             --enable-gpu-rasterization \
             --disable-background-networking \
             --disable-component-update \
             --disable-sync \
             --disable-default-apps \
             --disable-extensions \
             --disable-features=Translate,OptimizationHints,MediaRouter,InterestFeedContentSuggestions,BackForwardCache,Prerender2 \
             --no-pings",
            self.renderer_process_limit,
            self.v8_max_old_space_mb,
            self.disk_cache_size_bytes,
            self.media_cache_size_bytes
        );

        if let Some(port) = proxy_port {
            args.push_str(&format!(
                " --proxy-server=\"http://127.0.0.1:{port}\" --proxy-bypass-list=\"optic.local;localhost;127.0.0.1;<local>\""
            ));
        }

        if self.enable_low_end_device_mode {
            args.push_str(" --enable-low-end-device-mode");
        }
        if self.disable_gpu {
            args.push_str(" --disable-gpu --disable-gpu-compositing");
        }
        args
    }

    pub fn resolve_input_to_url(&self, raw: &str) -> String {
        let input = raw.trim();
        let lower = input.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("about:")
            || lower.starts_with("file://")
        {
            return input.to_string();
        }
        if !input.contains(' ') && input.contains('.') {
            return format!("https://{input}");
        }
        let encoded = percent_encode(input);
        self.search_template.replace("{0}", &encoded)
    }
}

pub fn is_media_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("youtube.com")
        || lower.contains("youtu.be")
        || lower.contains("twitch.tv")
        || lower.contains("vimeo.com")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
