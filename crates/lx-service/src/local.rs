//! Local music: folders the user added, scanned for audio files.
//!
//! A local song is an ordinary `MusicInfo` with `source: "local"` and
//! `meta.songId` = its absolute path. Files are only ever read from inside the
//! added folders, and `<audio>` gets them through the loopback server by a
//! random per-run token, never by path, so another page on this machine
//! cannot ask that server for arbitrary files.

use lofty::config::{ParseOptions, WriteOptions};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;
use lx_core::{anyhow, bail, LyricInfo, MusicInfo, MusicMeta, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const AUDIO_EXTS: [&str; 9] = ["mp3", "m4a", "flac", "wav", "ogg", "opus", "aac", "aiff", "aif"];
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 12;
const STORE_KEY: &str = "localDirs";

pub fn mime_for(path: &Path) -> &'static str {
    match ext_of(path).as_str() {
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "aiff" | "aif" => "audio/aiff",
        _ => "application/octet-stream",
    }
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_audio(path: &Path) -> bool {
    AUDIO_EXTS.contains(&ext_of(path).as_str())
}

pub struct LocalLib {
    dirs: Mutex<Vec<PathBuf>>,
    tokens: Mutex<HashMap<String, PathBuf>>,
}

impl LocalLib {
    pub fn new(store: &crate::Store) -> Self {
        let dirs = store
            .get(STORE_KEY)
            .ok()
            .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .collect();
        Self { dirs: Mutex::new(dirs), tokens: Mutex::new(HashMap::new()) }
    }

    pub fn dirs(&self) -> Vec<String> {
        self.dirs.lock().unwrap().iter().map(|d| d.to_string_lossy().into_owned()).collect()
    }

    fn persist(&self, store: &crate::Store) -> Result<()> {
        store.set(STORE_KEY, &Value::from(self.dirs()))
    }

    pub fn add_dir(&self, store: &crate::Store, dir: &str) -> Result<Vec<String>> {
        let dir = canon(dir).map_err(|e| anyhow!("找不到文件夹 {dir}：{e}"))?;
        if !dir.is_dir() {
            bail!("{} 不是文件夹", dir.display());
        }
        {
            let mut dirs = self.dirs.lock().unwrap();
            // Adding a parent replaces the subfolders already in the list.
            if !dirs.iter().any(|d| dir.starts_with(d)) {
                dirs.retain(|d| !d.starts_with(&dir));
                dirs.push(dir);
            }
        }
        self.persist(store)?;
        Ok(self.dirs())
    }

    pub fn remove_dir(&self, store: &crate::Store, dir: &str) -> Result<Vec<String>> {
        self.dirs.lock().unwrap().retain(|d| d.to_string_lossy() != dir);
        self.persist(store)?;
        Ok(self.dirs())
    }

    /// `path` if it is an existing file. Dropped songs are copied into the
    /// import folder and may sit outside the registered folders, so the loopback
    /// server's random token (not a folder check) is what keeps this private.
    pub fn allowed(&self, path: &str) -> Result<PathBuf> {
        let p = canon(path).map_err(|_| anyhow!("本地文件不存在：{path}"))?;
        if !p.is_file() {
            bail!("本地文件不存在：{path}");
        }
        Ok(p)
    }

    /// A token the loopback server will serve this file under (this run only).
    pub fn token_for(&self, path: &str) -> Result<String> {
        let p = self.allowed(path)?;
        if !is_audio(&p) {
            bail!("不是音频文件：{path}");
        }
        let mut tokens = self.tokens.lock().unwrap();
        if let Some((t, _)) = tokens.iter().find(|(_, v)| **v == p) {
            return Ok(t.clone());
        }
        let t = random_token();
        tokens.insert(t.clone(), p);
        Ok(t)
    }

    pub fn path_of(&self, token: &str) -> Option<PathBuf> {
        self.tokens.lock().unwrap().get(token).cloned()
    }

    pub fn dir_paths(&self) -> Vec<PathBuf> {
        self.dirs.lock().unwrap().clone()
    }
}

/// Every audio file in `dirs`, with its tags. Blocking: reads every file's header.
pub fn scan(dirs: &[PathBuf]) -> Vec<MusicInfo> {
    let mut files = Vec::new();
    for d in dirs {
        walk(d, 0, &mut files);
    }
    files.sort();
    files.dedup();
    files.iter().map(|p| song_from(p)).collect()
}

/// The user's real "Music" folder, following Windows known-folder moves
/// (e.g. redirected to `D:\音乐`), not just `%USERPROFILE%\Music`.
pub fn music_dir() -> PathBuf {
    if let Some(dir) = dirs::audio_dir() {
        return dir;
    }
    match std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        Some(h) if !h.is_empty() => PathBuf::from(h).join("Music"),
        _ => std::env::temp_dir(),
    }
}

