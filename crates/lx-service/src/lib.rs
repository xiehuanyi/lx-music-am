//! One `call(cmd, args)` entry point used by both the Tauri app and the dev bridge.

mod audiocache;
mod store;
mod userapi;

use audiocache::AudioCache;
use lx_core::{anyhow, bail, MusicInfo, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use audiocache::AudioBody;
pub use store::Store;
pub use userapi::UserApis;

pub const SOURCES: [&str; 5] = ["kw", "kg", "tx", "wy", "mg"];
/// Per quality on the preferred source (unchanged from the single-source days;
/// some scripts take ~15 s to answer for QQ).
const PRIMARY_TIMEOUT: Duration = Duration::from_secs(30);
/// For each other source, all qualities and the link check together.
const FALLBACK_BUDGET: Duration = Duration::from_secs(20);

struct Pick {
    url: String,
    quality: String,
    /// The link answered with audio bytes (or was not checked).
    checked: bool,
}

pub struct Service {
    pub data_dir: PathBuf,
    pub store: Store,
    pub userapis: UserApis,
    audio: Arc<AudioCache>,
    /// Loopback HTTP port for `<audio>` on WKWebView (custom schemes are MEDIA_ERR_SRC_NOT_SUPPORTED).
    audio_port: Mutex<Option<u16>>,
    lyric_cache: Mutex<HashMap<String, lx_core::LyricInfo>>,
}

/// Awaits the same async function on whichever platform crate `$src` names.
macro_rules! on_source {
    ($src:expr, $f:ident ( $($arg:expr),* )) => {
        match $src {
            "kw" => lx_kw::$f($($arg),*).await,
            "kg" => lx_kg::$f($($arg),*).await,
            "tx" => lx_tx::$f($($arg),*).await,
            "wy" => lx_wy::$f($($arg),*).await,
            "mg" => lx_mg::$f($($arg),*).await,
            other => bail!("unknown source: {other}"),
        }
    };
}

/// Same for the plain (non-async) functions.
macro_rules! on_source_sync {
    ($src:expr, $f:ident ( $($arg:expr),* )) => {
        match $src {
            "kw" => lx_kw::$f($($arg),*),
            "kg" => lx_kg::$f($($arg),*),
            "tx" => lx_tx::$f($($arg),*),
            "wy" => lx_wy::$f($($arg),*),
            "mg" => lx_mg::$f($($arg),*),
            other => bail!("unknown source: {other}"),
        }
    };
}

fn arg<T: for<'de> Deserialize<'de>>(args: &Value, key: &str) -> Result<T> {
    let v = args.get(key).cloned().unwrap_or(Value::Null);
    serde_json::from_value(v).map_err(|e| anyhow!("argument `{key}`: {e}"))
}

fn arg_or<T: for<'de> Deserialize<'de>>(args: &Value, key: &str, default: T) -> T {
    args.get(key).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or(default)
}

fn to_json<T: serde::Serialize>(v: T) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}

impl Service {
    pub fn new(data_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&data_dir)?;
        Ok(Self {
            store: Store::new(data_dir.join("store"))?,
            userapis: UserApis::new(data_dir.join("userapi"))?,
            audio: Arc::new(AudioCache::new(data_dir.join("cache").join("audio"))?),
            audio_port: Mutex::new(None),
            data_dir,
            lyric_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Starts the preferred custom source, then warms the rest as a fallback pool.
    pub async fn restore(&self) {
        self.userapis.restore().await;
    }

    /// Serve cached audio on `127.0.0.1:<ephemeral>` so WKWebView's AVPlayer can play it.
    pub fn start_audio_loopback(self: &Arc<Self>) -> Result<u16> {
        if let Some(p) = *self.audio_port.lock().unwrap() {
            return Ok(p);
        }
        let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow!("audio http bind: {e}"))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|a| a.port())
            .ok_or_else(|| anyhow!("audio http: expected a TCP address"))?;
        *self.audio_port.lock().unwrap() = Some(port);
        let svc = Arc::clone(self);
        std::thread::Builder::new()
            .name("lx-audio-http".into())
            .spawn(move || audio_loopback_thread(svc, server))
            .map_err(|e| anyhow!("audio http thread: {e}"))?;
        Ok(port)
    }

