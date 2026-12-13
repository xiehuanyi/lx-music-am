//! One `call(cmd, args)` entry point used by both the Tauri app and the dev bridge.

mod audiocache;
mod bili;
mod download;
mod local;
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
    pub(crate) url: String,
    pub(crate) quality: String,
    /// The link answered with audio bytes (or was not checked).
    checked: bool,
}

pub struct Service {
    pub data_dir: PathBuf,
    pub store: Store,
    pub userapis: UserApis,
    download: Arc<download::Manager>,
    audio: Arc<AudioCache>,
    local: local::LocalLib,
    bili: bili::BiliDl,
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

/// A plain platform search, used by the download fallback that only has a title.
async fn search_one(src: &str, name: &str, singer: &str) -> Result<lx_core::SearchResult> {
    let kw = format!("{name} {singer}");
    on_source!(src, search(&kw, 1u32, 10u32))
}

impl Service {
    pub fn new(data_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::new(data_dir.join("store"))?;
        Ok(Self {
            local: local::LocalLib::new(&store),
            bili: bili::BiliDl::new(),
            store,
            userapis: UserApis::new(data_dir.join("userapi"))?,
            download: Arc::new(download::Manager::new()),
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
                to_json(self.lyric_for(&info).await?)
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
            "songlistSearch" => {
                let s = src()?;
                let text: String = arg(&args, "text")?;
                let page = arg_or(&args, "page", 1u32).max(1);
                let limit = arg_or(&args, "limit", 20u32);
                to_json(on_source!(s.as_str(), songlist_search(&text, page, limit))?)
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
            // Move local files to the recycle bin instead of unlinking them.
            "localDelete" => {
                let paths: Vec<String> = arg(&args, "paths")?;
                let files = paths.iter().map(|p| self.local.allowed(p)).collect::<Result<Vec<_>>>()?;
                tokio::task::spawn_blocking(move || -> Result<()> {
                    for p in &files {
                        trash::delete(p).map_err(|e| anyhow!("删除失败：{e}"))?;
                    }
                    Ok(())
                })
                .await??;
                Ok(Value::Null)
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
            "localImport" => {
                let paths: Vec<String> = arg(&args, "paths")?;
                for raw in &paths {
                    if std::path::Path::new(raw).is_dir() {
                        if let Err(e) = self.local.add_dir(&self.store, raw) {
                            eprintln!("import dir {raw}: {e:#}");
                        }
                    }
                }
                let known = self.local.dir_paths();
                let root = local::music_root().join("导入");
                // Loose files are copied into `导入`; make sure that folder is
                // part of the local library so the copies show up under 本地音乐.
                if paths.iter().any(|p| std::path::Path::new(p).is_file()) {
                    let _ = std::fs::create_dir_all(&root);
                    if let Err(e) = self.local.add_dir(&self.store, &root.to_string_lossy()) {
                        eprintln!("import root {e:#}");
                    }
                }
                let songs = tokio::task::spawn_blocking(move || local::import_files(&paths, &root, &known)).await?;
                to_json(songs)
            }
            "downloadSongs" => {
                let songs: Vec<MusicInfo> = arg(&args, "songs")?;
                let opts: download::Options = arg_or(&args, "opts", download::Options::default());
                let (enqueued, skipped) = self.download.enqueue(Arc::clone(self), songs, opts);
                Ok(json!({ "enqueued": enqueued, "skipped": skipped }))
            }
            "downloadTasks" => to_json(self.download.list()),
            "downloadClear" => to_json(self.download.clear()),
            "downloadDefaultDir" => Ok(Value::String(download::default_dir().to_string_lossy().into_owned())),
            "openPath" => {
                let path: String = arg(&args, "path")?;
                let reveal: bool = arg_or(&args, "reveal", false);
                open_path(&path, reveal)?;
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
        let (id, p) = self.resolve(info, want).await?;
        Ok(self.picked(&id, info, p))
    }

    /// The winning source and its link, without touching the audio cache.
    pub(crate) async fn resolve(&self, info: &MusicInfo, want: &str) -> Result<(String, Pick)> {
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
        let check = !rest.is_empty();
        let (spare, primary_err) = match self.pick_from(first, info, want, PRIMARY_TIMEOUT, check).await {
            Ok(p) if p.checked => return Ok((first.to_string(), p)),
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
                    return Ok((id.to_string(), p));
                }
                Ok(_) | Err(_) => failed += 1,
            }
        }
        if let Some(p) = spare {
            return Ok((first.to_string(), p));
        }
        let e = primary_err.unwrap_or_else(|| anyhow!("所有自定义源都没拿到播放链接"));
        if failed > 0 {
            bail!("{e}（另外 {failed} 个自定义源也没拿到）");
        }
        Err(e)
    }

    /// Resolves a download link, walking to other platforms for the same song
    /// when the first one cannot produce audio.
    pub(crate) async fn download_source(
        &self,
        info: &MusicInfo,
        want: &str,
        use_other: bool,
    ) -> Result<(MusicInfo, String, String)> {
        let first_err = match self.resolve(info, want).await {
            Ok((_, p)) => return Ok((info.clone(), p.url, p.quality)),
            Err(e) => e,
        };
        if !use_other {
            return Err(first_err);
        }
        for src in SOURCES {
            if src == info.source.as_str() {
                continue;
            }
            let Some(alt) = self.find_same(src, info).await else { continue };
            if let Ok((_, p)) = self.resolve(&alt, want).await {
                return Ok((alt, p.url, p.quality));
            }
        }
        Err(first_err)
    }

    /// A hit on `src` whose title matches and whose length is within 5 s.
    async fn find_same(&self, src: &str, info: &MusicInfo) -> Option<MusicInfo> {
        let res = search_one(src, &info.name, &info.singer).await.ok()?;
        let want = interval_secs(info.interval.as_deref().unwrap_or(""));
        res.list.into_iter().find(|c| {
            let name = c.name.trim();
            let target = info.name.trim();
            let name_ok = name == target || (name.len() > 1 && c.name.contains(target)) || (target.len() > 1 && info.name.contains(name));
            let got = interval_secs(c.interval.as_deref().unwrap_or(""));
            name_ok && (want == 0 || got == 0 || got.abs_diff(want) <= 5)
        })
    }

    /// Lyrics for a song, through the same cache the UI uses.
    pub(crate) async fn lyric_for(&self, info: &MusicInfo) -> Result<lx_core::LyricInfo> {
        if info.source == "local" {
            let path = self.local.allowed(&info.meta.song_id)?;
            return Ok(local::lyric(&path));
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
    pub async fn loopback(&self, url: &str, range: Option<&str>, head: bool) -> Option<Result<AudioBody>> {
        let (route, query) = url.split_once('?')?;
        let key = query
            .split('&')
            .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == "k").map(|(_, v)| v.to_string()))
            .and_then(|v| lx_core::urlencoding::decode(&v).ok().map(|s| s.into_owned()))
            .unwrap_or_default();
        Some(match route {
            "/audio" => self.audio.serve(&key, range, head).await,
            "/local" => match self.local.path_of(&key) {
                Some(p) => audiocache::serve_file(&p, local::mime_for(&p).into(), range, head).await,
                None => Err(anyhow!("unknown token")),
            },
            _ => return None,
        })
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
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return,
    };
    let handle = rt.handle().clone();
    for req in server.incoming_requests() {
        let svc = svc.clone();
        let handle = handle.clone();
        std::thread::spawn(move || {
            // No CORS headers: `<audio>` needs none, and without them other pages
            // on this machine cannot read what this server returns.
            let resp = loopback_response(&handle, &svc, &req)
                .unwrap_or_else(|| tiny_http::Response::from_string("not found").with_status_code(404));
            let _ = req.respond(resp);
        });
    }
}

/// The loopback server's answer to `req` (`/audio?k=`, `/local?k=`), or None for
/// another path. Shared by the app and the dev bridge.
pub fn loopback_response(
    handle: &tokio::runtime::Handle,
    svc: &Service,
    req: &tiny_http::Request,
) -> Option<tiny_http::Response<std::io::Cursor<Vec<u8>>>> {
    let range = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string());
    let head = *req.method() == tiny_http::Method::Head;
    let body = match handle.block_on(svc.loopback(req.url(), range.as_deref(), head))? {
        Ok(b) => b,
        Err(_) => return Some(tiny_http::Response::from_string("not found").with_status_code(404)),
    };
    let header = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).ok();
    let cl = if head { body.end.saturating_sub(body.start).saturating_add(1) } else { body.bytes.len() as u64 };
    let mut r = tiny_http::Response::from_data(body.bytes).with_status_code(body.status);
    for h in [
        header("Content-Type", &body.mime),
        header("Accept-Ranges", "bytes"),
        header("Content-Length", &cl.to_string()),
        (body.status == 206).then(|| header("Content-Range", &format!("bytes {}-{}/{}", body.start, body.end, body.total))).flatten(),
    ]
    .into_iter()
    .flatten()
    {
        r.add_header(h);
    }
    Some(r)
}

/// `mm:ss` (or `hh:mm:ss`) to seconds; 0 when it cannot be parsed.
fn interval_secs(s: &str) -> u64 {
    let mut it = s.split(':').rev();
    let sec = it.next().and_then(|x| x.trim().parse::<u64>().ok()).unwrap_or(0);
    let min = it.next().and_then(|x| x.trim().parse::<u64>().ok()).unwrap_or(0);
    min * 60 + sec
}

/// Opens `path` in the system file manager (a file is revealed in its folder).
fn open_path(path: &str, reveal: bool) -> Result<()> {
    let p = std::path::Path::new(path);
    if !p.exists() {
        bail!("文件不存在：{path}");
    }
    let _ = reveal;
    #[cfg(target_os = "windows")]
    {
        let mut c = std::process::Command::new("explorer");
        if p.is_file() {
            c.arg(format!("/select,{}", p.display()));
        } else {
            c.arg(p);
        }
        c.spawn().map(drop).map_err(|e| anyhow!("打不开文件夹：{e}"))
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = std::process::Command::new("open");
        if reveal && p.is_file() {
            c.arg("-R");
        }
        c.arg(p);
        c.spawn().map(drop).map_err(|e| anyhow!("打不开文件夹：{e}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if reveal && p.is_file() { p.parent().unwrap_or(p) } else { p };
        std::process::Command::new("xdg-open").arg(target).spawn().map(drop).map_err(|e| anyhow!("打不开文件夹：{e}"))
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