/// `<Music>/LX Music AM`, where imports and downloads live.
pub fn music_root() -> PathBuf {
    music_dir().join("LX Music AM")
}

/// Songs behind a drag-and-drop or folder import. Folders are scanned in place;
/// loose files are copied into `copy_root` unless they already sit in `known`.
/// Blocks on file IO: call it from a blocking worker.
pub fn import_files(paths: &[String], copy_root: &Path, known: &[PathBuf]) -> Vec<MusicInfo> {
    let mut files = Vec::new();
    for raw in paths {
        let Ok(p) = canon(raw) else { continue };
        if p.is_dir() {
            walk(&p, 0, &mut files);
        } else if p.is_file() && is_audio(&p) {
            let inside = known.iter().any(|d| p.starts_with(d));
            let placed = if inside { Some(p.clone()) } else { copy_into(copy_root, &p).ok() };
            match placed {
                Some(path) => files.push(path),
                None => eprintln!("import: could not copy {}", p.display()),
            }
        }
    }
    files.sort();
    files.dedup();
    files.truncate(MAX_FILES);
    files.iter().map(|p| song_from(p)).collect()
}

/// Copies `src` into `root` under a free name; an identical file already there
/// (same length) is reused instead of copied twice.
fn copy_into(root: &Path, src: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("mp3");
    let src_len = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    for n in 0..1000 {
        let name = if n == 0 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let dest = root.join(name);
        if dest.exists() {
            if std::fs::metadata(&dest).map(|m| m.len() == src_len).unwrap_or(false) {
                return Ok(dest);
            }
            continue;
        }
        std::fs::copy(src, &dest)?;
        return Ok(dest);
    }
    bail!("同名文件太多：{}", src.display())
}

/// `canonicalize`, minus Windows' `\\?\` prefix so stored folders read normally
/// (both sides of every `starts_with` check go through here).
fn canon(p: &str) -> std::io::Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    #[cfg(windows)]
    if let Some(rest) = c.to_string_lossy().strip_prefix(r"\\?\") {
        if !rest.starts_with("UNC") {
            return Ok(PathBuf::from(rest));
        }
    }
    Ok(c)
}

fn random_token() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("OS random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            walk(&p, depth + 1, out);
        } else if ft.is_file() && is_audio(&p) {
            out.push(p);
            if out.len() >= MAX_FILES {
                return;
            }
        }
    }
}

fn fmt_interval(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Builds the song from tags; without tags, "歌手 - 歌名.mp3" is split on " - ".
pub fn song_from(path: &Path) -> MusicInfo {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (mut name, mut singer) = match stem.split_once(" - ") {
        Some((a, b)) => (b.trim().to_string(), a.trim().to_string()),
        None => (stem.clone(), String::new()),
    };
    let mut album = String::new();
    let mut interval = None;
    let mut has_pic = false;
    // Cover art has to be parsed to know it is there (with read_cover_art(false)
    // lofty reports no pictures at all). The bytes are dropped right away.
    let opts = ParseOptions::new();
    if let Ok(tf) = Probe::open(path).and_then(|p| p.options(opts).read()) {
        let mut secs = tf.properties().duration().as_secs();
        if secs == 0 && matches!(ext_of(path).as_str(), "m4a" | "mp4") {
            secs = sidx_duration(path).map_or(0, |d| d.round() as u64);
        }
        if secs > 0 {
            interval = Some(fmt_interval(secs));
        }
        if let Some(tag) = tf.primary_tag().or_else(|| tf.first_tag()) {
            if let Some(t) = tag.title().filter(|t| !t.trim().is_empty()) {
                name = t.trim().to_string();
            }
            if let Some(a) = tag.artist().filter(|a| !a.trim().is_empty()) {
                singer = a.trim().to_string();
            }
            if let Some(a) = tag.album() {
                album = a.trim().to_string();
            }
        }
        has_pic = tf.tags().iter().any(|t| t.picture_count() > 0);
    }
    let path_s = path.to_string_lossy().into_owned();
    let pic = has_pic || folder_cover(path).is_some();
    MusicInfo {
        id: format!("local_{}", lx_core::util::md5_hex(&path_s)),
        name,
        singer,
        source: "local".into(),
        interval,
        meta: MusicMeta {
            song_id: path_s.clone(),
            album_name: album,
            pic_url: pic.then(|| format!("localcover:{path_s}")),
            ..Default::default()
        },
    }
}

/// Fragmented MP4 (DASH audio, e.g. Bilibili downloads) carries no duration
/// in its moov box; its segment index (sidx) adds up to it.
fn sidx_duration(path: &Path) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut pos = 0u64;
    // Top-level boxes only; a global sidx sits between moov and the first moof.
    for _ in 0..32 {
        if pos + 8 > len {
            return None;
        }
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h).ok()?;
        let (mut size, mut hdr) = (u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64, 8u64);
        if size == 1 {
            let mut l = [0u8; 8];
            f.read_exact(&mut l).ok()?;
            (size, hdr) = (u64::from_be_bytes(l), 16);
        } else if size == 0 {
            size = len - pos;
        }
        if size < hdr {
            return None;
        }
        match &h[4..] {
            b"sidx" => {
                let mut b = vec![0u8; (size - hdr).min(1 << 20) as usize];
                f.read_exact(&mut b).ok()?;
                return parse_sidx(&b);
            }
            b"moof" | b"mdat" => return None,
            _ => pos += size,
        }
    }
    None
}

