//! Local cache of played audio so a second listen does not hit the network.

use lx_core::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;

const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FILE: u64 = 300 * 1024 * 1024;
const MIN_FILE: u64 = 8 * 1024;
const QUALITY_ORDER: [&str; 4] = ["flac24bit", "flac", "320k", "128k"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub song_id: String,
    pub quality: String,
    pub mime: String,
    pub size: u64,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// The song (or other-platform copy) the file was cached under.
    pub song_id: String,
    pub key: String,
    pub path: String,
    pub quality: String,
    pub mime: String,
    pub via: Option<String>,
}

/// The answer to a (Range) request: bytes `start..=end` of a file of `total`.
pub struct AudioBody {
    pub status: u16,
    pub mime: String,
    pub total: u64,
    pub start: u64,
    pub end: u64,
    /// Open at `start`; None for a HEAD request.
    file: Option<std::fs::File>,
}

impl AudioBody {
    /// Content-Length (also for HEAD, which sends no bytes).
    pub fn content_length(&self) -> u64 {
        self.end - self.start + 1
    }

    /// The bytes, read from disk as the player takes them.
    pub fn into_reader(self) -> Box<dyn Read + Send> {
        let n = self.content_length();
        match self.file {
            Some(f) => Box::new(f.take(n)),
            None => Box::new(std::io::empty()),
        }
    }
}

pub struct AudioCache {
    dir: PathBuf,
    index: Mutex<HashMap<String, Entry>>,
    inflight: Mutex<HashSet<String>>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cache_key(song_id: &str, quality: &str) -> String {
    lx_core::util::md5_hex(format!("{song_id}|{quality}"))
}

pub fn sniff_audio(b: &[u8]) -> &'static str {
    if b.len() >= 3 && &b[..3] == b"ID3" {
        return "audio/mpeg";
    }
    if b.len() >= 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0 {
        return "audio/mpeg";
    }
    if b.len() >= 4 && &b[..4] == b"fLaC" {
        return "audio/flac";
    }
    if b.len() >= 4 && &b[..4] == b"OggS" {
        return "audio/ogg";
    }
    if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        return "audio/wav";
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        return "audio/mp4";
    }
    "application/octet-stream"
}

pub fn parse_range(h: &str, len: u64) -> Option<(u64, u64)> {
    let h = h.trim().strip_prefix("bytes=")?;
    let (a, b) = h.split_once('-')?;
    if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 || len == 0 {
            return None;
        }
        let start = len.saturating_sub(n);
        return Some((start, len - 1));
    }
    let start: u64 = a.parse().ok()?;
    let end = if b.is_empty() { len.saturating_sub(1) } else { b.parse::<u64>().ok()?.min(len.saturating_sub(1)) };
    if start > end || start >= len {
        return None;
    }
    Some((start, end))
}

fn referer_for(url: &str) -> String {
    let parsed = lx_core::reqwest::Url::parse(url).ok();
    let host = parsed.as_ref().and_then(|u| u.host_str()).unwrap_or("");
    if host.contains("qq.com") {
        return "https://y.qq.com/".into();
    }
    if host.contains("163.com") || host.contains("126.net") {
        return "https://music.163.com/".into();
    }
    if host.contains("kuwo") {
        return "https://www.kuwo.cn/".into();
    }
    if host.contains("kugou") {
        return "https://www.kugou.com/".into();
    }
    if host.contains("migu") {
        return "https://music.migu.cn/".into();
    }
    parsed.map(|u| format!("{}://{}/", u.scheme(), u.host_str().unwrap_or(""))).unwrap_or_default()
}

pub fn cacheable_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    (u.starts_with("http://") || u.starts_with("https://"))
        && !u.contains(".m3u8")
        && !u.contains("m3u8?")
        && !u.contains(".mpd")
        && !u.contains("application/vnd.apple.mpegurl")
}

fn pick_key(want: &str, have: &[(String, String)]) -> Option<String> {
    if let Some((_, k)) = have.iter().find(|(q, _)| q == want) {
        return Some(k.clone());
    }
    let rank = |q: &str| QUALITY_ORDER.iter().position(|x| *x == q).unwrap_or(99) as i32;
    let w = rank(want);
    have.iter()
        .min_by_key(|(q, _)| {
            let r = rank(q);
            ((r - w).unsigned_abs(), r)
        })
        .map(|(_, k)| k.clone())
}

