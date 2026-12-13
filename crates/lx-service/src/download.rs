//! Downloads resolved audio to disk, with progress the UI can poll.
//!
//! The player resolves links through the custom sources; a download does the
//! same without touching the audio cache, then streams the response body to
//! `~/Music/LX Music AM/下载` (or the folder the user picked).

use crate::{local, Service};
use lx_core::{anyhow, bail, MusicInfo, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What the UI sends: mirrors the download settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub dir: String,
    pub file_name: String,
    pub quality: String,
    pub parallel: u32,
    pub skip_existing: bool,
    pub use_other_source: bool,
    pub save_lyric: bool,
    pub embed_pic: bool,
    pub embed_lyric: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            dir: String::new(),
            file_name: "name-singer".into(),
            quality: "320k".into(),
            parallel: 2,
            skip_existing: true,
            use_other_source: true,
            save_lyric: true,
            embed_pic: true,
            embed_lyric: true,
        }
    }
}

impl Options {
    fn normalized(mut self) -> Self {
        if !matches!(self.quality.as_str(), "128k" | "320k" | "flac" | "flac24bit") {
            self.quality = "320k".into();
        }
        if !matches!(self.file_name.as_str(), "name-singer" | "singer-name" | "name") {
            self.file_name = "name-singer".into();
        }
        self.parallel = self.parallel.clamp(1, 6);
        self
    }
}

#[derive(Clone, serde::Serialize)]
pub struct Task {
    pub id: u64,
    pub name: String,
    pub singer: String,
    pub source: String,
    pub quality: String,
    /// waiting / running / done / error / skipped
    pub state: String,
    pub path: String,
    pub error: String,
    pub done: u64,
    pub total: u64,
}

struct Job {
    task: Mutex<Task>,
    info: MusicInfo,
}

impl Job {
    fn update(&self, f: impl FnOnce(&mut Task)) {
        if let Ok(mut t) = self.task.lock() {
            f(&mut t);
        }
    }
}

pub struct Manager {
    jobs: Mutex<Vec<Arc<Job>>>,
    seq: AtomicU64,
}

impl Manager {
    pub fn new() -> Self {
        Self { jobs: Mutex::new(Vec::new()), seq: AtomicU64::new(1) }
    }

    pub fn list(&self) -> Vec<Task> {
        self.jobs.lock().unwrap().iter().map(|j| j.task.lock().unwrap().clone()).collect()
    }

    /// Drops everything that is not still waiting or running.
    pub fn clear(&self) -> Vec<Task> {
        self.jobs.lock().unwrap().retain(|j| {
            let t = j.task.lock().unwrap();
            t.state == "waiting" || t.state == "running"
        });
        self.list()
    }

    pub fn enqueue(self: &Arc<Self>, svc: Arc<Service>, songs: Vec<MusicInfo>, opts: Options) -> (usize, usize) {
        let opts = opts.normalized();
        let mut queued = Vec::new();
        let mut skipped = 0usize;
        {
            let mut jobs = self.jobs.lock().unwrap();
            // Keep the list from growing without bound on long sessions.
            if jobs.len() > 600 {
                jobs.retain(|j| {
                    let t = j.task.lock().unwrap();
                    t.state == "waiting" || t.state == "running"
                });
            }
            for info in songs {
                if info.source == "local" {
                    skipped += 1;
                    continue;
                }
                let busy = jobs.iter().any(|j| {
                    let t = j.task.lock().unwrap();
                    (t.state == "waiting" || t.state == "running") && j.info.id == info.id
                });
                if busy {
                    skipped += 1;
                    continue;
                }
                let id = self.seq.fetch_add(1, Ordering::Relaxed);
                let task = Task {
                    id,
                    name: info.name.clone(),
                    singer: info.singer.clone(),
                    source: info.source.clone(),
                    quality: opts.quality.clone(),
                    state: "waiting".into(),
                    path: String::new(),
                    error: String::new(),
                    done: 0,
                    total: 0,
                };
                let job = Arc::new(Job { task: Mutex::new(task), info });
                jobs.push(Arc::clone(&job));
                queued.push(job);
            }
        }
        let count = queued.len();
        if count == 0 {
            return (0, skipped);
        }
        let cursor = Arc::new(AtomicUsize::new(0));
        let queued = Arc::new(queued);
        for _ in 0..opts.parallel {
            let svc = Arc::clone(&svc);
            let queued = Arc::clone(&queued);
            let cursor = Arc::clone(&cursor);
            let opts = opts.clone();
            tokio::spawn(async move {
                loop {
                    let i = cursor.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = queued.get(i) else { break };
                    run(&svc, job, &opts).await;
                }
            });
        }
        (count, skipped)
    }
}

async fn run(svc: &Arc<Service>, job: &Job, opts: &Options) {
    job.update(|t| t.state = "running".into());
    match exec(svc, job, opts).await {
        Ok(state) => job.update(|t| t.state = state.into()),
        Err(e) => job.update(|t| {
            t.state = "error".into();
            t.error = format!("{e:#}");
        }),
    }
}