fn parse_sidx(b: &[u8]) -> Option<f64> {
    let be32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]));
    // version+flags, reference_ID, timescale, then the times (32 or 64 bit), reserved, count.
    let timescale = be32(8)? as f64;
    let mut i = 12 + if *b.first()? == 0 { 8 } else { 16 } + 2;
    let count = b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))? as usize;
    i += 2;
    let mut total = 0u64;
    for _ in 0..count {
        total += be32(i + 4)? as u64;
        i += 12;
    }
    (timescale > 0.0 && total > 0).then(|| total as f64 / timescale)
}

fn folder_cover(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "Cover.jpg", "Folder.jpg", "front.jpg"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
}

/// Embedded cover art, else cover.jpg / folder.jpg beside the file.
pub fn cover(path: &Path) -> Result<(Vec<u8>, String)> {
    if let Ok(tf) = Probe::open(path).and_then(|p| p.read()) {
        for tag in tf.tags() {
            if let Some(pic) = tag.pictures().first() {
                let mime = pic.mime_type().map(|m| m.as_str().to_string()).unwrap_or_else(|| "image/jpeg".into());
                return Ok((pic.data().to_vec(), mime));
            }
        }
    }
    let p = folder_cover(path).ok_or_else(|| anyhow!("没有封面"))?;
    let mime = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) { "image/png" } else { "image/jpeg" };
    Ok((std::fs::read(&p)?, mime.into()))
}

/// A `.lrc` beside the file (same name), else lyrics embedded in its tags.
pub fn lyric(path: &Path) -> LyricInfo {
    let lrc = path.with_extension("lrc");
    let text = std::fs::read(&lrc)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .or_else(|| {
            let tf = Probe::open(path).and_then(|p| p.read()).ok()?;
            tf.tags().iter().find_map(|t| t.get_string(ItemKey::Lyrics).map(str::to_string))
        })
        .unwrap_or_default();
    LyricInfo { lyric: text, ..Default::default() }
}

/// Writes title / artist / album into the file's tags. The edit goes to a copy
/// that then replaces the file, so a failure never leaves it half-written.
pub fn write_tags(path: &Path, name: &str, singer: &str, album: &str) -> Result<()> {
    if matches!(ext_of(path).as_str(), "m4a" | "mp4") && !fragments_relative(path)? {
        bail!("这个文件的结构不适合改标签（分片用的是绝对偏移），改了会损坏它");
    }
    let file_name = path.file_name().ok_or_else(|| anyhow!("无效的路径"))?.to_string_lossy();
    let tmp = path.with_file_name(format!(".{file_name}.lxedit"));
    std::fs::copy(path, &tmp).map_err(|e| anyhow!("无法写入这个文件夹：{e}"))?;
    let r = (|| -> Result<()> {
        let mut tf = Probe::open(&tmp)?.guess_file_type()?.read()?;
        let tt = tf.primary_tag_type();
        if tf.tag(tt).is_none() {
            tf.insert_tag(Tag::new(tt));
        }
        let tag = tf.tag_mut(tt).ok_or_else(|| anyhow!("这种格式不能写标签"))?;
        let set = |tag: &mut Tag, v: &str, put: fn(&mut Tag, String), del: fn(&mut Tag)| {
            if v.trim().is_empty() {
                del(tag)
            } else {
                put(tag, v.trim().to_string())
            }
        };
        set(tag, name, Tag::set_title, Tag::remove_title);
        set(tag, singer, Tag::set_artist, Tag::remove_artist);
        set(tag, album, Tag::set_album, Tag::remove_album);
        tf.save_to_path(&tmp, WriteOptions::default())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(|e| anyhow!("改不了标签：{e}"))
}

/// False when a fragmented MP4 addresses its data by absolute offset (tfhd
/// base-data-offset, or an mfra index): growing its tags would break it.
fn fragments_relative(path: &Path) -> Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut pos = 0u64;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos))?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h)?;
        let (mut size, mut hdr) = (u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64, 8u64);
        if size == 1 {
            let mut l = [0u8; 8];
            f.read_exact(&mut l)?;
            (size, hdr) = (u64::from_be_bytes(l), 16);
        } else if size == 0 {
            size = len - pos;
        }
        if size < hdr {
            return Ok(false);
        }
        match &h[4..] {
            b"mfra" => return Ok(false),
            b"moof" => {
                let mut b = vec![0u8; (size - hdr).min(1 << 20) as usize];
                f.read_exact(&mut b)?;
                return Ok(!moof_has_absolute_offset(&b));
            }
            _ => pos += size,
        }
    }
    Ok(true)
}