    pub async fn call(&self, cmd: &str, args: Value) -> Result<Value> {
        let src = || arg::<String>(&args, "source");
        match cmd {
            "sources" => Ok(json!(SOURCES)),
            "search" => {
                let s = src()?;
                let kw: String = arg(&args, "keyword")?;
                let page = arg_or(&args, "page", 1u32).max(1);
                let limit = arg_or(&args, "limit", 30u32).clamp(1, 100);
                to_json(on_source!(s.as_str(), search(&kw, page, limit))?)
            }
            "tipSearch" => {
                let s = src()?;
                let kw: String = arg(&args, "keyword")?;
                to_json(on_source!(s.as_str(), tip_search(&kw))?)
            }
            "hotSearch" => {
                let s = src()?;
                to_json(on_source!(s.as_str(), hot_search())?)
            }
            "lyric" => {
                let info: MusicInfo = arg(&args, "info")?;
                if let Some(l) = self.lyric_cache.lock().unwrap().get(&info.id) {
                    return to_json(l);
                }
                let l = on_source!(info.source.as_str(), lyric(&info))?;
                let mut c = self.lyric_cache.lock().unwrap();
                if c.len() > 300 {
                    c.clear();
                }
                c.insert(info.id.clone(), l.clone());
                to_json(l)
            }
            "pic" => {
                let info: MusicInfo = arg(&args, "info")?;
                to_json(on_source!(info.source.as_str(), pic(&info))?)
            }
            "resizePic" => {
                let s = src()?;
                let url: String = arg(&args, "url")?;
                let px = arg_or(&args, "px", 600u32);
                Ok(json!(on_source_sync!(s.as_str(), resize_pic(&url, px))))
            }
            "leaderboards" => {
                let s = src()?;
                to_json(on_source!(s.as_str(), leaderboards())?)
            }
            "leaderboardList" => {
                let s = src()?;
                let bangid: String = arg(&args, "bangid")?;
                let page = arg_or(&args, "page", 1u32).max(1);
                to_json(on_source!(s.as_str(), leaderboard_list(&bangid, page))?)
            }
            "songlistSorts" => {
                let s = src()?;
                to_json(on_source_sync!(s.as_str(), songlist_sorts()))
            }
            "songlistTags" => {
                let s = src()?;
                to_json(on_source!(s.as_str(), songlist_tags())?)
            }
            "songlistList" => {
                let s = src()?;
                let sort: String = arg_or(&args, "sortId", String::new());
                let tag: String = arg_or(&args, "tagId", String::new());
                let page = arg_or(&args, "page", 1u32).max(1);
                to_json(on_source!(s.as_str(), songlist_list(&sort, &tag, page))?)
            }
            "songlistDetail" => {
                let s = src()?;
                let id: String = arg(&args, "id")?;
                let page = arg_or(&args, "page", 1u32).max(1);
                to_json(on_source!(s.as_str(), songlist_detail(&id, page))?)
            }
            "musicUrl" => {
                let info: MusicInfo = arg(&args, "info")?;
                let quality: String = arg_or(&args, "quality", "320k".to_string());
                self.music_url(&info, &quality).await
            }
            "userApiList" => to_json(self.userapis.list()),
            "userApiStatus" => to_json(self.userapis.status()),
            "userApiImport" => {
                let script: String = arg(&args, "script")?;
                to_json(self.userapis.import(&script).await?)
            }
            "userApiImportUrl" => {
                let url: String = arg(&args, "url")?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    bail!("只支持 http(s) 链接");
                }
                let script = lx_core::http::get_text(&url, &[]).await?;
                to_json(self.userapis.import(&script).await?)
            }
            "userApiRemove" => {
                let id: String = arg(&args, "id")?;
                self.userapis.remove(&id).await?;
                to_json(self.userapis.list())
            }
            "userApiActivate" => {
                let id: Option<String> = arg_or(&args, "id", None);
                self.userapis.activate(id.as_deref()).await;
                to_json(self.userapis.status())
            }
            "audioCached" => {
                let song_id: String = arg(&args, "songId")?;
                let quality: String = arg_or(&args, "quality", "320k".to_string());
                match self.audio.lookup(&song_id, &quality) {
                    Some(h) => to_json(h),
                    None => Ok(Value::Null),
                }
            }
            "audioCacheSave" => {
                let song_id: String = arg(&args, "songId")?;
                let quality: String = arg_or(&args, "quality", "320k".to_string());
                let url: String = arg(&args, "url")?;
                let via: Option<String> = arg_or(&args, "via", None);
                self.audio.save(&song_id, &quality, &url, via).await?;
                match self.audio.lookup(&song_id, &quality) {
                    Some(h) => to_json(h),
                    None => Ok(Value::Null),
                }
            }
            "audioCacheDrop" => {
                let key: String = arg(&args, "key")?;
                self.audio.drop_key(&key);
                Ok(Value::Bool(true))
            }
            "audioCacheInfo" => {
                let (bytes, count) = self.audio.info();
                Ok(json!({ "bytes": bytes, "count": count, "label": lx_core::util::size_format(bytes) }))
            }
            "audioCacheClear" => {
                self.audio.clear();
                Ok(Value::Bool(true))
            }
            "audioLocalBase" => match *self.audio_port.lock().unwrap() {
                Some(p) => Ok(Value::String(format!("http://127.0.0.1:{p}"))),
                None => Ok(Value::Null),
            },
            "storeGet" => {
                let key: String = arg(&args, "key")?;
                self.store.get(&key)
            }
            "storeSet" => {
                let key: String = arg(&args, "key")?;
                let value = args.get("value").cloned().unwrap_or(Value::Null);
                self.store.set(&key, &value)?;
                Ok(Value::Bool(true))
            }
            other => bail!("unknown command: {other}"),
        }
    }

    /// Asks the preferred custom source first (as before: up to two qualities,
    /// 30 s each), then all other loaded sources at once; the first good link wins.
    ///
    /// When there is another source to turn to, a link is checked with a 16-byte
    /// ranged GET, so a script that hands back a dead link (HTTP error, an HTML
    /// page, a relay that never answers) is skipped. Only the preferred source's
    /// link is used unchecked, as a last resort: that is what playback did before
    /// there were fallbacks, and `<audio>` may play what the check could not.
    /// The audio streams straight into `<audio>`; a copy goes into the cache in
    /// the background, so nothing waits on a full download.
    async fn music_url(&self, info: &MusicInfo, want: &str) -> Result<Value> {
        let ids = self.userapis.ranked_ids(&info.source);
        let Some((first, rest)) = ids.split_first() else {
            if self.userapis.loaded() == 0 {
                bail!("还没有可用的自定义源。到「设置 → 自定义源」导入一个洛雪音乐自定义源脚本后再播放。");
            }
            bail!("已导入的自定义源都不支持这个平台");
        };
        let check = !rest.is_empty();
        let (spare, primary_err) = match self.pick_from(first, info, want, PRIMARY_TIMEOUT, check).await {
            Ok(p) if p.checked => return Ok(self.picked(first, info, p)),
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };

        let mut racing: futures::stream::FuturesUnordered<_> = rest
            .iter()
            .map(|id| async move {
                let r = tokio::time::timeout(FALLBACK_BUDGET, self.pick_from(id, info, want, FALLBACK_BUDGET, true))
                    .await
                    .unwrap_or_else(|_| Err(anyhow!("自定义源请求超时")));
                (id, r)
            })
            .collect();
        let mut failed = 0;
        while let Some((id, r)) = futures::StreamExt::next(&mut racing).await {
            match r {
                Ok(p) if p.checked => {
                    self.userapis.note(&format!("首选源没拿到可用链接，已改用「{}」", self.userapis.name_of(id)));
                    return Ok(self.picked(id, info, p));
                }
                Ok(_) | Err(_) => failed += 1,
            }
        }
        if let Some(p) = spare {
            return Ok(self.picked(first, info, p));
        }
        let e = primary_err.unwrap_or_else(|| anyhow!("所有自定义源都没拿到播放链接"));
        if failed > 0 {
            bail!("{e}（另外 {failed} 个自定义源也没拿到）");
        }
        Err(e)
    }

    /// Asks one source, walking down at most two qualities.
    async fn pick_from(&self, id: &str, info: &MusicInfo, want: &str, timeout: Duration, check: bool) -> Result<Pick> {
        let rt = self.userapis.runtime_of(id).ok_or_else(|| anyhow!("自定义源未就绪"))?;
        let qs = userapi::qualities_for(&rt, info, want);
        if qs.is_empty() {
            self.userapis.record(id, false);
            bail!("自定义源「{}」没有这首歌可用的音质", rt.meta.name);
        }
        let mut last_err = None;
        let mut spare = None;
        for q in qs {
            match rt.music_url_timed(info, &q, timeout).await {
                Ok(url) => {
                    let checked = !check || audiocache::probe(&url).await.is_ok();
                    if checked {
                        self.userapis.record(id, true);
                        return Ok(Pick { url, quality: q, checked: true });
                    }
                    last_err = Some(anyhow!("自定义源「{}」给的链接打不开", rt.meta.name));
                    spare.get_or_insert(Pick { url, quality: q, checked: false });
                }
                Err(e) => {
                    let hung = e.to_string().contains("超时");
                    last_err = Some(e);
                    // A hung script will not answer a lower quality any faster.
                    if hung {
                        break;
                    }
                }
            }
        }
        self.userapis.record(id, false);
        match spare {
            Some(p) => Ok(p),
            None => Err(last_err.unwrap_or_else(|| anyhow!("自定义源「{}」没拿到播放链接", rt.meta.name))),
        }
    }

    /// The reply for the UI, and a background copy into the audio cache.
    fn picked(&self, id: &str, info: &MusicInfo, p: Pick) -> Value {
        let via = self.userapis.name_of(id);
        let fallback = self.userapis.active_id().as_deref() != Some(id);
        let cache = Arc::clone(&self.audio);
        let (song, quality, url, name) = (info.id.clone(), p.quality.clone(), p.url.clone(), via.clone());
        tokio::spawn(async move {
            // Let the player get its first bytes before a second download competes.
            tokio::time::sleep(Duration::from_secs(8)).await;
            let _ = cache.save(&song, &quality, &url, Some(name)).await;
        });
        json!({ "url": p.url, "quality": p.quality, "via": via, "fallback": fallback })
    }

    /// Serves a cached audio file (Range requests supported so the player can seek).
    pub async fn audio_http(&self, key: &str, range: Option<&str>, head: bool) -> Result<AudioBody> {
        self.audio.serve(key, range, head).await
    }

    /// Rewrites a cover URL to about `px` when its platform's CDN can size it.
    pub fn sized_pic(source: &str, url: &str, px: u32) -> String {
        match source {
            "kw" => lx_kw::resize_pic(url, px),
            "kg" => lx_kg::resize_pic(url, px),
            "tx" => lx_tx::resize_pic(url, px),
            "wy" => lx_wy::resize_pic(url, px),
            "mg" => lx_mg::resize_pic(url, px),
            _ => url.to_string(),
        }
    }

    /// Fetches a cover through a small disk cache, optionally resized for its
    /// platform first. Returns (bytes, content type).
    pub async fn image_sized(&self, url: &str, source: Option<&str>, px: Option<u32>) -> Result<(Vec<u8>, String)> {
        let url = match (source, px) {
            (Some(s), Some(px)) => Self::sized_pic(s, url, px),
            _ => url.to_string(),
        };
        self.image(&url).await
    }

    /// Fetches a cover through a small disk cache. Returns (bytes, content type).
    pub async fn image(&self, url: &str) -> Result<(Vec<u8>, String)> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            bail!("bad image url");
        }
        let dir = self.data_dir.join("cache").join("img");
        let path = dir.join(lx_core::util::md5_hex(url));
        let bytes = match tokio::fs::read(&path).await {
            Ok(b) if !b.is_empty() => b,
            _ => {
                let b = lx_core::http::get_bytes(url, &[]).await?;
                tokio::fs::create_dir_all(&dir).await.ok();
                tokio::fs::write(&path, &b).await.ok();
                b
            }
        };
        let ct = sniff_image(&bytes).to_string();
        Ok((bytes, ct))
    }
}

