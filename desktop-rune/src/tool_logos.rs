use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use reqwest::{Client, Url};
use rune::{Color, El, ImageCache, ImageLimits, Pixels, SurfaceFit};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::state::{State, items, string};

const LIMIT: usize = 96;
const MAX_BYTES: usize = 128 * 1024;
const RETRY: Duration = Duration::from_secs(60);
static DOWNLOADS: Semaphore = Semaphore::const_new(4);

struct Entry {
    url: String,
    started: Instant,
    pixels: Option<Logo>,
}
struct Logo {
    pixels: Pixels,
    luminance: f32,
    single_tone: bool,
}
#[derive(Default)]
pub(crate) struct Cache(HashMap<String, Entry>);

fn id(raw: &str) -> &str {
    if raw == "googlecalendar" {
        "calendar"
    } else {
        raw
    }
}

fn permitted(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let (prefix, allow_dot) = match url.host_str()? {
        "logos.composio.dev" => ("/api/", false),
        "assets.composio.dev" => ("/logos/", true),
        _ => return None,
    };
    let name = url.path().strip_prefix(prefix)?;
    if name.is_empty()
        || name.len() > 120
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || (allow_dot && b == b'.')
        })
    {
        return None;
    }
    Some(url)
}

fn decode(mut bytes: Vec<u8>, mime: &str) -> Option<Logo> {
    if bytes.len() > MAX_BYTES || bytes.is_empty() {
        return None;
    }
    if mime == "image/svg+xml" {
        // Rune's SVG parser does not resolve external resources; also reject embedded documents.
        const SVG11: &str = r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">"#;
        let document = std::str::from_utf8(&bytes).ok()?;
        // Some provider marks use the standard SVG 1.1 declaration. Strip that exact
        // declaration without resolving it; any other DTD or entity is rejected.
        if document.contains(SVG11) {
            bytes = document.replace(SVG11, "").into_bytes();
        }
        let source = std::str::from_utf8(&bytes).ok()?.to_ascii_lowercase();
        if !source.contains("<svg")
            || source.contains("<!doctype")
            || source.contains("<!entity")
            || source.split("data:").skip(1).any(|embedded| {
                ![
                    "image/png;base64,",
                    "image/jpeg;base64,",
                    "image/webp;base64,",
                ]
                .iter()
                .any(|prefix| embedded.starts_with(prefix))
            })
            || source.contains("<script")
        {
            return None;
        }
    } else if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
        return None;
    }
    let limits = ImageLimits::new()
        .with_max_source_side(1024)
        .with_max_source_pixels(1_048_576)
        .with_max_source_alloc(8 * 1024 * 1024)
        .with_first_frame_only(true);
    let cache = ImageCache::new(Arc::new(|| {}));
    let image = cache.load_scaled_with_limits(bytes, 24.0, 2.0, limits);
    image.wait().ok()?;
    let pixels = image.pixels().clone();
    let (luminance, single_tone) = logo_tone(&pixels)?;
    Some(Logo {
        pixels,
        luminance,
        single_tone,
    })
}

// Use the existing theme's contrasting ink as a small substrate for monochrome
// third-party marks that would otherwise disappear. No recoloring of brand art.
fn logo_tone(pixels: &Pixels) -> Option<(f32, bool)> {
    let (_, _, rgba) = pixels.to_rgba()?;
    let mut weight = 0.0;
    let mut luminance = 0.0;
    let mut colorful = 0.0;
    let mut dark = 0.0;
    let mut light = 0.0;
    for pixel in rgba.as_chunks::<4>().0 {
        let a = f32::from(pixel[3]) / 255.0;
        if a < 0.125 {
            continue;
        }
        let channels = [pixel[0], pixel[1], pixel[2]];
        if channels.iter().max()? - channels.iter().min()? > 24 {
            colorful += a;
        }
        let [r, g, b] = channels.map(|v| {
            let x = f32::from(v) / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if l < 0.18 {
            dark += a;
        }
        if l > 0.65 {
            light += a;
        }
        luminance += l * a;
        weight += a;
    }
    (weight > 0.0).then(|| {
        // Color marks and black-and-white artwork already have a visible
        // identity. Only nearly monochrome single-tone marks need the lift.
        let single_tone =
            colorful < weight * 0.1 && !(dark >= weight * 0.12 && light >= weight * 0.12);
        (luminance / weight, single_tone)
    })
}

fn plate(logo: &Logo, t: crate::theme::Theme) -> Color {
    let contrast = |background: Color| {
        let l = background.luminance();
        (logo.luminance.max(l) + 0.05) / (logo.luminance.min(l) + 0.05)
    };
    if logo.single_tone && contrast(t.card) < 3.0 && contrast(t.ink) > contrast(t.card) {
        t.ink
    } else {
        t.card
    }
}

async fn download(url: Url) -> Option<Logo> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .ok()
        })
        .as_ref()?;
    let _slot = DOWNLOADS.acquire().await.ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return None;
    }
    let mime = response
        .headers()
        .get("content-type")?
        .to_str()
        .ok()?
        .split(';')
        .next()?
        .trim()
        .to_owned();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || decode(bytes, &mime))
        .await
        .ok()?
}