fn boxes(mut b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
        if size < 8 || size > b.len() {
            return None;
        }
        let (this, rest) = b.split_at(size);
        b = rest;
        Some((&this[4..8], &this[8..]))
    })
}

fn moof_has_absolute_offset(moof: &[u8]) -> bool {
    boxes(moof)
        .filter(|(t, _)| *t == b"traf")
        .any(|(_, traf)| boxes(traf).any(|(t, tfhd)| t == b"tfhd" && tfhd.len() >= 4 && tfhd[3] & 0x01 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ffmpeg(args: &[&str]) -> bool {
        std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().is_ok_and(|s| s.success())
    }

    /// Needs ffmpeg: `cargo test -p lx-service -- --ignored`.
    #[test]
    #[ignore]
    fn edits_tags_of_mp3_and_fragmented_m4a() {
        let dir = std::env::temp_dir().join(format!("lx-local-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mp3 = dir.join("歌手 - 歌.mp3");
        let m4a = dir.join("up - dash.m4a");
        let abs = dir.join("abs.m4a");
        let src = ["-f", "lavfi", "-i", "sine=frequency=440:duration=4"];
        assert!(ffmpeg(&[&src[..], &["-c:a", "libmp3lame", mp3.to_str().unwrap()]].concat()));
        let dash = "+frag_keyframe+empty_moov+default_base_moof+global_sidx+skip_trailer";
        assert!(ffmpeg(&[&src[..], &["-c:a", "aac", "-movflags", dash, "-frag_duration", "1000000", m4a.to_str().unwrap()]].concat()));
        assert!(ffmpeg(&[&src[..], &["-c:a", "aac", "-movflags", "+frag_keyframe+empty_moov", abs.to_str().unwrap()]].concat()));

        for p in [&mp3, &m4a] {
            write_tags(p, "新歌名", "新歌手", "新专辑").unwrap();
            let s = song_from(p);
            assert_eq!((s.name.as_str(), s.singer.as_str(), s.meta.album_name.as_str()), ("新歌名", "新歌手", "新专辑"));
            assert!(s.interval.is_some(), "still has a duration: {}", p.display());
            let ok = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(p)
                .args(["-map", "0:a", "-f", "null", "-"])
                .output()
                .unwrap();
            assert!(ok.status.success() && ok.stderr.is_empty(), "{}", String::from_utf8_lossy(&ok.stderr));
            // Clearing a field removes it; the file name is the fallback again.
            write_tags(p, "新歌名", "", "").unwrap();
            assert_eq!(song_from(p).meta.album_name, "");
        }
        assert!(write_tags(&abs, "x", "y", "z").is_err());

        // Embedded cover art is found (mp3 APIC, m4a covr); none means no picUrl.
        let jpg = dir.join("c.jpg");
        assert!(ffmpeg(&["-f", "lavfi", "-i", "color=red:s=64x64", "-frames:v", "1", jpg.to_str().unwrap()]));
        let art_mp3 = dir.join("art.mp3");
        let art_m4a = dir.join("art.m4a");
        for (out, codec) in [(&art_mp3, "libmp3lame"), (&art_m4a, "aac")] {
            assert!(ffmpeg(&[
                &src[..],
                &["-i", jpg.to_str().unwrap(), "-map", "0:a", "-map", "1:v", "-c:a", codec, "-c:v", "copy"],
                &["-disposition:v", "attached_pic", out.to_str().unwrap()],
            ]
            .concat()));
        }
        std::fs::remove_file(&jpg).unwrap();
        for p in [&art_mp3, &art_m4a] {
            let s = song_from(p);
            assert_eq!(s.meta.pic_url.as_deref(), Some(format!("localcover:{}", p.display()).as_str()), "{}", p.display());
            assert!(cover(p).is_ok_and(|(b, m)| !b.is_empty() && m.starts_with("image/")));
        }
        assert_eq!(song_from(&mp3).meta.pic_url, None);
        let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".lxedit")).collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
