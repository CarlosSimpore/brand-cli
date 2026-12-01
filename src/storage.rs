use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::templates::{DEFAULT_CONTEXT_MD, DEFAULT_MEDIA_JSON, DEFAULT_RULES_MD, DEFAULT_WATCH_MD};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Pillar {
    Edu,
    Story,
    Spotlight,
    Vision,
    Coulisses,
}

impl Pillar {
    pub fn as_str(self) -> &'static str {
        match self {
            Pillar::Edu => "edu",
            Pillar::Story => "story",
            Pillar::Spotlight => "spotlight",
            Pillar::Vision => "vision",
            Pillar::Coulisses => "coulisses",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Pillar::Edu => "Éducatif",
            Pillar::Story => "Storytelling terrain",
            Pillar::Spotlight => "Coup de projecteur",
            Pillar::Vision => "Vision & prise de position",
            Pillar::Coulisses => "Coulisses d'architecture",
        }
    }
}

impl fmt::Display for Pillar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Pillar {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "edu" => Ok(Pillar::Edu),
            "story" => Ok(Pillar::Story),
            "spotlight" => Ok(Pillar::Spotlight),
            "vision" => Ok(Pillar::Vision),
            "coulisses" => Ok(Pillar::Coulisses),
            other => bail!(
                "Pilier invalide '{}'. Valeurs attendues : edu, story, spotlight, vision, coulisses.",
                other
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdeaStatus {
    Pending,
    Drafted,
    Published,
}

impl IdeaStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            IdeaStatus::Pending => "pending",
            IdeaStatus::Drafted => "drafted",
            IdeaStatus::Published => "published",
        }
    }
}

impl fmt::Display for IdeaStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Idea {
    pub id: String,
    pub created_at: String,
    pub pillar: Pillar,
    pub hook: String,
    pub angle: String,
    #[serde(default)]
    pub notes: String,
    pub status: IdeaStatus,
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaProvider {
    Omniroute,
    Claude,
    Agy,
}

impl MediaProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaProvider::Omniroute => "omniroute",
            MediaProvider::Claude => "claude",
            MediaProvider::Agy => "agy",
        }
    }
}

impl fmt::Display for MediaProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn default_legacy_provider() -> MediaProvider {
    MediaProvider::Agy
}

fn default_omniroute_endpoint() -> String {
    "/v1/images/generations".to_string()
}

fn default_api_key_env() -> Option<String> {
    Some("ANTHROPIC_AUTH_TOKEN".to_string())
}

fn default_claude_settings_path() -> Option<String> {
    Some("~/.claude/settings.json".to_string())
}

fn default_omniroute_model() -> String {
    "antigravity/gemini-3.1-flash-image".to_string()
}

fn default_agy_command() -> String {
    "agy".to_string()
}

fn default_curl_command() -> String {
    "curl".to_string()
}

fn default_subagent_model() -> String {
    "inherit".to_string()
}

fn default_timeout_secs() -> u64 {
    180
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaConfig {
    #[serde(default = "default_legacy_provider")]
    pub provider: MediaProvider,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default = "default_omniroute_endpoint")]
    pub endpoint: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default = "default_api_key_env")]
    pub api_key_env: Option<String>,
    #[serde(default = "default_claude_settings_path")]
    pub claude_settings_path: Option<String>,
    #[serde(default = "default_omniroute_model")]
    pub model: String,
    #[serde(default = "default_agy_command")]
    pub command: String,
    #[serde(default)]
    pub agy_model: Option<String>,
    #[serde(default = "default_subagent_model")]
    pub subagent_model: String,
    #[serde(default)]
    pub extra_args: Vec<String>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub claude_mcp_tool: Option<String>,
    #[serde(default = "default_curl_command")]
    pub curl_command: String,
}

impl MediaConfig {
    pub fn effective_agy_model(&self) -> &str {
        self.agy_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.model.trim())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetPlatform {
    Linkedin,
    Facebook,
    #[serde(rename = "linkedin+facebook")]
    LinkedinFacebook,
    TiktokMontage,
}

impl AssetPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            AssetPlatform::Linkedin => "linkedin",
            AssetPlatform::Facebook => "facebook",
            AssetPlatform::LinkedinFacebook => "linkedin+facebook",
            AssetPlatform::TiktokMontage => "tiktok_montage",
        }
    }

    pub fn includes_linkedin(self) -> bool {
        matches!(self, AssetPlatform::Linkedin | AssetPlatform::LinkedinFacebook)
    }

    pub fn includes_facebook(self) -> bool {
        matches!(self, AssetPlatform::Facebook | AssetPlatform::LinkedinFacebook)
    }
}