/// Fetches the first 16 bytes of a link. Ok only if audio-looking bytes arrive
/// within 8 s: an HTTP error, an HTML/JSON error page, or a server that accepts
/// the connection and never answers (some scripts' PHP relays) all fail.
/// Streams (m3u8/mpd) cannot be judged by their first bytes and pass.
pub async fn probe(url: &str) -> Result<()> {
    if !cacheable_url(url) {
        return Ok(());
    }
    let fetch = async {
        let mut resp = lx_core::http::client().get(url).header("Accept", "*/*").header("Range", "bytes=0-15").send().await?;
        if !resp.status().is_success() {
            bail!("HTTP {}", resp.status());
        }
        let first = resp.chunk().await?.unwrap_or_default();
        match first.first() {
            None => bail!("empty response"),
            Some(b'<' | b'{' | b'[') => bail!("not audio"),
            Some(_) => Ok(()),
        }
    };
    tokio::time::timeout(Duration::from_secs(8), fetch).await.map_err(|_| anyhow!("no answer in 8 s"))?
}

impl AudioCache {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let index: HashMap<String, Entry> =
            std::fs::read(dir.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(Self { dir, index: Mutex::new(index), inflight: Mutex::new(HashSet::new()) })
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(key)
    }

    fn save_index(&self, map: &HashMap<String, Entry>) {
        let tmp = self.dir.join(".index.json.tmp");
        if let Ok(buf) = serde_json::to_vec(map) {
            if std::fs::write(&tmp, buf).is_ok() {
                let _ = std::fs::rename(tmp, self.dir.join("index.json"));
            }
        }
    }

    pub fn lookup(&self, song_id: &str, want: &str) -> Option<Hit> {
        let mut map = self.index.lock().unwrap();
        let have: Vec<(String, String)> = map
            .iter()
            .filter(|(_, e)| e.song_id == song_id)
            .filter(|(k, _)| self.path(k).is_file())
            .map(|(k, e)| (e.quality.clone(), k.clone()))
            .collect();
        let key = pick_key(want, &have)?;
        let path = self.path(&key);
        if !file_is_audio(&path) {
            map.remove(&key);
            let _ = std::fs::remove_file(&path);
            self.save_index(&map);
            return None;
        }
        let hit = {
            let e = map.get_mut(&key)?;
            e.at = now_secs();
            Hit {
                song_id: song_id.to_string(),
                key: key.clone(),
                path: path.to_string_lossy().into_owned(),
                quality: e.quality.clone(),
                mime: e.mime.clone(),
                via: e.via.clone(),
            }
        };
        self.save_index(&map);
        Some(hit)
    }

    /// Like `lookup`, then each of `others` in turn: a song that last played from
    /// another platform's copy is cached under that copy's id.
    pub fn lookup_any(&self, song_id: &str, others: &[String], want: &str) -> Option<Hit> {
        std::iter::once(song_id).chain(others.iter().map(String::as_str)).find_map(|id| self.lookup(id, want))
    }

    pub fn info(&self) -> (u64, u32) {
        let map = self.index.lock().unwrap();
        let bytes: u64 = map.values().map(|e| e.size).sum();
        (bytes, map.len() as u32)
    }

    pub fn drop_key(&self, key: &str) {
        let mut map = self.index.lock().unwrap();
        map.remove(key);
        let _ = std::fs::remove_file(self.path(key));
        self.save_index(&map);
    }

    pub fn clear(&self) {
        self.index.lock().unwrap().clear();
        self.inflight.lock().unwrap().clear();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let _ = std::fs::create_dir_all(&self.dir);
    }

    fn evict(&self, map: &mut HashMap<String, Entry>, extra: u64) {
        let mut total: u64 = map.values().map(|e| e.size).sum::<u64>().saturating_add(extra);
        if total <= MAX_BYTES {
            return;
        }
        let mut order: Vec<(u64, String, u64)> = map.iter().map(|(k, e)| (e.at, k.clone(), e.size)).collect();
        order.sort_by_key(|x| x.0);
        for (_, k, size) in order {
            if total <= MAX_BYTES * 9 / 10 {
                break;
            }
            map.remove(&k);
            let _ = std::fs::remove_file(self.path(&k));
            total = total.saturating_sub(size);
        }
    }

