//! One `call(cmd, args)` entry point used by both the Tauri app and the dev bridge.

mod store;
mod userapi;

use lx_core::{anyhow, bail, MusicInfo, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub use store::Store;
pub use userapi::UserApis;

pub const SOURCES: [&str; 5] = ["kw", "kg", "tx", "wy", "mg"];
const QUALITY_ORDER: [&str; 4] = ["flac24bit", "flac", "320k", "128k"];

pub struct Service {
    pub data_dir: PathBuf,
    pub store: Store,
    pub userapis: UserApis,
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
            data_dir,
            lyric_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Starts the custom source chosen last time, if any. Errors are kept in its status.
    pub async fn restore(&self) {
        self.userapis.restore().await;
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
                to_json(self.userapis.import(&script)?)
            }
            "userApiImportUrl" => {
                let url: String = arg(&args, "url")?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    bail!("只支持 http(s) 链接");
                }
                let script = lx_core::http::get_text(&url, &[]).await?;
                to_json(self.userapis.import(&script)?)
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

    /// Asks the active custom source, walking down from the wanted quality.
    async fn music_url(&self, info: &MusicInfo, want: &str) -> Result<Value> {
        let rt = self.userapis.active().ok_or_else(|| anyhow!("还没有可用的自定义源。到「设置 → 自定义源」导入一个洛雪音乐自定义源脚本后再播放。"))?;
        let caps = rt.init.sources.get(&info.source).ok_or_else(|| anyhow!("当前自定义源「{}」不支持这个平台", rt.meta.name))?;
        let has = |q: &str| info.meta._qualitys.contains_key(q) || info.meta.qualitys.iter().any(|x| x.ty == q);
        let start = QUALITY_ORDER.iter().position(|q| *q == want).unwrap_or(2);
        let mut tried = Vec::new();
        let mut last_err = None;
        for q in QUALITY_ORDER[start..].iter() {
            if !caps.qualitys.iter().any(|c| c == q) || (!info.meta.qualitys.is_empty() && !has(q)) {
                continue;
            }
            tried.push(*q);
            match rt.music_url(info, q).await {
                Ok(url) => return Ok(json!({ "url": url, "quality": q })),
                Err(e) => last_err = Some(e),
            }
            if tried.len() >= 2 {
                break;
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Err(anyhow!("这首歌没有自定义源支持的音质")),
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

fn sniff_image(b: &[u8]) -> &'static str {
    match b {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}