fn audio_loopback_thread(svc: Arc<Service>, server: tiny_http::Server) {
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return,
    };
    let handle = rt.handle().clone();
    for req in server.incoming_requests() {
        let svc = svc.clone();
        let handle = handle.clone();
        std::thread::spawn(move || {
            let url = req.url().to_string();
            let mut resp = if *req.method() == tiny_http::Method::Options {
                tiny_http::Response::from_data(Vec::new()).with_status_code(204)
            } else if let Some(q) = url.strip_prefix("/audio?") {
                let key = q
                    .split('&')
                    .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == "k").map(|(_, v)| v.to_string()))
                    .and_then(|v| lx_core::urlencoding::decode(&v).ok().map(|s| s.into_owned()))
                    .unwrap_or_default();
                let range = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
                let head = *req.method() == tiny_http::Method::Head;
                match handle.block_on(svc.audio_http(&key, range.as_deref(), head)) {
                    Ok(body) => {
                        let cl = if head { body.end.saturating_sub(body.start).saturating_add(1) } else { body.bytes.len() as u64 };
                        let mut r = tiny_http::Response::from_data(body.bytes)
                            .with_status_code(body.status)
                            .with_header(tiny_http::Header::from_bytes("Content-Type", body.mime.as_bytes()).unwrap())
                            .with_header(tiny_http::Header::from_bytes("Accept-Ranges", "bytes").unwrap())
                            .with_header(tiny_http::Header::from_bytes("Content-Length", cl.to_string().as_bytes()).unwrap());
                        if body.status == 206 {
                            let cr = format!("bytes {}-{}/{}", body.start, body.end, body.total);
                            r = r.with_header(tiny_http::Header::from_bytes("Content-Range", cr.as_bytes()).unwrap());
                        }
                        r
                    }
                    Err(_) => tiny_http::Response::from_string("not cached").with_status_code(404),
                }
            } else {
                tiny_http::Response::from_string("not found").with_status_code(404)
            };
            for (k, v) in [
                ("Access-Control-Allow-Origin", "*"),
                ("Access-Control-Allow-Headers", "range, content-type"),
                ("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS"),
                ("Access-Control-Expose-Headers", "content-type, content-length, content-range, accept-ranges"),
            ] {
                if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                    resp.add_header(h);
                }
            }
            let _ = req.respond(resp);
        });
    }
}

fn sniff_image(b: &[u8]) -> &'static str {
    match b {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}
