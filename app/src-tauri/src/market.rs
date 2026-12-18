//! The market: one search over MyInstants (meme sounds, scraped) and Freesound (official API).
//! Each source fails on its own; a broken scraper never hides Freesound results.

use serde::{Deserialize, Serialize};
use std::time::Duration;

const MYINSTANTS: &str = "https://www.myinstants.com";
const FREESOUND: &str = "https://freesound.org/apiv2/search/text/";
/// Baked in at build time from the FREESOUND_API_KEY environment variable (never committed).
pub const BUILTIN_FREESOUND_KEY: Option<&str> = option_env!("FREESOUND_API_KEY");
/// Download limit for one sound (a soundboard sound, not an album).
const MAX_BYTES: usize = 25 << 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    /// "myinstants" or "freesound".
    pub source: String,
    pub id: String,
    pub title: String,
    pub audio_url: String,
    pub page_url: Option<String>,
    pub duration: Option<f64>,
    pub author: Option<String>,
    pub license: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SourceError {
    pub source: String,
    pub message: String,
    /// Freesound without a key: the UI shows "add a key" instead of an error.
    pub needs_key: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Results {
    pub items: Vec<Item>,
    pub errors: Vec<SourceError>,
    pub has_more: bool,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Boarder/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if host_allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirected to an unexpected address")
            }
        }))
        .build()
        .expect("http client")
}

/// Searches both sources (an empty query lists what is trending on MyInstants).
pub async fn search(client: &reqwest::Client, query: &str, page: u32, freesound_key: Option<String>) -> Results {
    let query = query.trim();
    let mi = myinstants(client, query, page);
    let fs = async {
        match (&freesound_key, query.is_empty()) {
            (_, true) => Ok((vec![], false)),
            (None, false) => Err(SourceError {
                source: "freesound".into(),
                message: "Add a Freesound API key in Settings to search Freesound too.".into(),
                needs_key: true,
            }),
            (Some(key), false) => freesound(client, query, page, key).await.map_err(|e| SourceError {
                source: "freesound".into(),
                message: e,
                needs_key: false,
            }),
        }
    };
    let (mi, fs) = tokio_join(mi, fs).await;
    let mut out = Results::default();
    let (mi_items, mi_more) = match mi {
        Ok(v) => v,
        Err(e) => {
            out.errors.push(SourceError { source: "myinstants".into(), message: e, needs_key: false });
            (vec![], false)
        }
    };
    let (fs_items, fs_more) = match fs {
        Ok(v) => v,
        Err(e) => {
            out.errors.push(e);
            (vec![], false)
        }
    };
    // Interleave two MyInstants results per Freesound one: memes first, both visible.
    let mut a = mi_items.into_iter();
    let mut b = fs_items.into_iter();
    loop {
        let x = a.next();
        let y = a.next();
        let z = b.next();
        if x.is_none() && y.is_none() && z.is_none() {
            break;
        }
        out.items.extend([x, y, z].into_iter().flatten());
    }
    out.has_more = mi_more || fs_more;
    out
}

