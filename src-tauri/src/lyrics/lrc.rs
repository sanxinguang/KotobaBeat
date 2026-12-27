use crate::models::{LyricLine, WordTiming};
use once_cell::sync::Lazy;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

static TIMESTAMP: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap());
static METADATA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[(ar|al|ti|by|offset|re|ve):").unwrap());

// Credits need a role followed by a colon, so ordinary lyrics cannot match.
static CREDIT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r"(?i)^[\s【\[(（]*(?:",
        r"(?:作|填|原)?[词詞詩](?:[/／・&、\s]*(?:作)?曲)?(?:[/／・&、\s]*[编編]曲)?",
        r"|(?:作|编|編|原)?曲|作\s+[词詞曲]|[编編]\s+曲",
        r"|制作人?|製作人?|监制|監製|出品人?|发行|發行|统筹|策划|混音师?|母带(?:工程师?|处理)?",
        r"|录音师?|錄音師?|和声|和聲|吉他|贝斯|鼓手?|键盘|钢琴|弦乐",
        r"|lyrics?(?:\s+by)?|lyricist|music(?:\s+by)?|composer|composed\s+by",
        r"|arrange[rd]?(?:\s+by)?|arrangement|produce[rd](?:\s+by)?",
        r"|mix(?:ed|ing)?(?:\s+(?:by|engineer))?|master(?:ed|ing)?(?:\s+(?:by|engineer))?",
        r"|vocals?|guitars?|bass|drums?|keyboards?|piano|strings",
        r")\s*[:：]"
    ))
    .unwrap()
});

/// Credits and "instrumental" placeholders are shown but are not lyrics: they
/// must not be translated or make two copies of one recording look different.
pub fn is_annotation(text: &str) -> bool {
    CREDIT.is_match(text)
        || text.contains("纯音乐，请欣赏")
        || text.contains("此歌曲为没有填词的纯音乐")
}

fn has_kana(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | '\u{ff66}'..='\u{ff9d}')
    })
}

/// Japanese lyrics practically always contain kana. Requiring a tenth of the
/// lines keeps mixed songs while ignoring a stray の in a Chinese one.
pub fn is_japanese(lines: &[LyricLine]) -> bool {
    let (mut total, mut kana) = (0, 0);
    for line in lines.iter().filter(|line| !is_annotation(&line.text)) {
        total += 1;
        kana += usize::from(has_kana(&line.text));
    }
    kana > 0 && kana * 10 >= total
}

pub fn parse_lrc(input: &str) -> Vec<LyricLine> {
    let mut parsed: Vec<(u64, String)> = Vec::new();
    let mut plain: Vec<String> = Vec::new();

    for raw in input.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || METADATA.is_match(&line.to_lowercase()) {
            continue;
        }

        let timestamps: Vec<u64> = TIMESTAMP
            .captures_iter(line)
            .filter_map(|capture| {
                let minutes = capture.get(1)?.as_str().parse::<u64>().ok()?;
                let seconds = capture.get(2)?.as_str().parse::<u64>().ok()?;
                let fraction = capture.get(3).map(|part| part.as_str()).unwrap_or("0");
                let millis = match fraction.len() {
                    1 => fraction.parse::<u64>().ok()? * 100,
                    2 => fraction.parse::<u64>().ok()? * 10,
                    _ => fraction.get(..3)?.parse::<u64>().ok()?,
                };
                Some(minutes * 60_000 + seconds * 1_000 + millis)
            })
            .collect();

        let text = TIMESTAMP.replace_all(line, "").trim().to_string();
        if timestamps.is_empty() {
            if !text.is_empty() {
                plain.push(text);
            }
        } else if !text.is_empty() {
            for timestamp in timestamps {
                parsed.push((timestamp, text.clone()));
            }
        }
    }

    let mut lines: Vec<LyricLine> = if parsed.is_empty() {
        plain
            .into_iter()
            .map(|text| LyricLine {
                id: String::new(),
                start_ms: None,
                end_ms: None,
                text,
                words: Vec::<WordTiming>::new(),
            })
            .collect()
    } else {
        parsed.sort_by_key(|(timestamp, _)| *timestamp);
        parsed
            .iter()
            .enumerate()
            .map(|(index, (timestamp, text))| LyricLine {
                id: String::new(),
                start_ms: Some(*timestamp),
                end_ms: parsed.get(index + 1).map(|next| next.0),
                text: text.clone(),
                words: Vec::new(),
            })
            .collect()
    };
    assign_stable_line_ids(&mut lines);
    lines
}

