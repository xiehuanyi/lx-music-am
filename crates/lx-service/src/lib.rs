//! One `call(cmd, args)` entry point used by both the Tauri app and the dev bridge.

mod audiocache;
mod bili;
mod download;
mod local;
mod lxbackup;
mod store;
mod text;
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

pub(crate) struct Pick {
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
    local: local::LocalLib,
    bili: bili::BiliDl,
    downloads: download::Downloads,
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
        let store = Store::new(data_dir.join("store"))?;
        Ok(Self {
            local: local::LocalLib::new(&store),
            bili: bili::BiliDl::new(),
            downloads: download::Downloads::new(),
            store,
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

    pub async fn call(self: &Arc<Self>, cmd: &str, args: Value) -> Result<Value> {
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
                to_json(self.lyric(&info).await?)
            }
            "pic" => {
                let info: MusicInfo = arg(&args, "info")?;
                if info.source == "local" {
                    return Ok(info.meta.pic_url.map(Value::String).unwrap_or(Value::Null));
                }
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
                self.music_url(&info, &quality, arg_or(&args, "suspect", false)).await
            }
            "similarSongs" => {
                let info: MusicInfo = arg(&args, "info")?;
                to_json(self.similar(&info).await?)
            }
            "newSongs" => to_json(lx_tx::new_songs(arg_or(&args, "region", 5u32)).await?),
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
                let others: Vec<String> = arg_or(&args, "others", Vec::new());
                match self.audio.lookup_any(&song_id, &others, &quality) {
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
            "localDirs" => to_json(self.local.dirs()),
            "localAddDir" => {
                let dir: String = arg(&args, "dir")?;
                to_json(self.local.add_dir(&self.store, &dir)?)
            }
            "localRemoveDir" => {
                let dir: String = arg(&args, "dir")?;
                to_json(self.local.remove_dir(&self.store, &dir)?)
            }
            // Reading tags of thousands of files blocks; keep it off the async workers.
            "localScan" => {
                let dirs = self.local.dir_paths();
                to_json(tokio::task::spawn_blocking(move || local::scan(&dirs)).await?)
            }
            "localSong" => {
                let path: String = arg(&args, "path")?;
                to_json(local::song_from(&self.local.allowed(&path)?))
            }
            "localEditTags" => {
                let p = self.local.allowed(&arg::<String>(&args, "path")?)?;
                let name: String = arg_or(&args, "name", String::new());
                let singer: String = arg_or(&args, "singer", String::new());
                let album: String = arg_or(&args, "album", String::new());
                if name.trim().is_empty() {
                    bail!("歌名不能为空");
                }
                let song = tokio::task::spawn_blocking(move || -> Result<MusicInfo> {
                    local::write_tags(&p, &name, &singer, &album)?;
                    Ok(local::song_from(&p))
                })
                .await??;
                to_json(song)
            }
            "localSrc" => {
                let path: String = arg(&args, "path")?;
                Ok(Value::String(self.local.token_for(&path)?))
            }
            "biliFind" => {
                let text: String = arg(&args, "text")?;
                self.bili.find(&text).await
            }
            "biliSearch" => {
                let kw: String = arg(&args, "keyword")?;
                self.bili.search(&kw, arg_or(&args, "page", 1u32).max(1)).await
            }
            "biliVideo" => {
                let bvid: String = arg(&args, "bvid")?;
                self.bili.video(&bvid).await
            }
            "biliDownload" => {
                let bvid: String = arg(&args, "bvid")?;
                let pages: Vec<u32> = arg_or(&args, "pages", Vec::new());
                let dir = self.bili.dir(&self.store, &self.data_dir);
                std::fs::create_dir_all(&dir).map_err(|e| anyhow!("建不了下载文件夹 {}：{e}", dir.display()))?;
                // Downloads play from the local library, which only serves its own folders.
                self.local.add_dir(&self.store, &dir.to_string_lossy())?;
                to_json(self.bili.download(&bvid, &pages, dir).await?)
            }
            "biliTasks" => to_json(self.bili.tasks()),
            "biliClearTasks" => {
                self.bili.clear();
                to_json(self.bili.tasks())
            }
            "biliDir" => Ok(Value::String(self.bili.dir(&self.store, &self.data_dir).to_string_lossy().into_owned())),
            "biliSetDir" => {
                let dir: String = arg(&args, "dir")?;
                if !std::path::Path::new(&dir).is_dir() {
                    bail!("{dir} 不是文件夹");
                }
                self.bili.set_dir(&self.store, &dir)?;
                Ok(Value::String(dir))
            }
            "songDownload" => {
                let songs: Vec<download::Want> = arg(&args, "songs")?;
                let quality: String = arg_or(&args, "quality", "320k".to_string());
                let dir = self.downloads.dir(&self.store, &self.data_dir);
                std::fs::create_dir_all(&dir).map_err(|e| anyhow!("建不了下载文件夹 {}：{e}", dir.display()))?;
                // Downloads play from the local library, which only serves its own folders.
                self.local.add_dir(&self.store, &dir.to_string_lossy())?;
                self.downloads.start(self, songs, &quality, dir);
                to_json(self.downloads.tasks())
            }
            "songTasks" => to_json(self.downloads.tasks()),
            "songClearTasks" => {
                self.downloads.clear();
                to_json(self.downloads.tasks())
            }
            "songCancelQueued" => {
                self.downloads.cancel_queued();
                to_json(self.downloads.tasks())
            }
            "songDir" => Ok(Value::String(self.downloads.dir(&self.store, &self.data_dir).to_string_lossy().into_owned())),
            "songSetDir" => {
                let dir: String = arg(&args, "dir")?;
                if !std::path::Path::new(&dir).is_dir() {
                    bail!("{dir} 不是文件夹");
                }
                self.downloads.set_dir(&self.store, &dir)?;
                Ok(Value::String(dir))
            }
            "lxBackupRead" => {
                use base64::{engine::general_purpose::STANDARD, Engine};
                let file = STANDARD.decode(arg::<String>(&args, "data")?)?;
                to_json(tokio::task::spawn_blocking(move || lxbackup::parse(&file)).await??)
            }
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
    ///
    /// `suspect`: a link for this song just failed to play, so check the next one
    /// even when there is no other source.
    async fn music_url(&self, info: &MusicInfo, want: &str, suspect: bool) -> Result<Value> {
        let (id, p) = self.resolve(info, want, suspect).await?;
        Ok(self.picked(&id, info, p))
    }

    /// A link for `info` and the source it came from. When no source has a working
    /// one, scripts that have been running for a while are started afresh and
    /// asked once more: some hold a login or session that goes stale while the app
    /// sits idle, after which every song failed until the app was restarted.
    pub(crate) async fn resolve(&self, info: &MusicInfo, want: &str, suspect: bool) -> Result<(String, Pick)> {
        let first = self.resolve_once(info, want, suspect, PRIMARY_TIMEOUT).await;
        if first.as_ref().is_ok_and(|(_, p)| p.checked) || info.source == "local" {
            return first;
        }
        if !self.userapis.restart_stale(&info.source).await {
            return first;
        }
        match self.resolve_once(info, want, suspect, FALLBACK_BUDGET).await {
            Ok(r) => Ok(r),
            Err(e) => first.or(Err(e)),
        }
    }

    async fn resolve_once(&self, info: &MusicInfo, want: &str, suspect: bool, timeout: Duration) -> Result<(String, Pick)> {
        if info.source == "local" {
            bail!("本地歌曲不需要播放链接");
        }
        let ids = self.userapis.ranked_ids(&info.source);
        let Some((first, rest)) = ids.split_first() else {
            if self.userapis.loaded() == 0 {
                bail!("还没有可用的自定义源。到「设置 → 自定义源」导入一个洛雪音乐自定义源脚本后再播放。");
            }
            bail!("已导入的自定义源都不支持这个平台");
        };
        let check = suspect || !rest.is_empty();
        let (spare, primary_err) = match self.pick_from(first, info, want, timeout, check).await {
            Ok(p) if p.checked => return Ok((first.clone(), p)),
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
                    return Ok((id.clone(), p));
                }
                Ok(_) | Err(_) => failed += 1,
            }
        }
        if let Some(p) = spare {
            return Ok((first.clone(), p));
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

    /// Requests to the loopback server: `/audio?k=` (cache) and `/local?k=`
    /// (local music, by token). None for any other path.
    pub fn loopback(&self, url: &str, range: Option<&str>, head: bool) -> Option<Result<AudioBody>> {
        let (route, query) = url.split_once('?')?;
        let key = query
            .split('&')
            .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == "k").map(|(_, v)| v.to_string()))
            .and_then(|v| lx_core::urlencoding::decode(&v).ok().map(|s| s.into_owned()))
            .unwrap_or_default();
        Some(match route {
            "/audio" => self.audio.serve(&key, range, head),
            "/local" => match self.local.path_of(&key) {
                Some(p) => audiocache::serve_file(&p, local::mime_for(&p).into(), range, head),
                None => Err(anyhow!("unknown token")),
            },
            _ => return None,
        })
    }


    pub(crate) async fn lyric(&self, info: &MusicInfo) -> Result<lx_core::LyricInfo> {
        if info.source == "local" {
            return Ok(local::lyric(&self.local.allowed(&info.meta.song_id)?));
        }
        if let Some(l) = self.lyric_cache.lock().unwrap().get(&info.id) {
            return Ok(l.clone());
        }
        let l = on_source!(info.source.as_str(), lyric(info))?;
        let mut c = self.lyric_cache.lock().unwrap();
        if c.len() > 300 {
            c.clear();
        }
        c.insert(info.id.clone(), l.clone());
        Ok(l)
    }

    /// Songs like `info`, from QQ Music. A song from elsewhere is looked up there
    /// first; none if QQ does not have it.
    async fn similar(&self, info: &MusicInfo) -> Result<Vec<MusicInfo>> {
        if info.source == "tx" {
            return lx_tx::similar(info).await;
        }
        let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let name = norm(&info.name);
        let found = lx_tx::search(format!("{} {}", info.name, info.singer).trim(), 1, 5).await?;
        match found.list.iter().find(|s| norm(&s.name) == name) {
            Some(s) => lx_tx::similar(s).await,
            None => Ok(vec![]),
        }
    }

    /// The song's cover image, about 800 px wide.
    pub(crate) async fn cover_bytes(&self, info: &MusicInfo) -> Result<Option<Vec<u8>>> {
        let url = match info.meta.pic_url.clone().filter(|u| !u.is_empty()) {
            Some(u) => Some(u),
            None => on_source!(info.source.as_str(), pic(info))?,
        };
        match url {
            Some(u) => Ok(Some(self.image_sized(&u, Some(&info.source), Some(800)).await?.0)),
            None => Ok(None),
        }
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
        if let Some(path) = url.strip_prefix("localcover:") {
            let path = self.local.allowed(path)?;
            return tokio::task::spawn_blocking(move || local::cover(&path)).await?;
        }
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
    for req in server.incoming_requests() {
        let svc = svc.clone();
        // A thread each: a response lasts as long as the player takes to read it.
        std::thread::spawn(move || {
            // No CORS headers: `<audio>` needs none, and without them other pages
            // on this machine cannot read what this server returns.
            let resp = loopback_response(&svc, &req).unwrap_or_else(not_found);
            let _ = req.respond(resp);
        });
    }
}

pub type LoopbackResponse = tiny_http::Response<Box<dyn std::io::Read + Send>>;

fn not_found() -> LoopbackResponse {
    tiny_http::Response::from_string("not found").with_status_code(404).boxed()
}

/// The loopback server's answer to `req` (`/audio?k=`, `/local?k=`), or None for
/// another path. Shared by the app and the dev bridge.
pub fn loopback_response(svc: &Service, req: &tiny_http::Request) -> Option<LoopbackResponse> {
    let range = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
    let head = *req.method() == tiny_http::Method::Head;
    let body = match svc.loopback(req.url(), range.as_deref(), head)? {
        Ok(b) => b,
        Err(_) => return Some(not_found()),
    };
    let header = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).ok();
    let headers = [
        header("Content-Type", &body.mime),
        header("Accept-Ranges", "bytes"),
        (body.status == 206).then(|| header("Content-Range", &format!("bytes {}-{}/{}", body.start, body.end, body.total))).flatten(),
    ];
    let (status, len) = (body.status, body.content_length() as usize);
    // tiny_http switches to chunked above 32 KB, which drops Content-Length, and
    // without that WebKitGTK does not know how long the song is.
    Some(
        tiny_http::Response::new(status.into(), headers.into_iter().flatten().collect(), body.into_reader(), Some(len), None)
            .with_chunked_threshold(usize::MAX),
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    /// One second of silence as WAV.
    fn wav() -> Vec<u8> {
        let data = vec![0u8; 16_000];
        let mut b = b"RIFF".to_vec();
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]); // PCM, mono
        b.extend(8000u32.to_le_bytes());
        b.extend(16_000u32.to_le_bytes());
        b.extend([2, 0, 16, 0]); // block align, bits
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    /// Serves `/song` (WAV), `/cover` (JPEG magic bytes) and 404 for the rest.
    fn server() -> u16 {
        let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = s.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for r in s.incoming_requests() {
                let resp = match r.url() {
                    "/song" => tiny_http::Response::from_data(wav()),
                    "/cover" => tiny_http::Response::from_data([&[0xFF, 0xD8, 0xFF, 0xE0][..], &[0; 64]].concat()),
                    _ => tiny_http::Response::from_data(b"gone".to_vec()).with_status_code(404),
                };
                let _ = r.respond(resp);
            }
        });
        port
    }

    /// A service whose only source runs `body` per request (`n` counts them, `kw`
    /// and `tx` songs only).
    async fn service(tag: &str, body: &str, stale_after: Duration) -> Arc<Service> {
        let dir = std::env::temp_dir().join(format!("lx-svc-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut svc = Service::new(dir).unwrap();
        svc.userapis.stale_after = stale_after;
        let script = format!(
            "/**\n * @name t\n */\nconst {{ EVENT_NAMES, on, send }} = globalThis.lx\nlet n = 0\n\
             on(EVENT_NAMES.request, async ({{ info }}) => {{ n++; const id = info.musicInfo.songmid; {body} }})\n\
             const s = {{ type: 'music', actions: ['musicUrl'], qualitys: ['320k'] }}\n\
             send(EVENT_NAMES.inited, {{ sources: {{ kw: s, tx: s }} }})"
        );
        let info = svc.userapis.import(&script).await.unwrap();
        svc.userapis.activate(Some(&info.id)).await;
        Arc::new(svc)
    }

    fn song(source: &str, id: &str) -> MusicInfo {
        let mut m = MusicInfo::online(source, id, "歌", "歌手");
        m.push_quality("320k", None, None);
        m
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn restarts_a_script_whose_session_expired() {
        let url = format!("http://127.0.0.1:{}/song", server());
        // Works once per start, like a login that runs out.
        let body = format!("if (n > 1) throw new Error('session expired'); return '{url}'");
        let svc = service("stale", &body, Duration::ZERO).await;
        for _ in 0..3 {
            assert_eq!(svc.resolve(&song("kw", "1"), "320k", false).await.unwrap().1.url, url);
        }
        // Not while it is freshly started: the song itself is the problem then.
        let svc = service("fresh", &body, Duration::from_secs(3600)).await;
        assert!(svc.resolve(&song("kw", "1"), "320k", false).await.is_ok());
        assert!(svc.resolve(&song("kw", "1"), "320k", false).await.is_err());
        let _ = std::fs::remove_dir_all(&svc.data_dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_dead_link_restarts_the_script_only_when_suspect() {
        let port = server();
        let body = format!("return 'http://127.0.0.1:{port}/' + (n > 1 ? 'gone' : 'song')");
        let svc = service("dead", &body, Duration::ZERO).await;
        let get = |suspect| svc.resolve_owned(song("kw", "1"), suspect);
        assert!(get(false).await.ends_with("/song"));
        // A single source's link goes out unchecked, as fast as possible...
        assert!(get(false).await.ends_with("/gone"));
        // ...but after it failed to play, the next one is checked.
        assert!(get(true).await.ends_with("/song"));
        let _ = std::fs::remove_dir_all(&svc.data_dir);
    }

    impl Service {
        async fn resolve_owned(&self, info: MusicInfo, suspect: bool) -> String {
            self.resolve(&info, "320k", suspect).await.unwrap().1.url
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_a_song_from_another_copy_and_tags_it() {
        let port = server();
        // The kw copy has no link; the tx copy does.
        let body = format!("if (id === 'bad') throw new Error('no link'); return 'http://127.0.0.1:{port}/song'");
        let svc = service("dl", &body, Duration::from_secs(3600)).await;
        let dir = svc.data_dir.join("out");
        std::fs::create_dir_all(&dir).unwrap();
        svc.call("songSetDir", json!({ "dir": dir })).await.unwrap();
        let mut bad = song("kw", "bad");
        bad.meta.pic_url = Some(format!("http://127.0.0.1:{port}/cover"));
        bad.meta.album_name = "专辑".into();
        svc.lyric_cache.lock().unwrap().insert(bad.id.clone(), lx_core::LyricInfo { lyric: "[00:01.00]词".into(), ..Default::default() });
        let mut want = serde_json::to_value(&bad).unwrap();
        want["alts"] = json!([song("tx", "good")]);

        let run = |want: Value| {
            let svc = svc.clone();
            async move {
                svc.call("songDownload", json!({ "songs": [want], "quality": "320k" })).await.unwrap();
                for _ in 0..200 {
                    let t = svc.downloads.tasks().pop().unwrap();
                    if matches!(t.state, "done" | "error") {
                        return t;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                panic!("timed out");
            }
        };
        let t = run(want.clone()).await;
        assert_eq!((t.state, t.error.as_deref(), t.tag_error.as_deref(), t.existed), ("done", None, None, false));
        let path = PathBuf::from(t.path.unwrap());
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "歌手 - 歌.wav");
        let s = local::song_from(&path);
        assert_eq!((s.name.as_str(), s.singer.as_str(), s.meta.album_name.as_str()), ("歌", "歌手", "专辑"));
        assert!(s.meta.pic_url.is_some(), "cover embedded");
        assert_eq!(local::lyric(&path).lyric, "[00:01.00]词");
        // It plays from the local library, and nothing else was left behind.
        assert!(svc.local.allowed(&path.to_string_lossy()).is_ok());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // Again: the file is already there. Without another copy: an error.
        assert!(run(want).await.existed);
        std::fs::remove_file(&path).unwrap();
        let t = run(serde_json::to_value(&bad).unwrap()).await;
        assert!(t.state == "error" && t.error.unwrap().contains("no link"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&svc.data_dir);
    }
}
