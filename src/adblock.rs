use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
};

const SAFE_HOSTS: &[&str] = &[
    "optic.local",
    "googlevideo.com",
    "ytimg.com",
    "ggpht.com",
    "youtubei.googleapis.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "accounts.google.com",
    "fonts.gstatic.com",
];

const BLOCKED_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "googletagservices.com",
    "adservice.google.",
    "pagead2.googlesyndication.com",
    "mc.yandex.ru",
    "an.yandex.ru",
    "adfox.ru",
    "connect.facebook.net",
    "pixel.facebook.com",
    "ads-twitter.com",
    "analytics.tiktok.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "criteo.net",
    "adnxs.com",
    "rubiconproject.com",
    "pubmatic.com",
    "openx.net",
    "scorecardresearch.com",
    "quantserve.com",
    "hotjar.com",
    "clarity.ms",
    "bugsnag.com",
    "newrelic.com",
    "nr-data.net",
    "amazon-adsystem.com",
    "moatads.com",
    "serving-sys.com",
    "adsrvr.org",
    "casalemedia.com",
    "indexww.com",
    "bidswitch.net",
    "smartadserver.com",
    "mgid.com",
    "zedo.com",
    "popads.net",
    "propellerads.com",
    "top-fwz1.mail.ru",
    "counter.yadro.ru",
];

const BLOCKED_PATHS: &[&str] = &[
    "/pagead/",
    "/adsense/",
    "/adserver/",
    "/analytics.js",
    "/gtag/js",
    "/fbevents.js",
    "/metrika/tag.js",
];

fn extract_host_and_path(uri: &str) -> Option<(&str, &str)> {
    let after_scheme = uri.split_once("://")?.1;
    match after_scheme.find('/') {
        Some(idx) => {
            let host_port = &after_scheme[..idx];
            let host = host_port.split(':').next().unwrap_or(host_port);
            Some((host, &after_scheme[idx..]))
        }
        None => {
            let host = after_scheme.split(':').next().unwrap_or(after_scheme);
            Some((host, "/"))
        }
    }
}

pub fn should_block(
    uri: &str,
    ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    adblock_enabled: bool,
    lite_mode_enabled: bool,
) -> bool {
    if uri.is_empty()
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET
    {
        return false;
    }

    if lite_mode_enabled
        && (ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE
            || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA
            || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT)
    {
        return true;
    }

    if !adblock_enabled {
        return false;
    }

    let lower = uri.to_ascii_lowercase();
    let Some((host, path)) = extract_host_and_path(&lower) else {
        return false;
    };

    for safe in SAFE_HOSTS {
        if host == *safe || host.ends_with(&format!(".{safe}")) {
            return false;
        }
    }

    for blocked in BLOCKED_HOSTS {
        if host.contains(blocked) {
            return true;
        }
    }

    for marker in BLOCKED_PATHS {
        if path.contains(marker) {
            return true;
        }
    }

    false
}