/// Content plus occurrence, not timestamps or a fresh UUID. Repeated choruses
/// remain separate lines while a rematch, retiming or unrelated insertion does
/// not invalidate all existing analyses.
pub fn assign_stable_line_ids(lines: &mut [LyricLine]) {
    let mut occurrences = HashMap::<String, usize>::new();
    for line in lines {
        let occurrence = occurrences.entry(line.text.clone()).or_default();
        let digest = format!("{:x}", Sha256::digest(line.text.as_bytes()));
        line.id = format!("line-v2-{}-{occurrence}", &digest[..32]);
        *occurrence += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_timestamps_and_fraction_precision() {
        let lines = parse_lrc("[00:01.2][00:03.45]君の声\n[00:05.678]聞こえる");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].start_ms, Some(1_200));
        assert_eq!(lines[1].start_ms, Some(3_450));
        assert_eq!(lines[2].start_ms, Some(5_678));
        assert_eq!(lines[0].text, "君の声");
    }

    #[test]
    fn credits_are_recognized_without_matching_lyrics() {
        for text in [
            "作词 : 甲",
            "作曲：乙",
            "词：甲",
            "编曲 : 丙",
            "作詞・作曲：丁",
            "词/曲：甲",
            "詩：甲",
            "Lyrics by: A",
            "Composer: B",
            "纯音乐，请欣赏",
        ] {
            assert!(is_annotation(text), "{text}");
        }
        for text in [
            "君の声",
            "曲がり角で",
            "詞を書く",
            "music in the night",
            "言った：さよなら",
        ] {
            assert!(!is_annotation(text), "{text}");
        }
    }

    #[test]
    fn only_japanese_lyrics_qualify_for_translation() {
        assert!(is_japanese(&parse_lrc(
            "作词 : 甲\n君の声\nBaby I love you"
        )));
        assert!(!is_japanese(&parse_lrc("作词 : あい\n你的声音\n我听见了")));
        assert!(!is_japanese(&parse_lrc("Hello\nfrom the other side")));
        let stray = (0..30)
            .map(|i| format!("第{i}句中文歌词"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!is_japanese(&parse_lrc(&format!("爱の歌\n{stray}"))));
        assert!(!is_japanese(&[]));
    }

    #[test]
    fn keeps_plain_lyrics_without_fake_timestamps() {
        let lines = parse_lrc("春が来る\n君に会える");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start_ms, None);
    }

    #[test]
    fn ids_are_stable_across_rematches_and_timestamp_corrections() {
        let first = parse_lrc("[00:01.00]君の声\n[00:03.00]聞こえる");
        let repeat = parse_lrc("[00:01.00]君の声\n[00:03.00]聞こえる");
        let retimed = parse_lrc("[00:02.00]君の声\n[00:04.00]聞こえる");
        let ids = |lines: &[LyricLine]| lines.iter().map(|l| l.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&first), ids(&repeat));
        assert_eq!(ids(&first), ids(&retimed));
    }

    #[test]
    fn duplicate_lines_are_distinct_and_insertions_do_not_renumber_other_text() {
        let original = parse_lrc("君の声\n聞こえる\n君の声");
        let inserted = parse_lrc("新しい行\n君の声\n聞こえる\n君の声");
        assert_ne!(original[0].id, original[2].id);
        for (old, new) in original.iter().zip(&inserted[1..]) {
            assert_eq!(old.id, new.id);
        }
    }
}