fn retry_due(entry: Option<&Entry>, now: Instant) -> bool {
    entry.is_none_or(|entry| {
        entry.pixels.is_none() && now.saturating_duration_since(entry.started) >= RETRY
    })
}

fn catalog_logo(toolkit: &str, metadata: &str) -> Option<(Url, Option<Url>)> {
    if toolkit.is_empty()
        || toolkit.len() > 100
        || !toolkit
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let fallback = permitted(&format!(
        "https://logos.composio.dev/api/{}",
        toolkit.to_ascii_lowercase()
    ));
    let url = permitted(metadata).or_else(|| fallback.clone())?;
    Some((url, fallback))
}

pub(crate) fn load_connected(s: &mut State, doc: &Value) {
    let Some(statuses) = doc["statuses"].as_object() else {
        return;
    };
    let now = Instant::now();
    let apps: Vec<_> = statuses.keys().filter_map(|key| {
        if !retry_due(s.tool_logos.0.get(id(key)), now) { return None; }
        let slug = if key == "calendar" { "googlecalendar" } else { key };
        if slug.len() > 63 || slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') { return None; }
        Some(serde_json::json!({"toolkit":slug,"logo_url":format!("https://logos.composio.dev/api/{slug}")}))
    }).take(24).collect();
    load(s, &serde_json::json!({"apps": apps}));
}

pub(crate) fn load(s: &mut State, catalog: &Value) {
    // Offline review data never initiates external connections.
    if std::env::var_os("BUD_DESKTOP_PREVIEW").is_some() {
        #[cfg(debug_assertions)]
        if let Some(folder) = std::env::var_os("BUD_PREVIEW_LOGOS") {
            load_review_assets(s, catalog, std::path::Path::new(&folder));
        }
        return;
    }
    let Some(handle) = s.handle.clone() else {
        return;
    };
    for row in items(&catalog["apps"]).iter().take(24) {
        let toolkit = string(row, "toolkit");
        let Some((url, fallback)) = catalog_logo(toolkit, string(row, "logo_url")) else {
            continue;
        };
        let key = id(toolkit).to_owned();
        let now = Instant::now();
        let entries = &mut s.tool_logos.0;
        if entries
            .get(&key)
            .is_some_and(|e| e.url == url.as_str() && !retry_due(Some(e), now))
        {
            continue;
        }
        if entries.len() >= LIMIT
            && !entries.contains_key(&key)
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, e)| e.started)
                .map(|(k, _)| k.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(
            key.clone(),
            Entry {
                url: url.as_str().into(),
                started: now,
                pixels: None,
            },
        );
        let handle = handle.clone();
        tokio::spawn(async move {
            let result = match download(url.clone()).await {
                Some(pixels) => Some(pixels),
                None => match fallback.filter(|other| other != &url) {
                    Some(other) => download(other).await,
                    None => None,
                },
            };
            handle.update(move |s, _| {
                if let Some(entry) = s.tool_logos.0.get_mut(&key)
                    && entry.started == now
                    && entry.url == url.as_str()
                {
                    entry.pixels = result;
                }
            });
        });
    }
}

#[cfg(debug_assertions)]
fn load_review_assets(s: &mut State, catalog: &Value, folder: &std::path::Path) {
    use std::io::Read;
    for row in items(&catalog["apps"]).iter().take(24) {
        let toolkit = string(row, "toolkit");
        let logo = string(row, "logo_url");
        let Some((url, _)) = catalog_logo(toolkit, logo) else {
            continue;
        };
        let file = folder.join(format!("{}.svg", toolkit.to_ascii_lowercase()));
        let mut bytes = Vec::new();
        if std::fs::File::open(file)
            .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
            .is_err()
        {
            continue;
        }
        if let Some(pixels) = decode(bytes, "image/svg+xml") {
            s.tool_logos.0.insert(
                id(toolkit).into(),
                Entry {
                    url: url.as_str().into(),
                    started: Instant::now(),
                    pixels: Some(pixels),
                },
            );
        }
    }
}

pub(crate) fn visual(s: &State, toolkit: &str, t: crate::theme::Theme) -> Option<El> {
    let logo = s.tool_logos.0.get(id(toolkit))?.pixels.as_ref()?;
    Some(
        rune::el()
            .size(32., 32.)
            .radius(8.0)
            .fill(plate(logo, t))
            .border(0.5, t.card_border)
            .center()
            .child(
                rune::el()
                    .key(format!("toolkit-logo-{toolkit}"))
                    .size(24., 24.)
                    .pixels_fit(&logo.pixels, SurfaceFit::Fit)
                    .a11y_hidden(),
            )
            .a11y_hidden(),
    )
}