async fn exec(svc: &Arc<Service>, job: &Job, opts: &Options) -> Result<&'static str> {
    let info = &job.info;
    let (song, url, quality) = svc.download_source(info, &opts.quality, opts.use_other_source).await?;
    job.update(|t| t.quality = quality.clone());

    let dir = if opts.dir.trim().is_empty() { default_dir() } else { PathBuf::from(opts.dir.trim()) };
    tokio::fs::create_dir_all(&dir).await?;
    let base = file_base(&song, &opts.file_name);
    if opts.skip_existing {
        if let Some(existing) = existing(&dir, &base) {
            job.update(|t| t.path = existing.to_string_lossy().into_owned());
            return Ok("skipped");
        }
    }

    let ext = ext_of_url(&url).unwrap_or(if quality.starts_with("flac") { "flac" } else { "m4a" });
    let dest = dir.join(format!("{base}.{ext}"));
    let temp = dir.join(format!("{base}.{ext}.part"));
    job.update(|t| t.path = dest.to_string_lossy().into_owned());

    let resp = lx_core::http::client().get(&url).send().await.map_err(|e| anyhow!("下载失败：{e}"))?;
    let resp = resp.error_for_status().map_err(|e| anyhow!("下载失败：{e}"))?;
    let total = resp.content_length().unwrap_or(0);
    job.update(|t| t.total = total);

    let mut file = tokio::fs::File::create(&temp).await?;
    let mut body = resp;
    let mut done = 0u64;
    while let Some(chunk) = body.chunk().await.map_err(|e| anyhow!("下载中断：{e}"))? {
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
        done += chunk.len() as u64;
        job.update(|t| t.done = done);
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await?;
    drop(file);
    tokio::fs::rename(&temp, &dest).await?;

    // Cover and lyrics are best effort: the audio is already on disk.
    let lyric = if opts.save_lyric || opts.embed_lyric {
        svc.lyric_for(&song).await.ok().map(|l| l.lxlyric.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&l.lyric).to_string())
    } else {
        None
    };
    if opts.save_lyric {
        if let Some(text) = lyric.as_deref().filter(|s| !s.trim().is_empty()) {
            let lrc_path = dir.join(format!("{base}.lrc"));
            let _ = tokio::fs::write(lrc_path, text).await;
        }
    }
    if opts.embed_pic || opts.embed_lyric {
        let pic = if opts.embed_pic { cover_bytes(svc, &song).await } else { None };
        let lrc = if opts.embed_lyric { lyric.filter(|s| !s.trim().is_empty()) } else { None };
        let (title, artist) = (song.name.clone(), song.singer.clone());
        let album = Some(song.meta.album_name.clone()).filter(|a| !a.trim().is_empty());
        let dest2 = dest.clone();
        let _ = tokio::task::spawn_blocking(move || embed(&dest2, &title, &artist, album.as_deref(), pic, lrc)).await;
    }
    Ok("done")
}

pub fn default_dir() -> PathBuf {
    local::music_root().join("下载")
}

fn file_base(info: &MusicInfo, style: &str) -> String {
    let name = clean(if info.name.trim().is_empty() { "未知歌曲" } else { &info.name });
    let singer = clean(if info.singer.trim().is_empty() { "未知歌手" } else { &info.singer });
    match style {
        "singer-name" => format!("{singer} - {name}"),
        "name" => name,
        _ => format!("{name} - {singer}"),
    }
}

/// Windows-invalid characters and the separators Unix dislikes both become `_`.
fn clean(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c })
        .collect();
    out = out.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if out.len() > 150 {
        let mut cut = 0;
        for (i, c) in out.char_indices() {
            if i + c.len_utf8() > 150 {
                break;
            }
            cut = i + c.len_utf8();
        }
        if cut > 0 {
            out.truncate(cut);
        }
    }
    if out.is_empty() {
        "未知歌曲".into()
    } else {
        out
    }
}

fn existing(dir: &Path, base: &str) -> Option<PathBuf> {
    local::AUDIO_EXTS.iter().map(|e| dir.join(format!("{base}.{e}"))).find(|p| p.is_file())
}

fn ext_of_url(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    ["mp3", "m4a", "flac", "ogg", "opus", "aac", "wav"].into_iter().find(|e| *e == ext)
}

async fn cover_bytes(svc: &Service, info: &MusicInfo) -> Option<Vec<u8>> {
    let url = info.meta.pic_url.as_deref().filter(|u| !u.is_empty())?;
    svc.image(url).await.ok().map(|(b, _)| b)
}

fn embed(
    path: &Path,
    title: &str,
    artist: &str,
    album: Option<&str>,
    pic: Option<Vec<u8>>,
    lrc: Option<String>,
) -> Result<()> {
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::prelude::*;
    use lofty::probe::Probe;
    use lofty::tag::{ItemKey, Tag, TagType};

    let mut tagged = Probe::open(path)?.read()?;
    if tagged.primary_tag().is_none() {
        let tag_type = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "flac" => TagType::VorbisComments,
            "m4a" | "m4b" | "aac" => TagType::Mp4Ilst,
            _ => TagType::Id3v2,
        };
        tagged.insert_tag(Tag::new(tag_type));
    }
    let Some(tag) = tagged.primary_tag_mut() else {
        bail!("无法写入标签");
    };
    tag.set_title(title.to_string());
    tag.set_artist(artist.to_string());
    if let Some(a) = album.filter(|a| !a.trim().is_empty()) {
        tag.set_album(a.to_string());
    }
    if let Some(bytes) = pic {
        let mime = match bytes.as_slice() {
            [0xFF, 0xD8, ..] => MimeType::Jpeg,
            [0x89, b'P', b'N', b'G', ..] => MimeType::Png,
            _ => MimeType::Jpeg,
        };
        tag.set_picture(0, Picture::unchecked(bytes).mime_type(mime).pic_type(PictureType::CoverFront).build());
    }
    if let Some(text) = lrc {
        tag.insert_text(ItemKey::UnsyncLyrics, text);
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}
