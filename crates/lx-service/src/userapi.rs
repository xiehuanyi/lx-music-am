//! Imported custom sources: stored like LX (`gz_` + zlib/base64), one active at a time.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use lx_core::{anyhow, bail, Result};
use lx_userapi::{parse_script_info, InitInfo, LogLine, ScriptMeta, UpdateAlert, UserApiRuntime};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserApiInfo {
    pub id: String,
    #[serde(flatten)]
    pub meta: ScriptMeta,
    /// `gz_` + base64(zlib(script)), same as LX.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserApiStatus {
    pub active_id: Option<String>,
    /// none | loading | ok | error
    pub status: String,
    pub message: Option<String>,
    pub sources: Option<InitInfo>,
    pub alert: Option<UpdateAlert>,
    pub logs: Vec<LogLine>,
}

pub struct UserApis {
    dir: PathBuf,
    list: Mutex<Vec<UserApiInfo>>,
    runtime: Mutex<Option<Arc<UserApiRuntime>>>,
    status: Mutex<UserApiStatus>,
    logs: Mutex<Vec<LogLine>>,
}

fn deflate(script: &str) -> String {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(script.as_bytes());
    format!("gz_{}", B64.encode(e.finish().unwrap_or_default()))
}

fn inflate(stored: &str) -> Result<String> {
    match stored.strip_prefix("gz_") {
        Some(b) => {
            let raw = B64.decode(b)?;
            let mut s = String::new();
            flate2::read::ZlibDecoder::new(&raw[..]).read_to_string(&mut s)?;
            Ok(s)
        }
        None => Ok(stored.to_string()),
    }
}

impl UserApis {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let list: Vec<UserApiInfo> = std::fs::read(dir.join("list.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(Self {
            dir,
            list: Mutex::new(list),
            runtime: Mutex::new(None),
            status: Mutex::new(UserApiStatus { status: "none".into(), ..Default::default() }),
            logs: Mutex::new(Vec::new()),
        })
    }

    fn save(&self) -> Result<()> {
        let list = self.list.lock().unwrap();
        let tmp = self.dir.join(".list.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&*list)?)?;
        std::fs::rename(tmp, self.dir.join("list.json"))?;
        Ok(())
    }

    fn saved_active(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("active")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Metadata only (no script bodies).
    pub fn list(&self) -> Vec<UserApiInfo> {
        self.list.lock().unwrap().iter().map(|a| UserApiInfo { script: String::new(), ..a.clone() }).collect()
    }

    pub fn import(&self, script: &str) -> Result<UserApiInfo> {
        let meta = parse_script_info(script)?;
        let stored = deflate(script);
        let mut list = self.list.lock().unwrap();
        if let Some(dup) = list.iter().find(|a| a.script == stored) {
            bail!("导入失败，脚本内容与已有的源「{}」相同", dup.meta.name);
        }
        let id = format!("user_api_{}_{}", lx_core::util::now_ms() % 1000, lx_core::util::now_ms());
        let info = UserApiInfo { id, meta, script: stored };
        list.push(info.clone());
        drop(list);
        self.save()?;
        Ok(UserApiInfo { script: String::new(), ..info })
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        if self.status.lock().unwrap().active_id.as_deref() == Some(id) {
            self.activate(None).await;
        }
        self.list.lock().unwrap().retain(|a| a.id != id);
        self.save()
    }

    pub fn active(&self) -> Option<Arc<UserApiRuntime>> {
        self.runtime.lock().unwrap().clone()
    }

    pub fn status(&self) -> UserApiStatus {
        let mut s = self.status.lock().unwrap().clone();
        if let Some(rt) = self.active() {
            s.alert = rt.update_alert();
            let mut logs = self.logs.lock().unwrap();
            logs.extend(rt.take_logs());
            let n = logs.len();
            if n > 200 {
                logs.drain(..n - 200);
            }
            s.logs = logs.clone();
        }
        s
    }

    pub async fn restore(&self) {
        if let Some(id) = self.saved_active() {
            self.activate(Some(&id)).await;
        }
    }

    /// Stops the current runtime and starts `id` (or nothing).
    pub async fn activate(&self, id: Option<&str>) {
        *self.runtime.lock().unwrap() = None;
        self.logs.lock().unwrap().clear();
        let _ = std::fs::write(self.dir.join("active"), id.unwrap_or(""));
        let Some(id) = id else {
            *self.status.lock().unwrap() = UserApiStatus { status: "none".into(), ..Default::default() };
            return;
        };
        *self.status.lock().unwrap() = UserApiStatus { active_id: Some(id.into()), status: "loading".into(), ..Default::default() };
        let result: Result<UserApiRuntime> = async {
            let info = self.list.lock().unwrap().iter().find(|a| a.id == id).cloned().ok_or_else(|| anyhow!("找不到这个自定义源"))?;
            let script = inflate(&info.script)?;
            UserApiRuntime::start(script, info.meta, tokio::runtime::Handle::current()).await
        }
        .await;
        let mut st = self.status.lock().unwrap();
        match result {
            Ok(rt) => {
                st.status = "ok".into();
                st.sources = Some(rt.init.clone());
                *self.runtime.lock().unwrap() = Some(Arc::new(rt));
            }
            Err(e) => {
                st.status = "error".into();
                st.message = Some(format!("{e:#}"));
            }
        }
    }
}
