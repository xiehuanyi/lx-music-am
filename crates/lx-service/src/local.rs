//! Local music: folders the user added, scanned for audio files.
//!
//! A local song is an ordinary `MusicInfo` with `source: "local"` and
//! `meta.songId` = its absolute path. Files are only ever read from inside the
//! added folders, and `<audio>` gets them through the loopback server by a
//! random per-run token, never by path, so another page on this machine
//! cannot ask that server for arbitrary files.

use lofty::config::{ParseOptions, WriteOptions};
use lofty::picture::{Picture, PictureType};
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

    /// `path` if it is an existing file inside one of the added folders.
    pub fn allowed(&self, path: &str) -> Result<PathBuf> {
        let p = canon(path).map_err(|_| anyhow!("本地文件不存在：{path}"))?;
        if !p.is_file() || !self.dirs.lock().unwrap().iter().any(|d| p.starts_with(d)) {
            bail!("不在本地音乐文件夹里：{path}");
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
        .map(|b| crate::text::decode(&b))
        .or_else(|| {
            let tf = Probe::open(path).and_then(|p| p.read()).ok()?;
            let text = tf.tags().iter().find_map(|t| t.get_string(ItemKey::Lyrics).or_else(|| t.get_string(ItemKey::UnsyncLyrics)))?;
            Some(crate::text::fix_latin1(text.to_string()))
        })
        .unwrap_or_default();
    LyricInfo { lyric: text, ..Default::default() }
}

/// Writes title / artist / album into the file's tags. The edit goes to a copy
/// that then replaces the file, so a failure never leaves it half-written.
pub fn write_tags(path: &Path, name: &str, singer: &str, album: &str) -> Result<()> {
    edit_tag(path, |tag| set_basics(tag, name, singer, album))
}

/// Tags a finished download: title / artist / album, cover art and lyrics.
pub fn tag_download(path: &Path, song: &MusicInfo, cover: Option<Vec<u8>>, lyric: &str) -> Result<()> {
    let picture = cover.and_then(|b| {
        let mut p = Picture::from_reader(&mut b.as_slice()).ok()?;
        p.set_pic_type(PictureType::CoverFront);
        Some(p)
    });
    edit_tag(path, |tag| {
        set_basics(tag, &song.name, &song.singer, &song.meta.album_name);
        if let Some(p) = picture {
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(p);
        }
        // MP3 tags only know the "unsynchronised" field; players look for LRC there.
        if !lyric.trim().is_empty() && !tag.insert_text(ItemKey::Lyrics, lyric.to_string()) {
            tag.insert_text(ItemKey::UnsyncLyrics, lyric.to_string());
        }
    })
}

fn set_basics(tag: &mut Tag, name: &str, singer: &str, album: &str) {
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
}

fn is_mp4(path: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b[4..] == b"ftyp"
}

fn edit_tag(path: &Path, change: impl FnOnce(&mut Tag)) -> Result<()> {
    if is_mp4(path) && !fragments_relative(path)? {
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
        change(tag);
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

    #[test]
    fn reads_gbk_lyrics() {
        let dir = std::env::temp_dir().join(format!("lx-local-gbk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let want = "[00:05.00]录音师 Recording Engineer：李军\n[00:09.00]窗外是蓝星";
        let gbk = encoding_rs::GBK.encode(want).0.into_owned();
        // ID3v2.3 with a USLT frame: Latin-1 flag, language, empty description,
        // then the GBK bytes. Followed by silent MPEG frames.
        let body = [b"\0chi\0", &gbk[..]].concat();
        let frame = [b"USLT", &(body.len() as u32).to_be_bytes()[..], &[0, 0], &body].concat();
        let n = frame.len() as u32;
        let size = [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f];
        let mut mp3 = [b"ID3\x03\0\0", &size[..], &frame].concat();
        for _ in 0..20 {
            mp3.extend([0xFF, 0xFB, 0x90, 0x00]);
            mp3.extend([0; 413]);
        }
        let path = dir.join("歌.mp3");
        std::fs::write(&path, mp3).unwrap();
        assert_eq!(lyric(&path).lyric, want, "embedded");
        std::fs::write(dir.join("歌.lrc"), encoding_rs::GBK.encode("[00:01.00]旁边的歌词").0).unwrap();
        assert_eq!(lyric(&path).lyric, "[00:01.00]旁边的歌词", "beside the file");
        let _ = std::fs::remove_dir_all(&dir);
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
        // Downloads: cover and lyrics go into every format, and it still decodes.
        let art = std::fs::read(&jpg).unwrap();
        for (file, codec) in [("d.mp3", "libmp3lame"), ("d.m4a", "aac"), ("d.flac", "flac")] {
            let p = dir.join(file);
            assert!(ffmpeg(&[&src[..], &["-c:a", codec, p.to_str().unwrap()]].concat()));
            // Tagged under its temporary name, as in a download.
            let tmp = dir.join(".x.part");
            std::fs::rename(&p, &tmp).unwrap();
            let mut song = MusicInfo::online("tx", "1", "歌", "歌手");
            song.meta.album_name = "专辑".into();
            tag_download(&tmp, &song, Some(art.clone()), "[00:01.00]词").unwrap();
            std::fs::rename(&tmp, &p).unwrap();
            let s = song_from(&p);
            assert_eq!((s.name.as_str(), s.singer.as_str(), s.meta.album_name.as_str()), ("歌", "歌手", "专辑"));
            assert_eq!(cover(&p).unwrap().0, art, "{file}");
            assert_eq!(lyric(&p).lyric, "[00:01.00]词", "{file}");
            assert!(ffmpeg(&["-i", p.to_str().unwrap(), "-map", "0:a", "-f", "null", "-"]), "{file} decodes");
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
