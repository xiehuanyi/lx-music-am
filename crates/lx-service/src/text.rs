//! Lyrics in whatever encoding the file came with. Many `.lrc` files, and the
//! tags of older MP3s, are GBK rather than UTF-8.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, BIG5, EUC_JP, EUC_KR, GB18030, GBK, SHIFT_JIS};

const EAST_ASIAN: [&Encoding; 6] = [GBK, GB18030, BIG5, SHIFT_JIS, EUC_JP, EUC_KR];

/// Text of unknown encoding: by its byte order mark, else UTF-8, else a guess.
pub fn decode(b: &[u8]) -> String {
    if let Some((enc, _)) = Encoding::for_bom(b) {
        return enc.decode(b).0.into_owned();
    }
    let lossy = match std::str::from_utf8(b) {
        Ok(s) => return s.to_string(),
        Err(_) => String::from_utf8_lossy(b),
    };
    // UTF-8 with a few broken bytes (a cut-off file, say) is still UTF-8. Another
    // encoding read as UTF-8 is mostly replacement characters.
    let bad = lossy.chars().filter(|&c| c == '\u{fffd}').count();
    let good = lossy.chars().filter(|c| !c.is_ascii()).count() - bad;
    if bad * 8 <= good {
        return lossy.into_owned();
    }
    let enc = guess(b);
    // A line or two is too short to tell: take it for Chinese when it can be.
    // Chinese characters are pairs of high bytes, while accented letters mostly
    // stand alone between plain ones.
    let short = b.iter().filter(|c| !c.is_ascii()).count() < 32;
    let paired = || b.split(u8::is_ascii).all(|run| run.len() % 2 == 0);
    if (short || !EAST_ASIAN.contains(&enc)) && paired() {
        if let Some(t) = GB18030.decode_without_bom_handling_and_without_replacement(b) {
            return t.into_owned();
        }
    }
    enc.decode(b).0.into_owned()
}

/// Undoes GBK (or another East Asian encoding, or UTF-8) stored in a tag that
/// claims to be Latin-1: "Â¼ÒôÊ¦" is 录音师. Real Latin-1 text stays as it is.
pub fn fix_latin1(s: String) -> String {
    if s.is_ascii() {
        return s;
    }
    let Some(b) = s.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect::<Option<Vec<u8>>>() else {
        return s;
    };
    if let Ok(t) = std::str::from_utf8(&b) {
        return t.to_string();
    }
    let enc = guess(&b);
    if !EAST_ASIAN.contains(&enc) {
        return s;
    }
    match enc.decode_without_bom_handling_and_without_replacement(&b) {
        Some(t) => t.into_owned(),
        None => s,
    }
}

fn guess(b: &[u8]) -> &'static Encoding {
    let mut d = EncodingDetector::new(Iso2022JpDetection::Deny);
    d.feed(b, true);
    d.guess(None, Utf8Detection::Deny)
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::WINDOWS_1252;

    const ZH: &str = "[00:01.00]作词 Lyrics：王乙庆\r\n[00:05.20]录音师 Recording Engineer：李军@fugamusic\r\n[00:09.10]窗外是蓝星，盛世星河";
    const TW: &str = "[00:01.00]詞：林夕\n[00:05.20]還記得當天旅館的門牌\n[00:09.10]還留住笑著離開的神態";
    const JA: &str = "[00:01.00]夢ならばどれほどよかったでしょう\n[00:05.20]未だにあなたのことを夢にみる";
    const KO: &str = "[00:01.00]보고 싶다 이렇게 말하니까 더 보고 싶다\n[00:05.20]너희 사진을 보고 있어도";
    const FR: &str = "[00:01.00]Des yeux qui font baisser les miens\n[00:05.20]Un rire qui se perd sur sa bouche, voilà le portrait sans retouche\n[00:09.00]Où ça ? Là-bas, où l'été a été";
    const DE: &str = "[00:01.00]Ich hör dir zu, für dich allein\n[00:05.20]Schöne Grüße, süßes Mädchen, über die Brücke\n[00:09.00]Wir müssen nur wollen";

    #[test]
    fn decodes_each_encoding() {
        for (text, enc) in [(ZH, GBK), (TW, GBK), (TW, BIG5), (JA, SHIFT_JIS), (JA, EUC_JP), (KO, EUC_KR), (FR, WINDOWS_1252), (DE, WINDOWS_1252)] {
            let (b, _, lost) = enc.encode(text);
            assert!(!lost, "{}", enc.name());
            assert_eq!(decode(&b), text, "{}", enc.name());
        }
        // One short line is enough, as is a mostly-English file.
        for t in ["[00:01.00]晴天", "[00:01.00]Hello from the other side\n[00:05.00]你好"] {
            assert_eq!(decode(&GBK.encode(t).0), t);
        }
    }

    #[test]
    fn decodes_unicode() {
        assert_eq!(decode(ZH.as_bytes()), ZH);
        assert_eq!(decode(&[b"\xEF\xBB\xBF", ZH.as_bytes()].concat()), ZH);
        let le: Vec<u8> = "\u{feff}".encode_utf16().chain(ZH.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = "\u{feff}".encode_utf16().chain(ZH.encode_utf16()).flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&le), ZH);
        assert_eq!(decode(&be), ZH);
        // Cut off in the middle of the last character.
        let cut = decode(&ZH.as_bytes()[..ZH.len() - 1]);
        assert!(cut.starts_with("[00:01.00]作词") && cut.ends_with("盛世星\u{fffd}"), "{cut}");
        assert_eq!(decode(b""), "");
    }

    #[test]
    fn repairs_tags_that_claim_latin1() {
        let latin1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
        assert_eq!(fix_latin1("Â¼ÒôÊ¦".into()), "录音师");
        for (text, enc) in [(ZH, GBK), (TW, BIG5), (JA, SHIFT_JIS), (KO, EUC_KR)] {
            assert_eq!(fix_latin1(latin1(&enc.encode(text).0)), text, "{}", enc.name());
        }
        assert_eq!(fix_latin1(latin1(ZH.as_bytes())), ZH);
        for t in [ZH, FR, DE, "Beyoncé", "Björk", "Sigur Rós", "Motörhead", "Größe", "plain"] {
            assert_eq!(fix_latin1(t.into()), t);
        }
    }
}
