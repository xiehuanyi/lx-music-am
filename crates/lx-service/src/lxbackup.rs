//! Playlists out of an LX Music backup: a `.lxmc` file (gzipped JSON) or plain
//! JSON, from its "导出列表" / "导出所有数据" or a single list's "导出".

use lx_core::{anyhow, bail, MusicInfo, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;

const MAX_JSON: u64 = 256 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Backup {
    pub lists: Vec<BackupList>,
    /// Songs left out: LX's local files, and platforms this app does not have.
    pub skipped: usize,
}

#[derive(Debug, Serialize)]
pub struct BackupList {
    /// LX's id: `love`, `default` (试听列表) or one of the user's own.
    pub id: String,
    pub name: String,
    pub songs: Vec<MusicInfo>,
}

pub fn parse(file: &[u8]) -> Result<Backup> {
    let mut json = Vec::new();
    if file.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(file).take(MAX_JSON).read_to_end(&mut json).map_err(|e| anyhow!("备份文件已损坏：{e}"))?;
    } else {
        json.extend(file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file));
    }
    let bad = |_| anyhow!("这不是洛雪音乐的备份文件");
    let mut v: Value = serde_json::from_slice(&json).map_err(bad)?;
    // LX 1.14.0 serialized its exports twice.
    if let Value::String(s) = &v {
        v = serde_json::from_str(s).map_err(bad)?;
    }
    let lists = match v["type"].as_str().unwrap_or_default() {
        "playList_v2" => v["data"].take(),
        "allData_v2" => v["playList"].take(),
        "playListPart_v2" => Value::Array(vec![v["data"].take()]),
        "playList" | "playListPart" | "allData" | "defautlList" => bail!("这是洛雪 1.x 的旧版备份，请用洛雪 2.x 导入后重新导出"),
        "setting" | "setting_v2" => bail!("这是洛雪的设置备份，里面没有歌单"),
        _ => bail!("这不是洛雪音乐的备份文件"),
    };
    let Value::Array(lists) = lists else { bail!("备份文件里没有歌单") };

    let mut out = Backup { lists: Vec::new(), skipped: 0 };
    for mut l in lists {
        let Value::Array(songs) = l["list"].take() else { continue };
        let total = songs.len();
        let mut seen = HashSet::new();
        let songs: Vec<MusicInfo> = songs
            .into_iter()
            .filter_map(|s| MusicInfo::deserialize(s).ok())
            .filter(|s| crate::SOURCES.contains(&s.source.as_str()) && seen.insert(s.id.clone()))
            .collect();
        out.skipped += total - songs.len();
        if songs.is_empty() {
            continue;
        }
        let id = l["id"].as_str().unwrap_or_default().to_string();
        // LX stores a translation key as the name of its two built-in lists.
        let name = match (id.as_str(), l["name"].as_str().unwrap_or_default().trim()) {
            ("default", _) => "试听列表",
            ("love", _) => "我的收藏",
            (_, "") => "导入的歌单",
            (_, n) => n,
        };
        out.lists.push(BackupList { name: name.to_string(), id, songs });
    }
    if out.lists.is_empty() {
        bail!("备份文件里没有可以导入的歌曲");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn gz(v: &Value) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        std::io::Write::write_all(&mut e, v.to_string().as_bytes()).unwrap();
        e.finish().unwrap()
    }

    fn lists() -> Value {
        let kg = json!({ "id": "kg_1_ab", "name": "晴天", "singer": "周杰伦", "source": "kg", "interval": "04:29",
            "meta": { "songId": 1, "albumName": "叶惠美", "picUrl": null, "albumId": 960399, "hash": "ab",
                      "qualitys": [{ "type": "320k", "size": "10M", "hash": "cd" }], "_qualitys": { "320k": { "size": "10M", "hash": "cd" } } } });
        let local = json!({ "id": "/a.mp3", "name": "a", "singer": "", "source": "local", "interval": null,
            "meta": { "songId": "/a.mp3", "albumName": "", "filePath": "/a.mp3", "ext": "mp3" } });
        json!([
            { "id": "default", "name": "list__name_default", "list": [] },
            { "id": "love", "name": "list__name_love", "list": [kg, kg, local] },
            { "id": "userlist_1", "name": "跑步", "source": "wy", "sourceListId": "9", "locationUpdateTime": 1, "list": [kg] },
        ])
    }

    #[test]
    fn reads_every_export() {
        for (v, n) in [
            (json!({ "type": "playList_v2", "data": lists() }), 2),
            (json!({ "type": "allData_v2", "setting": { "a": 1 }, "playList": lists() }), 2),
            (json!({ "type": "playListPart_v2", "data": lists()[2] }), 1),
        ] {
            let twice = Value::String(v.to_string());
            for file in [gz(&v), v.to_string().into_bytes(), gz(&twice)] {
                let b = parse(&file).unwrap();
                assert_eq!(b.lists.len(), n);
                let last = b.lists.last().unwrap();
                assert_eq!((last.id.as_str(), last.name.as_str()), ("userlist_1", "跑步"));
                let s = &last.songs[0];
                assert_eq!((s.id.as_str(), s.meta.song_id.as_str(), s.meta.album_id.as_deref()), ("kg_1_ab", "1", Some("960399")));
                assert_eq!(s.meta._qualitys["320k"].hash.as_deref(), Some("cd"));
                if n == 2 {
                    // The repeated song and the local file are left out.
                    assert_eq!((b.lists[0].name.as_str(), b.lists[0].songs.len(), b.skipped), ("我的收藏", 1, 2));
                }
            }
        }
    }

    #[test]
    fn explains_what_it_cannot_read() {
        let err = |f: &[u8]| parse(f).unwrap_err().to_string();
        assert!(err(&gz(&json!({ "type": "playList", "data": [] }))).contains("旧版"));
        assert!(err(&gz(&json!({ "type": "setting_v2", "data": {} }))).contains("设置"));
        assert!(err(b"hello").contains("不是洛雪"));
        assert!(err(b"[1]").contains("不是洛雪"));
        assert!(err(&[0x1f, 0x8b, 1, 2]).contains("损坏"));
        assert!(err(&gz(&json!({ "type": "playList_v2", "data": [] }))).contains("没有"));
    }
}
