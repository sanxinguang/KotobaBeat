use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppPhase {
    #[default]
    NoSession,
    Identifying,
    ResolvingLyrics,
    CandidateRequired,
    Analyzing,
    Ready,
    LyricsOnly,
    Error,
}

/// Optional annotation fields come from a language model. A null, missing or
/// mistyped one degrades to its default instead of rejecting the whole line.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Like [`lenient`], but keeps the valid items of a partially malformed list.
fn lenient_list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let items = match Value::deserialize(deserializer)? {
        Value::Array(items) => items,
        single @ (Value::String(_) | Value::Object(_)) => vec![single],
        _ => Vec::new(),
    };
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackCapabilities {
    pub can_play_pause: bool,
    pub can_skip_next: bool,
    pub can_skip_previous: bool,
    pub can_seek: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub source_app: String,
    pub title: String,
    pub artist: String,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub session_id: String,
    pub source_app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub sampled_at_ms: i64,
    pub playback_rate: f64,
    pub status: String,
    /// Large; the UI fetches it once per `cover_key` instead of on every update.
    #[serde(skip)]
    pub thumbnail_data_url: Option<String>,
    #[serde(default)]
    pub cover_key: Option<String>,
    pub timeline_available: bool,
    pub position_estimated: bool,
    pub capabilities: PlaybackCapabilities,
}

impl MediaState {
    pub fn track_signature(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.source_app,
            normalize_key(&self.title),
            normalize_key(&self.artist),
            normalize_key(&self.album)
        )
    }

    pub fn same_track_as(&self, other: &Self) -> bool {
        let artist = normalize_key(&self.artist);
        let other_artist = normalize_key(&other.artist);
        let album = normalize_key(&self.album);
        let other_album = normalize_key(&other.album);
        self.source_app == other.source_app
            && normalize_key(&self.title) == normalize_key(&other.title)
            && (artist.is_empty() || other_artist.is_empty() || artist == other_artist)
            && (album.is_empty() || other_album.is_empty() || album == other_album)
            && (self.duration_ms == 0
                || other.duration_ms == 0
                || self.duration_ms.abs_diff(other.duration_ms) <= 8_000)
    }

    pub fn refresh_cover_key(&mut self) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        self.cover_key = self.thumbnail_data_url.as_ref().map(|cover| {
            let mut hasher = DefaultHasher::new();
            cover.hash(&mut hasher);
            format!("{:016x}", hasher.finish())
        });
    }

    /// Whether the UI, extrapolating from `sent` by itself, would now be wrong.
    pub fn needs_update_from(&self, sent: &Self) -> bool {
        const MAX_DRIFT_MS: u64 = 60;
        if self.source_app != sent.source_app
            || self.title != sent.title
            || self.artist != sent.artist
            || self.album != sent.album
            || self.duration_ms != sent.duration_ms
            || self.playback_rate != sent.playback_rate
            || self.status != sent.status
            || self.cover_key != sent.cover_key
            || self.timeline_available != sent.timeline_available
            || self.position_estimated != sent.position_estimated
            || self.capabilities != sent.capabilities
        {
            return true;
        }
        let elapsed = if sent.status == "playing" {
            let wall = self.sampled_at_ms.saturating_sub(sent.sampled_at_ms).max(0);
            (wall as f64 * sent.playback_rate).round() as u64
        } else {
            0
        };
        let mut expected = sent.position_ms.saturating_add(elapsed);
        if sent.duration_ms > 0 {
            expected = expected.min(sent.duration_ms);
        }
        expected.abs_diff(self.position_ms) > MAX_DRIFT_MS
    }
}