impl fmt::Display for AssetPlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetRenderStatus {
    Pending,
    Ok,
    Error,
}

impl AssetRenderStatus {
    pub fn display_label(self) -> &'static str {
        match self {
            AssetRenderStatus::Pending => "En attente",
            AssetRenderStatus::Ok => "OK",
            AssetRenderStatus::Error => "Erreur",
        }
    }
}

fn default_asset_status() -> AssetRenderStatus {
    AssetRenderStatus::Pending
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManifestAsset {
    pub filename: String,
    pub platform: AssetPlatform,
    pub placement: String,
    pub aspect_ratio: String,
    pub prompt: String,
    #[serde(default = "default_asset_status")]
    pub status: AssetRenderStatus,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TikTokSegment {
    pub time_range: String,
    #[serde(default)]
    pub label: String,
    pub spoken_text: String,
    #[serde(default)]
    pub visual_cue: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftManifest {
    pub created_at: String,
    pub date: String,
    #[serde(default)]
    pub idea_id: Option<String>,
    #[serde(default)]
    pub pillar: Option<Pillar>,
    pub hook: String,
    #[serde(default)]
    pub source_url: Option<String>,
    pub linkedin_post: String,
    pub facebook_post: String,
    pub tiktok_script: Vec<TikTokSegment>,
    pub assets: Vec<ManifestAsset>,
}

#[derive(Debug, Clone)]
pub struct BrandPaths {
    pub root: PathBuf,
    pub context: PathBuf,
    pub rules: PathBuf,
    pub watch: PathBuf,
    pub media: PathBuf,
    pub ideas: PathBuf,
    pub drafts_dir: PathBuf,
}

impl BrandPaths {
    pub fn default_home() -> Result<Self> {
        let home = dirs::home_dir()
            .context("Impossible de déterminer le répertoire personnel (HOME)")?;
        Ok(Self::from_root(home.join(".brand-cli")))
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            context: root.join("context.md"),
            rules: root.join("rules.md"),
            watch: root.join("watch.md"),
            media: root.join("media.json"),
            ideas: root.join("ideas.jsonl"),
            drafts_dir: root.join("drafts"),
            root,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct InitReport {
    pub created_files: Vec<PathBuf>,
    pub overwritten_files: Vec<PathBuf>,
    pub kept_files: Vec<PathBuf>,
}

pub fn init_workspace(paths: &BrandPaths, force: bool) -> Result<InitReport> {
    fs::create_dir_all(&paths.root)
        .with_context(|| format!("Impossible de créer {}", paths.root.display()))?;
    fs::create_dir_all(&paths.drafts_dir)
        .with_context(|| format!("Impossible de créer {}", paths.drafts_dir.display()))?;

    let mut report = InitReport::default();

    write_template_file(&paths.context, DEFAULT_CONTEXT_MD, force, &mut report)?;
    write_template_file(&paths.rules, DEFAULT_RULES_MD, force, &mut report)?;
    write_template_file(&paths.watch, DEFAULT_WATCH_MD, force, &mut report)?;
    write_template_file(&paths.media, DEFAULT_MEDIA_JSON, force, &mut report)?;

    if !paths.ideas.exists() {
        fs::write(&paths.ideas, "")
            .with_context(|| format!("Impossible de créer {}", paths.ideas.display()))?;
        report.created_files.push(paths.ideas.clone());
    } else {
        report.kept_files.push(paths.ideas.clone());
    }

    Ok(report)
}

fn write_template_file(
    path: &Path,
    content: &str,
    force: bool,
    report: &mut InitReport,
) -> Result<()> {
    let existed = path.exists();
    if existed && !force {
        report.kept_files.push(path.to_path_buf());
        return Ok(());
    }

    fs::write(path, content)
        .with_context(|| format!("Impossible d'écrire {}", path.display()))?;

    if existed {
        report.overwritten_files.push(path.to_path_buf());
    } else {
        report.created_files.push(path.to_path_buf());
    }
    Ok(())
}

pub fn ensure_initialized(paths: &BrandPaths) -> Result<bool> {
    let first_time = !paths.root.exists();
    if first_time
        || !paths.drafts_dir.exists()
        || !paths.context.exists()
        || !paths.rules.exists()
        || !paths.watch.exists()
        || !paths.media.exists()
        || !paths.ideas.exists()
    {
        init_workspace(paths, false)?;
    }
    Ok(first_time)
}

pub fn load_media_config(path: &Path) -> Result<MediaConfig> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Impossible de lire la configuration média {}", path.display()))?;
    let cfg: MediaConfig = serde_json::from_str(&raw)
        .with_context(|| format!("Configuration JSON invalide dans {}", path.display()))?;
    match cfg.provider {
        MediaProvider::Omniroute => {
            if cfg.model.trim().is_empty() {
                bail!("Champ 'model' vide dans {}", path.display());
            }
            if cfg.curl_command.trim().is_empty() {
                bail!("Champ 'curl_command' vide dans {}", path.display());
            }
        }
        MediaProvider::Agy => {
            if cfg.command.trim().is_empty() {
                bail!("Champ 'command' vide dans {}", path.display());
            }
            if cfg.effective_agy_model().is_empty() {
                bail!("Champ 'agy_model' / 'model' vide dans {}", path.display());
            }
        }
        MediaProvider::Claude => {}
    }
    Ok(cfg)
}

pub fn save_manifest(draft_dir: &Path, manifest: &DraftManifest) -> Result<PathBuf> {
    fs::create_dir_all(draft_dir)
        .with_context(|| format!("Impossible de créer {}", draft_dir.display()))?;
    let manifest_path = draft_dir.join("manifest.json");
    let json = serde_json::to_string_pretty(manifest)
        .context("Impossible de sérialiser manifest.json")?;
    fs::write(&manifest_path, format!("{}\n", json))
        .with_context(|| format!("Impossible d'écrire {}", manifest_path.display()))?;
    Ok(manifest_path)
}

pub fn load_manifest(draft_dir: &Path) -> Result<DraftManifest> {
    let manifest_path = draft_dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path).with_context(|| {
        format!(
            "Impossible de lire {} (vérifiez que le dossier draft existe et contient manifest.json)",
            manifest_path.display()
        )
    })?;
    let manifest: DraftManifest = serde_json::from_str(&raw)
        .with_context(|| format!("manifest.json invalide dans {}", manifest_path.display()))?;
    Ok(manifest)
}

pub fn sanitize_asset_filename(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Nom de fichier d'asset vide");
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        bail!("Nom de fichier d'asset non autorisé : '{}'", trimmed);
    }
    Ok(trimmed.to_string())
}

pub fn load_ideas(path: &Path) -> Result<Vec<Idea>> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let raw = fs::read_to_string(path)
        .with_context(|| format!("Impossible de lire {}", path.display()))?;

    let mut ideas = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let idea: Idea = serde_json::from_str(trimmed).with_context(|| {
            format!("Ligne {} invalide dans {}", idx + 1, path.display())
        })?;
        ideas.push(idea);
    }

    Ok(ideas)
}

