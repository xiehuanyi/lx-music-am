//! Bilibili audio downloads (the `bili-dl` crate). Files go to one folder that
//! is added to the local library, so they show up in 本地音乐 and play from there.

use crate::Store;
use bili_dl::{Bili, SaveOptions, VideoId};
use lx_core::{bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const DIR_KEY: &str = "biliDir";
const MAX_TASKS: usize = 200;
const PARALLEL: usize = 2;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub bvid: String,
    pub page: u32,
    pub title: String,
    pub owner: String,
    pub pic: String,
    /// "queued" | "running" | "done" | "error"
    pub state: &'static str,
    pub done: u64,
    pub total: Option<u64>,
    pub path: Option<String>,
    pub quality: Option<String>,
    /// The file was already there.
    pub existed: bool,
    pub error: Option<String>,
    /// Why tags were not written (the audio itself is fine).
    pub tag_error: Option<String>,
}

pub struct BiliDl {
    client: Mutex<Option<Arc<Bili>>>,
    tasks: Arc<Mutex<Vec<Task>>>,
    slots: Arc<tokio::sync::Semaphore>,
}

fn update(tasks: &Mutex<Vec<Task>>, id: &str, f: impl FnOnce(&mut Task)) {
    if let Some(t) = tasks.lock().unwrap().iter_mut().find(|t| t.id == id) {
        f(t);
    }
}

fn default_dir(_data_dir: &Path) -> PathBuf {
    crate::local::music_dir().join("LX Music AM").join("Bilibili")
}

impl BiliDl {
    pub fn new() -> Self {
        Self {
            client: Mutex::new(None),
            tasks: Arc::new(Mutex::new(Vec::new())),
            slots: Arc::new(tokio::sync::Semaphore::new(PARALLEL)),
        }
    }

    fn client(&self) -> Result<Arc<Bili>> {
        let mut c = self.client.lock().unwrap();
        if let Some(b) = c.as_ref() {
            return Ok(b.clone());
        }
        let b = Arc::new(Bili::new()?);
        *c = Some(b.clone());
        Ok(b)
    }

    pub fn dir(&self, store: &Store, data_dir: &Path) -> PathBuf {
        store
            .get(DIR_KEY)
            .ok()
            .and_then(|v| v.as_str().map(PathBuf::from))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| default_dir(data_dir))
    }

    pub fn set_dir(&self, store: &Store, dir: &str) -> Result<()> {
        store.set(DIR_KEY, &Value::from(dir))
    }

    /// The video `text` links to (share text, URL, BV id), else search results for it.
    pub async fn find(&self, text: &str) -> Result<Value> {
        let c = self.client()?;
        match c.resolve(text).await? {
            Some((id, page)) => {
                let video = c.video(&id).await?;
                Ok(json!({ "kind": "video", "video": video, "page": page }))
            }
            None => {
                let kw = text.trim();
                if kw.is_empty() {
                    bail!("输入 B站链接或关键词");
                }
                let result = c.search(kw, 1).await?;
                Ok(json!({ "kind": "search", "keyword": kw, "result": result }))
            }
        }
    }

    pub async fn search(&self, keyword: &str, page: u32) -> Result<Value> {
        Ok(serde_json::to_value(self.client()?.search(keyword, page).await?)?)
    }

    pub async fn video(&self, bvid: &str) -> Result<Value> {
        Ok(serde_json::to_value(self.client()?.video(&VideoId::Bv(bvid.into())).await?)?)
    }

    /// Queues parts of a video (`pages` empty = the first part) into `dir`.
    pub async fn download(&self, bvid: &str, pages: &[u32], dir: PathBuf) -> Result<Vec<Task>> {
        let c = self.client()?;
        let video = Arc::new(c.video(&VideoId::Bv(bvid.into())).await?);
        let wanted: Vec<u32> = if pages.is_empty() { video.pages.first().map(|p| p.page).into_iter().collect() } else { pages.to_vec() };
        for n in wanted {
            let Some(page) = video.page(Some(n)).cloned() else { continue };
            let id = format!("{}-{n}", video.bvid);
            {
                let mut tasks = self.tasks.lock().unwrap();
                // Already queued, running or done: leave it. A failed one starts over.
                if tasks.iter().any(|t| t.id == id && t.state != "error") {
                    continue;
                }
                tasks.retain(|t| t.id != id);
                let title = if video.pages.len() > 1 {
                    format!("{} (P{n} {})", video.title, page.part)
                } else {
                    video.title.clone()
                };
                tasks.insert(
                    0,
                    Task {
                        id: id.clone(),
                        bvid: video.bvid.clone(),
                        page: n,
                        title,
                        owner: video.owner.clone(),
                        pic: video.pic.clone(),
                        state: "queued",
                        done: 0,
                        total: None,
                        path: None,
                        quality: None,
                        existed: false,
                        error: None,
                        tag_error: None,
                    },
                );
                tasks.truncate(MAX_TASKS);
            }
            let (c, video, tasks, slots, dir) = (c.clone(), video.clone(), self.tasks.clone(), self.slots.clone(), dir.clone());
            tokio::spawn(async move {
                let _slot = slots.acquire_owned().await;
                update(&tasks, &id, |t| t.state = "running");
                let r = c
                    .save(&video, &page, &dir, &SaveOptions::default(), |done, total| {
                        update(&tasks, &id, |t| {
                            t.done = done;
                            t.total = total;
                        })
                    })
                    .await;
                update(&tasks, &id, |t| match r {
                    Ok(s) => {
                        t.state = "done";
                        t.path = Some(s.path.to_string_lossy().into_owned());
                        t.quality = s.quality;
                        t.existed = s.existed;
                        t.tag_error = s.tag_error;
                    }
                    Err(e) => {
                        t.state = "error";
                        t.error = Some(format!("{e:#}"));
                    }
                });
            });
        }
        Ok(self.tasks())
    }

    pub fn tasks(&self) -> Vec<Task> {
        self.tasks.lock().unwrap().clone()
    }

    /// Drops finished and failed tasks from the list.
    pub fn clear(&self) {
        self.tasks.lock().unwrap().retain(|t| matches!(t.state, "queued" | "running"));
    }
}