#[cfg(test)]
pub(crate) fn fixture_mark(s: &mut State, toolkit: &str) {
    s.tool_logos.0.insert(id(toolkit).into(), Entry {
        url: format!("https://logos.composio.dev/api/{toolkit}"),
        started: Instant::now(),
        pixels: decode(br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M4 4h16v16H4z" fill="#1c1c1c"/></svg>"##.to_vec(), "image/svg+xml"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_urls_are_locked_to_composio_logo_services() {
        for good in [
            "https://logos.composio.dev/api/gmail",
            "https://assets.composio.dev/logos/github.png",
        ] {
            assert!(permitted(good).is_some());
        }
        for bad in [
            "http://logos.composio.dev/api/gmail",
            "https://logos.composio.dev.evil.com/api/gmail",
            "https://logos.composio.dev/api/gmail?token=x",
            "https://logos.composio.dev:8080/api/gmail",
            "https://evil@logos.composio.dev/api/gmail",
            "https://logos.composio.dev/api/a/b",
            "https://assets.composio.dev/logos/%2fsecret",
            "http://127.0.0.1:8080/api/gmail",
        ] {
            assert!(permitted(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn failed_connected_logo_retries_after_cooldown_and_missing_metadata_has_trusted_fallback() {
        let now = Instant::now();
        let mut entry = Entry {
            url: "https://logos.composio.dev/api/gmail".into(),
            started: now,
            pixels: None,
        };
        assert!(!retry_due(Some(&entry), now));
        assert!(retry_due(Some(&entry), now + RETRY));
        assert!(retry_due(None, now));
        entry.pixels = decode(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#123456"/></svg>"##.to_vec(),
            "image/svg+xml",
        );
        assert!(entry.pixels.is_some());
        assert!(!retry_due(Some(&entry), now + RETRY));
        for metadata in ["", "http://127.0.0.1/logo", "https://other.example/logo"] {
            let (url, fallback) = catalog_logo("gmail", metadata).unwrap();
            assert_eq!(url.as_str(), "https://logos.composio.dev/api/gmail");
            assert_eq!(fallback, Some(url));
        }
        assert!(catalog_logo("../secret", "").is_none());
    }

    #[test]
    #[ignore = "requires public Composio CDN"]
    fn live_composio_logo_metadata_decodes() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            for slug in ["gmail", "googlecalendar", "figma", "notion", "slack"] {
                let url = permitted(&format!("https://logos.composio.dev/api/{slug}")).unwrap();
                let pixels = download(url)
                    .await
                    .unwrap_or_else(|| panic!("CDN logo failed: {slug}"));
                assert_ne!(pixels.pixels.size(), (0, 0), "{slug}");
            }
        });
    }

    #[test]
    fn monochrome_marks_remain_legible_on_all_three_theme_palettes() {
        let black = decode(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="20" height="20" fill="#161616"/></svg>"##.to_vec(),
            "image/svg+xml",
        ).unwrap();
        let white = decode(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="20" height="20" fill="#f9f9f9"/></svg>"##.to_vec(),
            "image/svg+xml",
        ).unwrap();
        assert!(black.luminance < 0.02);
        assert!(white.luminance > 0.9);
        let colored = decode(br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#4285f4"/></svg>"##.to_vec(), "image/svg+xml").unwrap();
        let mixed = decode(br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#fff"/><rect width="12" height="24" fill="#000"/></svg>"##.to_vec(), "image/svg+xml").unwrap();
        assert!(!colored.single_tone);
        assert!(!mixed.single_tone);
        for theme in ["studio", "paper", "stone"] {
            for mode in ["light", "dark"] {
                let t = crate::theme::Theme::new(
                    &serde_json::json!({"theme":theme,"mode":mode}),
                    false,
                );
                assert_eq!(plate(&colored, t), t.card);
                assert_eq!(plate(&mixed, t), t.card);
                for logo in [&black, &white] {
                    let bg = plate(logo, t).luminance();
                    let contrast =
                        (bg.max(logo.luminance) + 0.05) / (bg.min(logo.luminance) + 0.05);
                    assert!(contrast >= 3.0, "{theme} {mode}: {contrast}");
                }
            }
        }
        assert!(
            decode(
                br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"##.to_vec(),
                "image/svg+xml"
            )
            .is_none()
        );
    }

    #[test]
    fn safe_svg_renders_to_pixels_and_dangerous_documents_are_rejected() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="20" height="20" fill="#4285f4"/></svg>"##;
        assert!(decode(svg.to_vec(), "image/svg+xml").is_some());
        assert!(decode(b"<!DOCTYPE svg><svg />".to_vec(), "image/svg+xml").is_none());
        assert!(decode(vec![0; MAX_BYTES + 1], "image/png").is_none());
        assert!(
            decode(
                b"<svg><script>alert(1)</script></svg>".to_vec(),
                "image/svg+xml"
            )
            .is_none()
        );
    }
}