pub fn append_idea(path: &Path, idea: &Idea) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Impossible de créer {}", parent.display()))?;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .with_context(|| format!("Impossible d'ouvrir {}", path.display()))?;

    let len = file.metadata()?.len();
    if len > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0u8; 1];
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            file.write_all(b"\n")?;
        }
    }

    let json = serde_json::to_string(idea).context("Sérialisation JSON de l'idée impossible")?;
    writeln!(file, "{}", json)
        .with_context(|| format!("Impossible d'écrire dans {}", path.display()))?;
    file.flush()?;
    Ok(())
}

pub fn save_ideas(path: &Path, ideas: &[Idea]) -> Result<()> {
    let parent = path
        .parent()
        .context("Chemin de ideas.jsonl invalide (pas de dossier parent)")?;
    fs::create_dir_all(parent)?;

    let tmp_path = parent.join(".ideas.jsonl.tmp");
    {
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp_path)
            .with_context(|| format!("Impossible de créer {}", tmp_path.display()))?;

        for idea in ideas {
            let line = serde_json::to_string(idea)?;
            writeln!(file, "{}", line)?;
        }
        file.flush()?;
    }

    fs::rename(&tmp_path, path).with_context(|| {
        format!(
            "Impossible de remplacer {} par {}",
            path.display(),
            tmp_path.display()
        )
    })?;
    Ok(())
}