    /// Downloads `url` into the cache. No-op if the song is already stored or the URL is a stream.
    pub async fn save(&self, song_id: &str, quality: &str, url: &str, via: Option<String>) -> Result<()> {
        if !cacheable_url(url) {
            return Ok(());
        }
        let key = cache_key(song_id, quality);
        let path = self.path(&key);
        if path.is_file() && self.index.lock().unwrap().contains_key(&key) {
            if file_is_audio(&path) {
                return Ok(());
            }
            self.drop_key(&key);
        }
        {
            let mut inf = self.inflight.lock().unwrap();
            if !inf.insert(key.clone()) {
                return Ok(());
            }
        }
        let result = self.download(&key, song_id, quality, url, via).await;
        self.inflight.lock().unwrap().remove(&key);
        result
    }

    async fn download(&self, key: &str, song_id: &str, quality: &str, url: &str, via: Option<String>) -> Result<()> {
        let tmp = self.path(key).with_extension("part");
        let (mime, total) = fetch(url, &tmp, |_, _| {}).await?;
        let dest = self.path(key);
        tokio::fs::rename(&tmp, &dest).await?;
        let entry = Entry { song_id: song_id.into(), quality: quality.into(), mime: mime.into(), size: total, at: now_secs(), via };
        let mut map = self.index.lock().unwrap();
        self.evict(&mut map, total);
        map.insert(key.to_string(), entry);
        self.save_index(&map);
        Ok(())
    }

    pub fn serve(&self, key: &str, range: Option<&str>, head: bool) -> Result<AudioBody> {
        let mime = {
            let mut map = self.index.lock().unwrap();
            let e = map.get_mut(key).ok_or_else(|| anyhow!("not cached"))?;
            e.at = now_secs();
            e.mime.clone()
        };
        serve_file(&self.path(key), mime, range, head)
    }
}

/// Streams `url` into `dest`, reporting (bytes so far, total). Fails, leaving no
/// file, unless what arrives is audio. Returns its type and size.
pub async fn fetch(url: &str, dest: &Path, progress: impl Fn(u64, Option<u64>)) -> Result<(&'static str, u64)> {
    let referer = referer_for(url);
    let origin = referer.trim_end_matches('/');
    let mut resp = lx_core::http::client()
        .get(url)
        .header("User-Agent", lx_core::http::UA_DESKTOP)
        .header("Accept", "*/*")
        .header("Referer", &referer)
        .header("Origin", origin)
        .timeout(Duration::from_secs(300))
        .send()
        .await?;
    if matches!(resp.status().as_u16(), 401 | 403) {
        resp = lx_core::http::client()
            .get(url)
            .header("User-Agent", lx_core::http::UA_DESKTOP)
            .header("Accept", "*/*")
            .timeout(Duration::from_secs(300))
            .send()
            .await?;
    }
    if !resp.status().is_success() {
        bail!("audio GET {} -> {}", url, resp.status());
    }
    let header_ct = resp.headers().get(lx_core::reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let expected = resp.content_length();
    if expected.is_some_and(|n| n > MAX_FILE) {
        bail!("audio too large");
    }
    // Stream to disk: a FLAC can be tens of MB, and this runs beside playback.
    let mut file = tokio::fs::File::create(dest).await?;
    let mut total: u64 = 0;
    let mut mime = "";
    let written: Result<()> = async {
        while let Some(chunk) = resp.chunk().await? {
            if total == 0 {
                if matches!(chunk.first(), Some(b'<' | b'{')) {
                    bail!("audio response is not audio");
                }
                mime = sniff_audio(&chunk);
                if mime == "application/octet-stream" {
                    if header_ct.starts_with("video/mp4") {
                        mime = "audio/mp4";
                    } else if header_ct.starts_with("audio/") {
                        mime = "audio/mpeg";
                    } else {
                        bail!("unrecognised audio");
                    }
                }
            }
            total += chunk.len() as u64;
            if total > MAX_FILE {
                bail!("audio too large");
            }
            file.write_all(&chunk).await?;
            progress(total, expected);
        }
        file.flush().await?;
        if total < MIN_FILE {
            bail!("audio too small");
        }
        Ok(())
    }
    .await;
    drop(file);
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(dest).await;
        return Err(e);
    }
    Ok((mime, total))
}