fn normalize_key(value: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    value
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackIdentity {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub duration_ms: u64,
    pub normalized_title: String,
    pub normalized_artist: String,
    pub normalized_album: String,
    pub versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WordTiming {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub id: String,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<WordTiming>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncType {
    Word,
    Line,
    #[default]
    Plain,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScoreBreakdown {
    pub title: f64,
    pub artist: f64,
    pub duration: f64,
    pub album: f64,
    pub source_affinity: f64,
    pub sync_quality: f64,
    pub penalties: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LyricCandidate {
    pub candidate_id: String,
    pub provider: String,
    pub provider_track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub instrumental: bool,
    pub sync_type: SyncType,
    /// Needed to apply a choice, never to display one.
    #[serde(default, skip_serializing)]
    pub lines: Vec<LyricLine>,
    pub score: f64,
    pub score_breakdown: ScoreBreakdown,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LyricsDocument {
    pub cache_key: String,
    pub track: TrackIdentity,
    pub provider: String,
    pub provider_track_id: String,
    pub sync_type: SyncType,
    pub instrumental: bool,
    pub offset_ms: i64,
    pub lines: Vec<LyricLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GrammarPoint {
    #[serde(deserialize_with = "lenient")]
    pub surface: String,
    #[serde(deserialize_with = "lenient")]
    pub pattern: String,
    #[serde(deserialize_with = "lenient")]
    pub level: String,
    #[serde(deserialize_with = "lenient")]
    pub meaning_zh: String,
    #[serde(deserialize_with = "lenient")]
    pub explanation_zh: String,
    #[serde(deserialize_with = "lenient")]
    pub conjugation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct VocabularyItem {
    /// Dictionary form, as a learner would look it up.
    #[serde(deserialize_with = "lenient")]
    pub word: String,
    #[serde(deserialize_with = "lenient")]
    pub reading: String,
    #[serde(deserialize_with = "lenient")]
    pub part_of_speech: String,
    #[serde(deserialize_with = "lenient")]
    pub level: String,
    #[serde(deserialize_with = "lenient")]
    pub meaning_zh: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RubySegment {
    pub text: String,
    pub reading: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LineAnalysis {
    pub line_id: String,
    pub translation_zh: String,
    #[serde(default, deserialize_with = "lenient")]
    pub reading: String,
    #[serde(default)]
    pub furigana: Vec<RubySegment>,
    #[serde(default, deserialize_with = "lenient")]
    pub literal_structure: String,
    #[serde(default, deserialize_with = "lenient_list")]
    pub grammar_points: Vec<GrammarPoint>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub vocabulary: Vec<VocabularyItem>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub omitted_elements: Vec<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub nuance: String,
    /// Written by an older prompt: shown until its replacement arrives.
    #[serde(skip)]
    pub outdated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PublicSettings {
    pub deepseek_model: String,
    pub learning_level: String,
    pub reduce_motion: bool,
    pub ambient_motion_enabled: bool,
    pub lyrics_furigana_enabled: bool,
    pub mini_always_on_top: bool,
    pub monitoring_enabled: bool,
    pub experimental_netease: bool,
    pub experimental_qq: bool,
    pub provider_contact: String,
    pub has_api_key: bool,
}

impl Default for PublicSettings {
    fn default() -> Self {
        Self {
            deepseek_model: "deepseek-v4-flash".into(),
            learning_level: "N4-N2".into(),
            reduce_motion: false,
            ambient_motion_enabled: true,
            lyrics_furigana_enabled: false,
            mini_always_on_top: true,
            monitoring_enabled: true,
            experimental_netease: true,
            experimental_qq: true,
            provider_contact: String::new(),
            has_api_key: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub phase: AppPhase,
    pub media: Option<MediaState>,
    pub sessions: Vec<SessionSummary>,
    pub lyrics: Option<LyricsDocument>,
    pub candidates: Vec<LyricCandidate>,
    pub analyses: HashMap<String, LineAnalysis>,
    pub settings: PublicSettings,
    pub message: Option<String>,
    pub generation: u64,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub selected_source: Option<String>,
    #[serde(default)]
    pub notices: Vec<String>,
    /// Lyrics are not Japanese, so nothing was sent to the paid service.
    #[serde(default)]
    pub analysis_skipped: bool,
    /// Document, model and level that `analyses` was loaded for.
    #[serde(skip)]
    pub analyses_profile: Option<(String, String, String)>,
}

/// Small playback correction; everything else in the UI state is unchanged.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTick {
    pub generation: u64,
    pub revision: u64,
    pub media: MediaState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub deepseek_model: Option<String>,
    pub learning_level: Option<String>,
    pub reduce_motion: Option<bool>,
    pub ambient_motion_enabled: Option<bool>,
    pub lyrics_furigana_enabled: Option<bool>,
    pub mini_always_on_top: Option<bool>,
    pub monitoring_enabled: Option<bool>,
    pub experimental_netease: Option<bool>,
    pub experimental_qq: Option<bool>,
    pub provider_contact: Option<String>,
}

#[cfg(test)]
mod publishing_tests {
    use super::{AppSnapshot, LyricCandidate, LyricLine, MediaState};

    fn playing(position_ms: u64, sampled_at_ms: i64) -> MediaState {
        MediaState {
            status: "playing".into(),
            playback_rate: 1.0,
            duration_ms: 200_000,
            position_ms,
            sampled_at_ms,
            ..Default::default()
        }
    }

    #[test]
    fn steady_playback_and_pause_are_silent_but_seeks_and_state_changes_are_not() {
        let sent = playing(10_000, 1_000);
        assert!(!playing(10_800, 1_800).needs_update_from(&sent));
        assert!(playing(60_000, 1_800).needs_update_from(&sent));
        let mut paused = playing(10_800, 1_800);
        paused.status = "paused".into();
        assert!(paused.needs_update_from(&sent));
        let mut later = paused.clone();
        later.sampled_at_ms += 60_000;
        assert!(!later.needs_update_from(&paused));
        let mut cover = playing(10_800, 1_800);
        cover.thumbnail_data_url = Some("data:image/png;base64,AA==".into());
        cover.refresh_cover_key();
        assert!(cover.needs_update_from(&sent));
    }

    #[test]
    fn snapshots_carry_neither_cover_bytes_nor_candidate_lyrics() {
        let mut media = playing(0, 0);
        media.thumbnail_data_url = Some("COVER-BYTES".into());
        media.refresh_cover_key();
        let snapshot = AppSnapshot {
            media: Some(media),
            candidates: vec![LyricCandidate {
                lines: vec![LyricLine {
                    text: "CANDIDATE-LYRIC".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(!json.contains("COVER-BYTES") && !json.contains("CANDIDATE-LYRIC"));
        assert!(json.contains("coverKey"));
    }
}

#[cfg(test)]
mod settings_tests {
    use super::PublicSettings;

    #[test]
    fn older_saved_settings_enable_ambient_motion_by_default() {
        let json = r#"{
            "deepseekModel":"deepseek-v4-flash",
            "learningLevel":"N4-N2",
            "reduceMotion":false,
            "miniAlwaysOnTop":true,
            "monitoringEnabled":true,
            "experimentalNetease":true,
            "experimentalQq":true,
            "hasApiKey":false
        }"#;

        let settings: PublicSettings = serde_json::from_str(json).unwrap();

        assert!(settings.ambient_motion_enabled);
        assert!(!settings.lyrics_furigana_enabled);
        let enabled = PublicSettings {
            lyrics_furigana_enabled: true,
            ..settings
        };
        let restored: PublicSettings =
            serde_json::from_str(&serde_json::to_string(&enabled).unwrap()).unwrap();
        assert!(restored.lyrics_furigana_enabled);
    }
}