pub fn update_idea_status(path: &Path, id: &str, new_status: IdeaStatus) -> Result<Idea> {
    let mut ideas = load_ideas(path)?;
    let target = id.trim();

    let Some(idea) = ideas.iter_mut().find(|item| item.id == target) else {
        bail!("Idée introuvable : {}", target);
    };

    idea.status = new_status;
    let updated = idea.clone();
    save_ideas(path, &ideas)?;
    Ok(updated)
}

pub fn next_idea_id(existing: &[Idea], date: NaiveDate) -> String {
    let prefix = format!("id_{}_", date.format("%Y%m%d"));
    let max_seq = existing
        .iter()
        .filter_map(|idea| idea.id.strip_prefix(&prefix))
        .filter_map(|suffix| suffix.parse::<u32>().ok())
        .max()
        .unwrap_or(0);

    format!("{}{:02}", prefix, max_seq + 1)
}

pub fn read_ideas_fingerprint(path: &Path) -> Result<Vec<u8>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    fs::read(path).with_context(|| format!("Impossible de lire {}", path.display()))
}

pub fn recent_draft_pillars(
    drafts_dir: &Path,
    ideas: &[Idea],
    limit: usize,
) -> Result<Vec<Pillar>> {
    if !drafts_dir.exists() || limit == 0 {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(drafts_dir)
        .with_context(|| format!("Impossible de lire {}", drafts_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        let is_draft_dir = path.is_dir();
        let is_legacy_md = path.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("md");

        if is_draft_dir || is_legacy_md {
            let entry_name = entry.file_name().to_string_lossy().into_owned();
            entries.push((entry_name, path, is_draft_dir));
        }
    }

    entries.sort_by(|a, b| b.0.cmp(&a.0));

    let mut pillars = Vec::new();
    for (entry_name, path, is_dir) in entries {
        if pillars.len() >= limit {
            break;
        }
        let resolved = if is_dir {
            resolve_dir_draft_pillar(&entry_name, &path, ideas)
        } else {
            resolve_legacy_md_pillar(&entry_name, &path, ideas)
        };
        if let Some(pillar) = resolved {
            pillars.push(pillar);
        }
    }

    Ok(pillars)
}

fn resolve_dir_draft_pillar(dir_name: &str, dir_path: &Path, ideas: &[Idea]) -> Option<Pillar> {
    if let Ok(manifest) = load_manifest(dir_path)
        && let Some(pillar) = manifest.pillar
    {
        return Some(pillar);
    }

    if let Some(id) = extract_id_from_draft_name(dir_name)
        && let Some(idea) = ideas.iter().find(|item| item.id == id)
    {
        return Some(idea.pillar);
    }

    let post_md = dir_path.join("post.md");
    if post_md.is_file() {
        return parse_pillar_from_markdown_header(&post_md);
    }

    None
}

fn resolve_legacy_md_pillar(file_name: &str, path: &Path, ideas: &[Idea]) -> Option<Pillar> {
    let stem = file_name.strip_suffix(".md")?;
    if let Some(id) = extract_id_from_draft_name(stem)
        && let Some(idea) = ideas.iter().find(|item| item.id == id)
    {
        return Some(idea.pillar);
    }

    parse_pillar_from_markdown_header(path)
}

fn parse_pillar_from_markdown_header(path: &Path) -> Option<Pillar> {
    let content = fs::read_to_string(path).ok()?;
    for line in content.lines().take(25) {
        let lower = line.to_ascii_lowercase();
        if lower.contains("pilier") {
            for candidate in ["edu", "story", "spotlight", "vision", "coulisses"] {
                if contains_word(&lower, candidate) {
                    return candidate.parse::<Pillar>().ok();
                }
            }
        }
    }
    None
}

fn extract_id_from_draft_name(stem: &str) -> Option<&str> {
    // Format attendu : YYYY-MM-DD-<id>-<slug>
    let mut parts = stem.splitn(5, '-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let id = parts.next()?;
    if id.is_empty() {
        return None;
    }
    Some(id)
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token == word)
}

pub fn select_next_idea<'a>(
    ideas: &'a [Idea],
    filter_pillar: Option<Pillar>,
    excluded_pillars: &[Pillar],
) -> Option<&'a Idea> {
    let pending: Vec<&Idea> = ideas
        .iter()
        .filter(|idea| idea.status == IdeaStatus::Pending)
        .collect();

    if pending.is_empty() {
        return None;
    }

    if let Some(target_pillar) = filter_pillar {
        return pending
            .into_iter()
            .find(|idea| idea.pillar == target_pillar);
    }

    if !excluded_pillars.is_empty() {
        if let Some(idea) = pending
            .iter()
            .copied()
            .find(|idea| !excluded_pillars.contains(&idea.pillar))
        {
            return Some(idea);
        }

        if let Some(&most_recent) = excluded_pillars.first()
            && let Some(idea) = pending
                .iter()
                .copied()
                .find(|idea| idea.pillar != most_recent)
        {
            return Some(idea);
        }
    }

    pending.into_iter().next()
}