async fn tokio_join<A, B>(a: impl std::future::Future<Output = A>, b: impl std::future::Future<Output = B>) -> (A, B) {
    // Two futures concurrently without pulling in a join macro crate.
    let a = std::pin::pin!(a);
    let b = std::pin::pin!(b);
    let mut a = Some(a);
    let mut b = Some(b);
    let mut ra = None;
    let mut rb = None;
    std::future::poll_fn(|cx| {
        use std::task::Poll;
        if let Some(f) = a.as_mut() {
            if let Poll::Ready(v) = f.as_mut().poll(cx) {
                ra = Some(v);
                a = None;
            }
        }
        if let Some(f) = b.as_mut() {
            if let Poll::Ready(v) = f.as_mut().poll(cx) {
                rb = Some(v);
                b = None;
            }
        }
        if a.is_none() && b.is_none() { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    (ra.unwrap(), rb.unwrap())
}

fn http_error(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "timed out".into()
    } else if e.is_connect() {
        "can't connect (offline?)".into()
    } else if let Some(s) = e.status() {
        format!("server answered {s}")
    } else {
        e.to_string()
    }
}

async fn myinstants(client: &reqwest::Client, query: &str, page: u32) -> Result<(Vec<Item>, bool), String> {
    let mut url = if query.is_empty() {
        reqwest::Url::parse(&format!("{MYINSTANTS}/en/index/us/")).unwrap()
    } else {
        let mut u = reqwest::Url::parse(&format!("{MYINSTANTS}/en/search/")).unwrap();
        u.query_pairs_mut().append_pair("name", query);
        u
    };
    if page > 1 {
        url.query_pairs_mut().append_pair("page", &page.to_string());
    }
    let resp = client.get(url).send().await.map_err(http_error)?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok((vec![], false)); // past the last page
    }
    let html = resp.error_for_status().map_err(http_error)?.text().await.map_err(http_error)?;
    let items = parse_myinstants(&html);
    if items.is_empty() && !html.contains("instants") {
        return Err("MyInstants changed its page layout; its results are unavailable for now.".into());
    }
    // The pages load more with JavaScript and carry no "next" link; a full page (36 per page)
    // means there may be more. Past the end the site answers 404 (handled above) or an
    // empty page.
    let more = items.len() >= 30;
    Ok((items, more))
}

/// Parses a MyInstants result page: each `<div class="instant">` has a play button with the
/// MP3 path and an `instant-link` anchor with the title and page.
pub fn parse_myinstants(html: &str) -> Vec<Item> {
    html.split("<div class=\"instant\">")
        .skip(1)
        .filter_map(|block| {
            let path = between(block, "play('", "'")?;
            let link = block.find("instant-link").map(|i| &block[..i]).and_then(|b| b.rfind("href=\"").map(|j| &b[j + 6..]));
            let page = link.and_then(|l| l.split('"').next());
            let title = between(block, "instant-link", "</a>").and_then(|t| t.split('>').nth(1)).map(decode_entities)?;
            let id = page
                .and_then(|p| p.trim_end_matches('/').rsplit('/').next())
                .unwrap_or(path)
                .to_string();
            Some(Item {
                source: "myinstants".into(),
                id,
                title: title.trim().to_string(),
                audio_url: absolute(path),
                page_url: page.map(absolute),
                duration: None,
                author: None,
                license: None,
            })
        })
        .collect()
}

fn absolute(p: &str) -> String {
    if p.starts_with("http") { p.to_string() } else { format!("{MYINSTANTS}{p}") }
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[derive(Deserialize)]
struct FsPage {
    results: Vec<FsSound>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct FsSound {
    id: u64,
    name: String,
    duration: Option<f64>,
    username: Option<String>,
    license: Option<String>,
    url: Option<String>,
    previews: std::collections::HashMap<String, String>,
}

async fn freesound(client: &reqwest::Client, query: &str, page: u32, key: &str) -> Result<(Vec<Item>, bool), String> {
    let mut url = reqwest::Url::parse(FREESOUND).unwrap();
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("page", &page.max(1).to_string())
        .append_pair("page_size", "18")
        .append_pair("filter", "duration:[0 TO 45]")
        .append_pair("fields", "id,name,duration,username,license,url,previews")
        .append_pair("token", key);
    let resp = client.get(url).send().await.map_err(http_error)?;
    match resp.status().as_u16() {
        401 | 403 => return Err("Freesound rejected the API key.".into()),
        404 => return Ok((vec![], false)),
        _ => {}
    }
    let page: FsPage = resp.error_for_status().map_err(http_error)?.json().await.map_err(http_error)?;
    let items = page
        .results
        .into_iter()
        .filter_map(|s| {
            let audio = s.previews.get("preview-hq-mp3").or_else(|| s.previews.get("preview-lq-mp3"))?.clone();
            Some(Item {
                source: "freesound".into(),
                id: s.id.to_string(),
                title: strip_ext(&s.name),
                audio_url: audio,
                page_url: s.url,
                duration: s.duration,
                author: s.username,
                license: s.license.map(|l| license_name(&l)),
            })
        })
        .collect();
    Ok((items, page.next.is_some()))
}

fn strip_ext(name: &str) -> String {
    for ext in [".wav", ".mp3", ".ogg", ".flac", ".aif", ".aiff", ".m4a"] {
        if name.to_ascii_lowercase().ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

fn license_name(url: &str) -> String {
    let u = url.to_ascii_lowercase();
    if u.contains("publicdomain/zero") {
        "CC0".into()
    } else if u.contains("by-nc") {
        "CC BY-NC".into()
    } else if u.contains("sampling+") {
        "Sampling+".into()
    } else if u.contains("/by/") {
        "CC BY".into()
    } else {
        url.to_string()
    }
}

/// True for https URLs on an allowed host: exact match or a real subdomain.
fn host_allowed(u: &reqwest::Url) -> bool {
    let host = u.host_str().unwrap_or_default();
    u.scheme() == "https"
        && ["myinstants.com", "freesound.org"].iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// Downloads a sound file (size-limited).
pub async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let u = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
    if !host_allowed(&u) {
        return Err("refusing to download from an unexpected address".into());
    }
    let mut resp = client.get(u).send().await.map_err(http_error)?.error_for_status().map_err(http_error)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(http_error)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return Err("file too large".into());
        }
    }
    Ok(bytes)
}

pub fn extension_of(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    (ext.len() <= 4 && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_allowlist_is_exact_or_subdomain() {
        let ok = |u: &str| host_allowed(&reqwest::Url::parse(u).unwrap());
        assert!(ok("https://www.myinstants.com/media/a.mp3"));
        assert!(ok("https://cdn.freesound.org/previews/1.mp3"));
        assert!(ok("https://freesound.org/x"));
        assert!(!ok("https://evil-freesound.attacker.com/x"));
        assert!(!ok("https://freesound.org.evil.com/x"));
        assert!(!ok("https://notmyinstants.com/x"));
        assert!(!ok("http://freesound.org/x"));
    }

    #[test]
    fn parses_myinstants_markup() {
        let html = r#"<div class="instants result-page">
<div class="instant">
<div class="circle small-button-background" style="background-color:#ffff33;"></div>
<button class="small-button" onclick="play('/media/sounds/movie_1.mp3', 'loader-23010', 'bruh')" title="Play BRUH sound" type="button"></button>
<a href="/en/instant/bruh/" class="instant-link link-secondary">BRUH</a>
</div>
<div class="instant">
<button class="small-button" onclick="play('/media/sounds/x.mp3', 'loader-1', 'x')" type="button"></button>
<a href="/en/instant/tom-amp-jerry-1/" class="instant-link link-secondary">Tom &amp; Jerry &#39;scream&#39;</a>
</div>"#;
        let items = parse_myinstants(html);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "BRUH");
        assert_eq!(items[0].audio_url, "https://www.myinstants.com/media/sounds/movie_1.mp3");
        assert_eq!(items[0].id, "bruh");
        assert_eq!(items[1].title, "Tom & Jerry 'scream'");
        assert_eq!(items[1].page_url.as_deref(), Some("https://www.myinstants.com/en/instant/tom-amp-jerry-1/"));
    }

    #[test]
    fn extensions() {
        assert_eq!(extension_of("https://a/b/c.mp3?x=1").as_deref(), Some("mp3"));
        assert_eq!(extension_of("https://a/b/c").as_deref(), None);
    }
}