/// Answers a (Range) request for `path`, always with the whole range asked for:
/// WebKitGTK takes a 206 that stops short of it for the end of the stream, fires
/// `ended` after a seek and so skips the song.
pub fn serve_file(path: &Path, mime: String, range: Option<&str>, head: bool) -> Result<AudioBody> {
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata()?.len();
    if total == 0 {
        bail!("empty file");
    }
    // A Range header that cannot be met is ignored (RFC 9110, 14.2).
    let (status, (start, end)) = match range.and_then(|h| parse_range(h, total)) {
        Some(r) => (206, r),
        None => (200, (0, total - 1)),
    };
    file.seek(SeekFrom::Start(start))?;
    Ok(AudioBody { status, mime, total, start, end, file: (!head).then_some(file) })
}

fn file_is_audio(path: &Path) -> bool {
    let mut buf = [0u8; 16];
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let n = std::io::Read::read(&mut f, &mut buf).unwrap_or(0);
    n > 0 && sniff_audio(&buf[..n]) != "application/octet-stream"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs() {
        assert_eq!(sniff_audio(b"ID3\x04"), "audio/mpeg");
        assert_eq!(sniff_audio(&[0xFF, 0xFB, 0, 0]), "audio/mpeg");
        assert_eq!(sniff_audio(b"fLaC...."), "audio/flac");
        let mut m4a = vec![0u8; 12];
        m4a[4..8].copy_from_slice(b"ftyp");
        assert_eq!(sniff_audio(&m4a), "audio/mp4");
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-10", 1000), Some((990, 999)));
        assert_eq!(parse_range("bytes=5-1", 1000), None);
    }

    #[test]
    fn a_range_is_answered_in_full() {
        let path = std::env::temp_dir().join(format!("lx-serve-{}", std::process::id()));
        // Longer than the 2 MB slices this used to be cut into.
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let get = |range, head| serve_file(&path, "audio/flac".into(), range, head).unwrap();
        let read = |b: AudioBody| {
            let mut v = Vec::new();
            b.into_reader().read_to_end(&mut v).unwrap();
            v
        };
        for (range, status, start, end) in [
            (Some("bytes=0-"), 206, 0, 4_999_999),
            (Some("bytes=1000000-"), 206, 1_000_000, 4_999_999),
            (Some("bytes=10-19"), 206, 10, 19),
            (Some("bytes=9000000-"), 200, 0, 4_999_999),
            (None, 200, 0, 4_999_999),
        ] {
            let b = get(range, false);
            assert_eq!((b.status, b.start, b.end, b.total), (status, start, end, 5_000_000), "{range:?}");
            assert_eq!(b.content_length(), end - start + 1);
            assert!(read(b) == data[start as usize..=end as usize], "{range:?}");
        }
        let h = get(Some("bytes=0-"), true);
        assert_eq!(h.content_length(), 5_000_000);
        assert!(read(h).is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn finds_a_copy_cached_under_another_platform() {
        let dir = std::env::temp_dir().join(format!("lx-audiocache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = AudioCache::new(dir.clone()).unwrap();
        let key = cache_key("kg_1", "320k");
        std::fs::write(cache.path(&key), b"ID3\x04 fake mp3").unwrap();
        let entry = Entry { song_id: "kg_1".into(), quality: "320k".into(), mime: "audio/mpeg".into(), size: 15, at: 0, via: None };
        cache.index.lock().unwrap().insert(key.clone(), entry);

        assert!(cache.lookup("tx_1", "320k").is_none());
        let hit = cache.lookup_any("tx_1", &["wy_1".into(), "kg_1".into()], "320k").unwrap();
        assert_eq!((hit.song_id.as_str(), hit.key.as_str()), ("kg_1", key.as_str()));
        assert!(cache.lookup_any("tx_1", &["wy_1".into()], "320k").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_exact_then_nearest() {
        let have = vec![("128k".into(), "a".into()), ("flac".into(), "b".into())];
        assert_eq!(pick_key("128k", &have).as_deref(), Some("a"));
        assert_eq!(pick_key("320k", &have).as_deref(), Some("b"));
    }
}