pub fn unique_draft_dir(drafts_dir: &Path, date: NaiveDate, id_part: &str, title: &str) -> PathBuf {
    let date_str = date.format("%Y-%m-%d");
    let slug = slugify(title, 50);
    let base_name = format!("{}-{}-{}", date_str, id_part, slug);

    let candidate = drafts_dir.join(&base_name);
    if !candidate.exists() {
        return candidate;
    }

    let mut suffix = 2u32;
    loop {
        let next = drafts_dir.join(format!("{}-{}", base_name, suffix));
        if !next.exists() {
            return next;
        }
        suffix += 1;
    }
}

pub fn slugify(input: &str, max_len: usize) -> String {
    let mut raw_slug = String::with_capacity(input.len());
    let mut prev_dash = true;

    for ch in input.chars().flat_map(|c| c.to_lowercase()) {
        let mapped = match ch {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => Some("a"),
            'ç' => Some("c"),
            'è' | 'é' | 'ê' | 'ë' => Some("e"),
            'ì' | 'í' | 'î' | 'ï' => Some("i"),
            'ñ' => Some("n"),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => Some("o"),
            'ù' | 'ú' | 'û' | 'ü' => Some("u"),
            'ý' | 'ÿ' => Some("y"),
            'œ' => Some("oe"),
            'æ' => Some("ae"),
            c if c.is_ascii_alphanumeric() => {
                raw_slug.push(c);
                prev_dash = false;
                None
            }
            _ => {
                if !prev_dash {
                    raw_slug.push('-');
                    prev_dash = true;
                }
                None
            }
        };

        if let Some(s) = mapped {
            raw_slug.push_str(s);
            prev_dash = false;
        }
    }

    let trimmed = raw_slug.trim_matches('-');
    let truncated: String = trimmed.chars().take(max_len).collect();
    let final_slug = truncated.trim_matches('-');

    if final_slug.is_empty() {
        "sujet".to_string()
    } else {
        final_slug.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "brand-cli-test-{}-{}-{}",
                label,
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create test temp dir");
            Self { path }
        }

        fn paths(&self) -> BrandPaths {
            BrandPaths::from_root(&self.path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn make_idea(id: &str, pillar: Pillar, status: IdeaStatus) -> Idea {
        Idea {
            id: id.to_string(),
            created_at: "2026-12-01T08:00:00Z".to_string(),
            pillar,
            hook: format!("Accroche {}", id),
            angle: "Au lieu de X, faites Y".to_string(),
            notes: "Note terrain".to_string(),
            status,
            source_url: None,
        }
    }

    #[test]
    fn init_workspace_creates_files_including_media_json_and_respects_force() {
        let tmp = TestDir::new("init");
        let paths = tmp.paths();

        let report1 = init_workspace(&paths, false).unwrap();
        assert!(paths.root.exists());
        assert!(paths.drafts_dir.exists());
        assert!(paths.context.exists());
        assert!(paths.rules.exists());
        assert!(paths.watch.exists());
        assert!(paths.media.exists());
        assert!(paths.ideas.exists());
        assert_eq!(report1.created_files.len(), 5);

        let media_cfg = load_media_config(&paths.media).unwrap();
        assert_eq!(media_cfg.provider, MediaProvider::Omniroute);
        assert_eq!(media_cfg.model, "antigravity/gemini-3.1-flash-image");
        assert_eq!(media_cfg.command, "agy");

        fs::write(&paths.context, "CUSTOM CONTEXT").unwrap();
        fs::write(&paths.media, r#"{"command":"custom","model":"neon"}"#).unwrap();

        let report2 = init_workspace(&paths, false).unwrap();
        assert_eq!(report2.kept_files.len(), 5);
        assert_eq!(fs::read_to_string(&paths.context).unwrap(), "CUSTOM CONTEXT");
        let legacy_cfg = load_media_config(&paths.media).unwrap();
        assert_eq!(legacy_cfg.provider, MediaProvider::Agy);
        assert_eq!(legacy_cfg.command, "custom");
        assert_eq!(legacy_cfg.effective_agy_model(), "neon");

        let report3 = init_workspace(&paths, true).unwrap();
        assert_eq!(report3.overwritten_files.len(), 4);
        assert_eq!(
            load_media_config(&paths.media).unwrap().provider,
            MediaProvider::Omniroute
        );
    }

    #[test]
    fn ideas_jsonl_backwards_compat_without_source_url() {
        let tmp = TestDir::new("compat");
        let paths = tmp.paths();
        init_workspace(&paths, false).unwrap();

        let legacy_line = r#"{"id":"id_20261201_01","created_at":"2026-12-01T08:00:00Z","pillar":"edu","hook":"Votre ERP vous ralentit","angle":"Au lieu d'empiler des outils, structurez les flux","notes":"Terrain PME","status":"pending"}"#;
        fs::write(&paths.ideas, format!("\n{}\n  \n", legacy_line)).unwrap();

        let loaded = load_ideas(&paths.ideas).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "id_20261201_01");
        assert_eq!(loaded[0].source_url, None);
    }

    #[test]
    fn ideas_jsonl_appends_safely_without_trailing_newline() {
        let tmp = TestDir::new("append");
        let paths = tmp.paths();
        init_workspace(&paths, false).unwrap();

        let idea1 = make_idea("id_20261201_01", Pillar::Edu, IdeaStatus::Pending);
        let mut idea2 = make_idea("id_20261201_02", Pillar::Vision, IdeaStatus::Pending);
        idea2.source_url = Some("https://example.com/article".to_string());

        fs::write(&paths.ideas, serde_json::to_string(&idea1).unwrap()).unwrap();
        append_idea(&paths.ideas, &idea2).unwrap();

        let loaded = load_ideas(&paths.ideas).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0], idea1);
        assert_eq!(loaded[1], idea2);
    }

    #[test]
    fn update_idea_status_updates_only_target() {
        let tmp = TestDir::new("status");
        let paths = tmp.paths();
        init_workspace(&paths, false).unwrap();

        let idea1 = make_idea("id_20261201_01", Pillar::Edu, IdeaStatus::Pending);
        let idea2 = make_idea("id_20261201_02", Pillar::Story, IdeaStatus::Pending);
        append_idea(&paths.ideas, &idea1).unwrap();
        append_idea(&paths.ideas, &idea2).unwrap();

        let updated =
            update_idea_status(&paths.ideas, "id_20261201_02", IdeaStatus::Published).unwrap();
        assert_eq!(updated.status, IdeaStatus::Published);

        let loaded = load_ideas(&paths.ideas).unwrap();
        assert_eq!(loaded[0].status, IdeaStatus::Pending);
        assert_eq!(loaded[1].status, IdeaStatus::Published);

        assert!(update_idea_status(&paths.ideas, "inexistant", IdeaStatus::Published).is_err());
    }

    #[test]
    fn next_idea_id_increments_per_date() {
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();

        let empty: Vec<Idea> = vec![];
        assert_eq!(next_idea_id(&empty, d1), "id_20261201_01");

        let ideas = vec![
            make_idea("id_20261201_01", Pillar::Edu, IdeaStatus::Pending),
            make_idea("id_20261201_03", Pillar::Vision, IdeaStatus::Drafted),
            make_idea("id_20261202_02", Pillar::Story, IdeaStatus::Pending),
        ];

        assert_eq!(next_idea_id(&ideas, d1), "id_20261201_04");
        assert_eq!(next_idea_id(&ideas, d2), "id_20261202_03");
    }

    #[test]
    fn pillar_rotation_reads_directory_drafts_and_legacy_md() {
        let tmp = TestDir::new("rotation");
        let paths = tmp.paths();
        init_workspace(&paths, false).unwrap();

        let ideas = vec![
            make_idea("id_20261129_01", Pillar::Edu, IdeaStatus::Drafted),
            make_idea("id_20261130_01", Pillar::Vision, IdeaStatus::Drafted),
            make_idea("id_20261201_01", Pillar::Edu, IdeaStatus::Pending),
            make_idea("id_20261201_02", Pillar::Vision, IdeaStatus::Pending),
            make_idea("id_20261201_03", Pillar::Spotlight, IdeaStatus::Pending),
        ];

        // Ancien draft .md
        fs::write(
            paths.drafts_dir.join("2026-11-29-id_20261129_01-erp.md"),
            "# Draft 1",
        )
        .unwrap();

        // Nouveau draft en dossier avec manifest.json
        let dir2 = paths.drafts_dir.join("2026-11-30-sujet-vision");
        let manifest2 = DraftManifest {
            created_at: "2026-11-30T08:00:00Z".to_string(),
            date: "2026-11-30".to_string(),
            idea_id: None,
            pillar: Some(Pillar::Vision),
            hook: "Hook vision".to_string(),
            source_url: None,
            linkedin_post: "Post LI".to_string(),
            facebook_post: "Post FB".to_string(),
            tiktok_script: vec![],
            assets: vec![],
        };
        save_manifest(&dir2, &manifest2).unwrap();

        let recent = recent_draft_pillars(&paths.drafts_dir, &ideas, 2).unwrap();
        assert_eq!(recent, vec![Pillar::Vision, Pillar::Edu]);

        let picked = select_next_idea(&ideas, None, &recent).unwrap();
        assert_eq!(picked.id, "id_20261201_03");
        assert_eq!(picked.pillar, Pillar::Spotlight);

        let forced = select_next_idea(&ideas, Some(Pillar::Edu), &recent).unwrap();
        assert_eq!(forced.id, "id_20261201_01");

        let only_excluded = vec![
            make_idea("id_20261201_02", Pillar::Vision, IdeaStatus::Pending),
            make_idea("id_20261201_01", Pillar::Edu, IdeaStatus::Pending),
        ];
        let fallback = select_next_idea(&only_excluded, None, &recent).unwrap();
        assert_eq!(fallback.id, "id_20261201_01");
    }

    #[test]
    fn manifest_json_roundtrip_and_filename_sanitization() {
        let tmp = TestDir::new("manifest");
        let draft_dir = tmp.path.join("2026-12-01-id_20261201_01-test");

        let manifest = DraftManifest {
            created_at: "2026-12-01T10:00:00Z".to_string(),
            date: "2026-12-01".to_string(),
            idea_id: Some("id_20261201_01".to_string()),
            pillar: Some(Pillar::Edu),
            hook: "Accroche test".to_string(),
            source_url: Some("https://example.com".to_string()),
            linkedin_post: "Texte LinkedIn".to_string(),
            facebook_post: "Texte Facebook".to_string(),
            tiktok_script: vec![TikTokSegment {
                time_range: "0-4s".to_string(),
                label: "Crochet".to_string(),
                spoken_text: "Stop aux tableurs !".to_string(),
                visual_cue: "[INCRUSTATION: assets/03_tiktok_broll.png — plein écran 3s]"
                    .to_string(),
            }],
            assets: vec![ManifestAsset {
                filename: "01_linkedin_main.png".to_string(),
                platform: AssetPlatform::LinkedinFacebook,
                placement: "Image principale du post LinkedIn et Facebook".to_string(),
                aspect_ratio: "4:5".to_string(),
                prompt: "Minimalist geometric diagram, deep navy #0B132B, amber gold #F59E0B"
                    .to_string(),
                status: AssetRenderStatus::Ok,
                error: None,
            }],
        };

        let saved_path = save_manifest(&draft_dir, &manifest).unwrap();
        assert!(saved_path.exists());
        let reloaded = load_manifest(&draft_dir).unwrap();
        assert_eq!(reloaded, manifest);

        assert_eq!(
            sanitize_asset_filename("01_linkedin_main.png").unwrap(),
            "01_linkedin_main.png"
        );
        assert!(sanitize_asset_filename("../secret.png").is_err());
        assert!(sanitize_asset_filename("sub/dir.png").is_err());
    }

    #[test]
    fn slugify_handles_french_utf8_and_truncation() {
        assert_eq!(
            slugify("L'informatique de surface : pourquoi vos ERP échouent !", 40),
            "l-informatique-de-surface-pourquoi-vos-e"
        );
        assert_eq!(
            slugify("Œuvre & cœur d'été 2026", 50),
            "oeuvre-coeur-d-ete-2026"
        );
        assert_eq!(slugify("   ---   ", 20), "sujet");
    }
}
