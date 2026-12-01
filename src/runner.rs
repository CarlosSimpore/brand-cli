use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::storage::{
    AssetPlatform, MediaConfig, MediaProvider, Pillar, TikTokSegment, sanitize_asset_filename,
};

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ExtractedIdea {
    pub pillar: Pillar,
    pub hook: String,
    pub angle: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct WatchProposal {
    pub pillar: Pillar,
    pub hook: String,
    pub angle: String,
    #[serde(default)]
    pub notes: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct NextAssetPayload {
    pub filename: String,
    pub platform: AssetPlatform,
    pub placement: String,
    pub aspect_ratio: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct NextPackPayload {
    #[serde(default)]
    pub pillar: Option<Pillar>,
    pub hook: String,
    pub linkedin_post: String,
    pub facebook_post: String,
    pub tiktok_script: Vec<TikTokSegment>,
    pub assets: Vec<NextAssetPayload>,
}

pub fn ensure_claude_available() -> Result<PathBuf> {
    ensure_binary_available(
        "claude",
        "Le binaire 'claude' est introuvable dans PATH. Installez Claude Code CLI et assurez-vous qu'il est accessible dans votre PATH.",
    )
}

#[derive(Debug)]
pub enum ImageGenError {
    QuotaExhausted(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for ImageGenError {
    fn from(err: anyhow::Error) -> Self {
        ImageGenError::Other(err)
    }
}

impl From<std::io::Error> for ImageGenError {
    fn from(err: std::io::Error) -> Self {
        ImageGenError::Other(err.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmnirouteEndpoint {
    pub url: String,
    pub auth_token: Option<String>,
}

pub enum ResolvedMediaBackend {
    Omniroute {
        curl_bin: PathBuf,
        endpoint: OmnirouteEndpoint,
    },
    Claude {
        claude_bin: PathBuf,
        mcp_tool: String,
    },
    Agy {
        agy_bin: PathBuf,
    },
}

pub fn resolve_media_backend(media_cfg: &MediaConfig) -> Result<ResolvedMediaBackend> {
    match media_cfg.provider {
        MediaProvider::Omniroute => {
            let curl_bin = ensure_binary_available(
                &media_cfg.curl_command,
                "Le binaire 'curl' est introuvable dans PATH pour appeler OmniRoute.",
            )?;
            let endpoint = resolve_omniroute_endpoint(media_cfg)?;
            Ok(ResolvedMediaBackend::Omniroute { curl_bin, endpoint })
        }
        MediaProvider::Claude => {
            let claude_bin = ensure_claude_available()?;
            let mcp_tool = media_cfg
                .claude_mcp_tool
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context(
                    "Aucun outil MCP image configuré dans media.json ('claude_mcp_tool'). Utilisez provider: \"omniroute\" ou \"agy\".",
                )?
                .to_string();
            Ok(ResolvedMediaBackend::Claude {
                claude_bin,
                mcp_tool,
            })
        }
        MediaProvider::Agy => {
            let hint = format!(
                "Le binaire média '{}' (configuré dans ~/.brand-cli/media.json) est introuvable.",
                media_cfg.command
            );
            let agy_bin = ensure_binary_available(&media_cfg.command, &hint)?;
            Ok(ResolvedMediaBackend::Agy { agy_bin })
        }
    }
}

pub fn resolve_omniroute_endpoint(media_cfg: &MediaConfig) -> Result<OmnirouteEndpoint> {
    let settings_env = load_claude_settings_env(media_cfg.claude_settings_path.as_deref());

    let base_url = media_cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("ANTHROPIC_BASE_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            settings_env
                .as_ref()
                .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "http://localhost:20128".to_string());

    let raw_endpoint = media_cfg.endpoint.trim();
    let endpoint_path = if raw_endpoint.is_empty() {
        "/v1/images/generations".to_string()
    } else if raw_endpoint.starts_with('/') {
        raw_endpoint.to_string()
    } else {
        format!("/{}", raw_endpoint)
    };

    let url = format!("{}{}", base_url.trim_end_matches('/'), endpoint_path);

    let env_key_name = media_cfg
        .api_key_env
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ANTHROPIC_AUTH_TOKEN");

    let auth_token = media_cfg
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var(env_key_name)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            settings_env
                .as_ref()
                .and_then(|env| env.get(env_key_name))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });

    Ok(OmnirouteEndpoint { url, auth_token })
}

fn load_claude_settings_env(
    settings_path: Option<&str>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let raw_path = settings_path?.trim();
    if raw_path.is_empty() {
        return None;
    }
    let expanded = expand_tilde(raw_path)?;
    let raw = fs::read_to_string(expanded).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("env")?.as_object().cloned()
}

fn expand_tilde(raw: &str) -> Option<PathBuf> {
    if raw == "~" {
        return dirs::home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return dirs::home_dir().map(|home| home.join(rest));
    }
    Some(PathBuf::from(raw))
}

fn ensure_binary_available(cmd_name: &str, missing_message: &str) -> Result<PathBuf> {
    let candidate_path = Path::new(cmd_name);
    if cmd_name.contains('/') || cmd_name.contains('\\') {
        if is_executable_file(candidate_path) {
            return Ok(candidate_path.to_path_buf());
        }
        bail!("{}", missing_message);
    }

    let path_var = std::env::var_os("PATH")
        .context("Variable d'environnement PATH introuvable")?;

    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(cmd_name);
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }

    bail!("{}", missing_message);
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

pub fn run_claude_interactive(
    claude_bin: &Path,
    working_dir: &Path,
    system_prompt: &str,
    initial_note: Option<&str>,
) -> Result<()> {
    let mut cmd = Command::new(claude_bin);
    cmd.current_dir(working_dir)
        .arg("--append-system-prompt")
        .arg(system_prompt);

    if let Some(note) = initial_note {
        let trimmed = note.trim();
        if !trimmed.is_empty() {
            cmd.arg(trimmed);
        }
    }

    let status = cmd
        .status()
        .with_context(|| format!("Échec du lancement de {}", claude_bin.display()))?;

    if !status.success() {
        bail!("La session claude s'est terminée avec le code {}", status);
    }

    Ok(())
}

pub fn run_claude_continue_extract(
    claude_bin: &Path,
    working_dir: &Path,
    prompt: &str,
) -> Result<String> {
    let output = Command::new(claude_bin)
        .current_dir(working_dir)
        .args(["-c", "-p", "--tools", "", "--output-format", "text", prompt])
        .output()
        .with_context(|| format!("Échec de l'exécution headless de {}", claude_bin.display()))?;

    extract_stdout_or_err(output, "claude -c -p")
}

pub fn run_claude_watch(
    claude_bin: &Path,
    working_dir: &Path,
    prompt: &str,
) -> Result<String> {
    let output = Command::new(claude_bin)
        .current_dir(working_dir)
        .args([
            "-p",
            "--no-session-persistence",
            "--allowedTools",
            "WebSearch,WebFetch",
            "--output-format",
            "text",
            prompt,
        ])
        .output()
        .with_context(|| format!("Échec de la veille via {}", claude_bin.display()))?;

    extract_stdout_or_err(output, "claude -p (watch)")
}

pub fn run_claude_next(
    claude_bin: &Path,
    working_dir: &Path,
    prompt: &str,
    allow_web_fetch: bool,
) -> Result<String> {
    let mut cmd = Command::new(claude_bin);
    cmd.current_dir(working_dir)
        .arg("-p")
        .arg("--no-session-persistence");

    if allow_web_fetch {
        cmd.args(["--allowedTools", "WebFetch"]);
    } else {
        cmd.args(["--tools", ""]);
    }

    let output = cmd
        .args(["--output-format", "text", prompt])
        .output()
        .with_context(|| format!("Échec de la génération via {}", claude_bin.display()))?;

    extract_stdout_or_err(output, "claude -p (next)")
}

#[derive(Debug, Deserialize)]
struct OmnirouteImageResponse {
    #[serde(default)]
    data: Option<Vec<OmnirouteImageItem>>,
    #[serde(default)]
    error: Option<OmnirouteErrorBody>,
}

#[derive(Debug, Deserialize)]
struct OmnirouteImageItem {
    #[serde(default)]
    b64_json: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OmnirouteErrorBody {
    #[serde(default)]
    message: Option<String>,
    #[serde(default, rename = "type")]
    err_type: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

pub fn aspect_ratio_to_size(aspect_ratio: &str) -> &'static str {
    match aspect_ratio.trim() {
        "4:5" => "768x960",
        "9:16" => "576x1024",
        "16:9" => "1024x576",
        "3:4" => "768x1024",
        "4:3" => "1024x768",
        _ => "1024x1024",
    }
}

pub fn run_omniroute_generate_image(
    curl_bin: &Path,
    endpoint: &OmnirouteEndpoint,
    media_cfg: &MediaConfig,
    prompt: &str,
    aspect_ratio: &str,
    output_path: &Path,
) -> std::result::Result<(), ImageGenError> {
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let size = aspect_ratio_to_size(aspect_ratio);
    let payload = serde_json::json!({
        "model": media_cfg.model.trim(),
        "prompt": prompt,
        "n": 1,
        "aspect_ratio": aspect_ratio.trim(),
        "size": size,
        "response_format": "b64_json"
    });
    let payload_bytes = serde_json::to_vec(&payload).map_err(anyhow::Error::from)?;

    let mut cmd = Command::new(curl_bin);
    cmd.args(["-sS"])
        .args(["--max-time", &media_cfg.timeout_secs.max(10).to_string()])
        .args(["-w", "\n%{http_code}"])
        .args(["-X", "POST"])
        .arg(&endpoint.url)
        .args(["-H", "Content-Type: application/json"]);

    if let Some(token) = endpoint.auth_token.as_deref() {
        cmd.arg("-H")
            .arg(format!("Authorization: Bearer {}", token));
    }

    cmd.args(["--data-binary", "@-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().with_context(|| {
        format!(
            "Impossible de lancer {} pour contacter OmniRoute",
            curl_bin.display()
        )
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&payload_bytes)?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        if let Some(quota_msg) = detect_quota_exhausted(None, msg) {
            return Err(ImageGenError::QuotaExhausted(quota_msg));
        }
        return Err(ImageGenError::Other(anyhow!(
            "curl vers OmniRoute a échoué ({}): {}",
            output.status,
            if msg.is_empty() { "aucun détail" } else { msg }
        )));
    }

    let raw_out = String::from_utf8(output.stdout)
        .context("Réponse OmniRoute non UTF-8")?;
    let (body, http_status) = split_curl_body_and_status(&raw_out)?;

    if http_status == 429 {
        let msg = extract_omniroute_error_text(body)
            .unwrap_or_else(|| format!("HTTP 429 ({})", snippet(body, 600)));
        return Err(ImageGenError::QuotaExhausted(msg));
    }

    if http_status >= 400 {
        let err_msg = extract_omniroute_error_text(body).unwrap_or_else(|| snippet(body, 800));
        if let Some(quota_msg) = detect_quota_exhausted(Some(http_status), &err_msg) {
            return Err(ImageGenError::QuotaExhausted(quota_msg));
        }
        return Err(ImageGenError::Other(anyhow!(
            "OmniRoute HTTP {} : {}",
            http_status,
            err_msg
        )));
    }

    let parsed: OmnirouteImageResponse = serde_json::from_str(body).with_context(|| {
        format!(
            "Réponse JSON OmniRoute invalide (HTTP {}): {}",
            http_status,
            snippet(body, 800)
        )
    })?;

    if let Some(err_body) = parsed.error {
        let formatted = format_omniroute_error(&err_body);
        if let Some(quota_msg) = detect_quota_exhausted(Some(http_status), &formatted) {
            return Err(ImageGenError::QuotaExhausted(quota_msg));
        }
        return Err(ImageGenError::Other(anyhow!("OmniRoute erreur : {}", formatted)));
    }

    let item = parsed
        .data
        .and_then(|mut list| list.drain(..).next())
        .context("Réponse OmniRoute sans élément dans 'data'")?;

    if let Some(b64) = item.b64_json.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let bytes = decode_base64_or_data_uri(b64)?;
        if bytes.is_empty() {
            return Err(ImageGenError::Other(anyhow!(
                "Image base64 retournée par OmniRoute vide"
            )));
        }
        fs::write(output_path, &bytes)?;
        return Ok(());
    }

    if let Some(url) = item.url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if url.starts_with("data:") {
            let bytes = decode_base64_or_data_uri(url)?;
            if bytes.is_empty() {
                return Err(ImageGenError::Other(anyhow!(
                    "Image data URI retournée par OmniRoute vide"
                )));
            }
            fs::write(output_path, &bytes)?;
            return Ok(());
        }

        let dl_output = Command::new(curl_bin)
            .args(["-fsSL"])
            .args(["--max-time", &media_cfg.timeout_secs.max(10).to_string()])
            .arg("-o")
            .arg(output_path)
            .arg(url)
            .output()?;

        if !dl_output.status.success() {
            let err_txt = String::from_utf8_lossy(&dl_output.stderr);
            return Err(ImageGenError::Other(anyhow!(
                "Téléchargement de l'image {} échoué : {}",
                url,
                err_txt.trim()
            )));
        }

        if !output_path.is_file() || fs::metadata(output_path)?.len() == 0 {
            return Err(ImageGenError::Other(anyhow!(
                "Fichier image téléchargé vide : {}",
                output_path.display()
            )));
        }
        return Ok(());
    }

    Err(ImageGenError::Other(anyhow!(
        "Réponse OmniRoute sans 'b64_json' ni 'url'"
    )))
}

fn split_curl_body_and_status(raw: &str) -> Result<(&str, u16)> {
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    let Some(idx) = trimmed.rfind('\n') else {
        let code: u16 = trimmed.trim().parse().with_context(|| {
            format!("Code HTTP curl illisible dans '{}'", snippet(trimmed, 200))
        })?;
        return Ok(("", code));
    };
    let body = trimmed[..idx].trim();
    let code_str = trimmed[idx + 1..].trim();
    let code: u16 = code_str.parse().with_context(|| {
        format!(
            "Code HTTP curl illisible '{}' (sortie: {})",
            code_str,
            snippet(trimmed, 300)
        )
    })?;
    Ok((body, code))
}

fn format_omniroute_error(err: &OmnirouteErrorBody) -> String {
    let msg = err.message.as_deref().map(str::trim).unwrap_or("");
    let code = err.code.as_deref().map(str::trim).unwrap_or("");
    let kind = err.err_type.as_deref().map(str::trim).unwrap_or("");
    match (msg.is_empty(), code.is_empty(), kind.is_empty()) {
        (false, false, _) => format!("{} [{}]", msg, code),
        (false, true, false) => format!("{} ({})", msg, kind),
        (false, true, true) => msg.to_string(),
        (true, false, _) => code.to_string(),
        (true, true, false) => kind.to_string(),
        (true, true, true) => "erreur inconnue".to_string(),
    }
}

fn extract_omniroute_error_text(body: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    if let Some(err_obj) = val.get("error") {
        if let Ok(parsed) = serde_json::from_value::<OmnirouteErrorBody>(err_obj.clone()) {
            return Some(format_omniroute_error(&parsed));
        }
        if let Some(s) = err_obj.as_str() {
            return Some(s.trim().to_string());
        }
    }
    val.get("message")
        .and_then(|m| m.as_str())
        .map(|s| s.trim().to_string())
}

pub fn detect_quota_exhausted(http_status: Option<u16>, text: &str) -> Option<String> {
    if http_status == Some(429) {
        let cleaned = snippet(text, 800);
        return Some(if cleaned.is_empty() {
            "HTTP 429 (quota épuisé)".to_string()
        } else {
            cleaned
        });
    }

    let upper = text.to_ascii_uppercase();
    if upper.contains("RESOURCE_EXHAUSTED") || has_http_429_marker(&upper) {
        return Some(snippet(text, 800));
    }

    None
}

fn has_http_429_marker(upper: &str) -> bool {
    if upper.trim() == "429" {
        return true;
    }
    for marker in [
        "HTTP 429",
        "HTTP/1.1 429",
        "HTTP/2 429",
        "STATUS 429",
        "STATUS=429",
        "STATUS: 429",
        "\"STATUS\":429",
        "\"STATUS\": 429",
        "CODE 429",
        "\"CODE\":429",
        "\"CODE\": 429",
        "ERROR 429",
        "(429)",
    ] {
        if upper.contains(marker) {
            return true;
        }
    }
    false
}

pub fn decode_base64_or_data_uri(input: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim();
    let payload = if let Some(rest) = trimmed.strip_prefix("data:") {
        let Some((_, b64_part)) = rest.split_once(";base64,") else {
            bail!("Data URI sans marqueur ';base64,'");
        };
        b64_part
    } else {
        trimmed
    };
    decode_base64(payload)
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();

    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        bail!(
            "Longueur base64 invalide ({} caractères, multiple de 4 requis)",
            clean.len()
        );
    }

    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (chunk_idx, chunk) in clean.chunks_exact(4).enumerate() {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;

        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 || (i == 2 && chunk[3] != b'=') || chunk_idx * 4 + 4 != clean.len() {
                    bail!("Padding '=' base64 invalide");
                }
                pad += 1;
                vals[i] = 0;
            } else {
                vals[i] = decode_b64_byte(b).ok_or_else(|| {
                    anyhow!("Caractère base64 invalide : 0x{:02x}", b)
                })?;
            }
        }

        let triple = ((vals[0] as u32) << 18)
            | ((vals[1] as u32) << 12)
            | ((vals[2] as u32) << 6)
            | (vals[3] as u32);

        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((triple & 0xFF) as u8);
        }
    }

    Ok(out)
}

fn decode_b64_byte(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

pub fn run_claude_generate_image(
    claude_bin: &Path,
    mcp_tool: &str,
    working_dir: &Path,
    assets_dir: &Path,
    prompt: &str,
    output_path: &Path,
) -> std::result::Result<(), ImageGenError> {
    fs::create_dir_all(assets_dir)?;
    let before_files = snapshot_dir_files(assets_dir)?;

    let output = Command::new(claude_bin)
        .current_dir(working_dir)
        .args([
            "-p",
            "--no-session-persistence",
            "--allowedTools",
            mcp_tool,
            "--output-format",
            "text",
            prompt,
        ])
        .output()
        .with_context(|| format!("Échec de la génération via {}", claude_bin.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let details = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        if let Some(quota_msg) = detect_quota_exhausted(None, details) {
            return Err(ImageGenError::QuotaExhausted(quota_msg));
        }
        return Err(ImageGenError::Other(anyhow!(
            "claude -p (image) a échoué ({}): {}",
            output.status,
            snippet(details, 800)
        )));
    }

    let stdout_text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if let Some(quota_msg) = detect_quota_exhausted(None, &stdout_text) {
        return Err(ImageGenError::QuotaExhausted(quota_msg));
    }

    let target_ready = output_path.is_file() && fs::metadata(output_path)?.len() > 0;
    if !target_ready && let Some(found) = promote_new_image_from_dir(&before_files, assets_dir, output_path)? {
        eprintln!(
            "Image alternative détectée dans assets/ ({}) et renommée vers {}.",
            found.display(),
            output_path.display()
        );
    }

    if !output_path.is_file() || fs::metadata(output_path)?.len() == 0 {
        return Err(ImageGenError::Other(anyhow!(
            "claude n'a pas créé le fichier attendu {} (réponse: {})",
            output_path.display(),
            snippet(&stdout_text, 800)
        )));
    }

    Ok(())
}

pub fn run_agy_generate_image_with_retry(
    media_bin: &Path,
    media_cfg: &MediaConfig,
    working_dir: &Path,
    assets_dir: &Path,
    prompt: &str,
    output_path: &Path,
) -> std::result::Result<(), ImageGenError> {
    run_agy_generate_image_with_retry_delay(
        media_bin,
        media_cfg,
        working_dir,
        assets_dir,
        prompt,
        output_path,
        Duration::from_secs(5),
    )
}

pub fn run_agy_generate_image_with_retry_delay(
    media_bin: &Path,
    media_cfg: &MediaConfig,
    working_dir: &Path,
    assets_dir: &Path,
    prompt: &str,
    output_path: &Path,
    retry_delay: Duration,
) -> std::result::Result<(), ImageGenError> {
    match run_agy_generate_image(
        media_bin,
        media_cfg,
        working_dir,
        assets_dir,
        prompt,
        output_path,
    ) {
        Ok(()) => Ok(()),
        Err(ImageGenError::QuotaExhausted(msg)) => Err(ImageGenError::QuotaExhausted(msg)),
        Err(ImageGenError::Other(first_err)) => {
            eprintln!(
                "Avertissement (1er essai échoué pour {}) : {:#}",
                output_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("asset"),
                first_err
            );
            if !retry_delay.is_zero() {
                eprintln!(
                    "Nouvelle tentative automatique dans {}s...",
                    retry_delay.as_secs()
                );
                thread::sleep(retry_delay);
            }
            match run_agy_generate_image(
                media_bin,
                media_cfg,
                working_dir,
                assets_dir,
                prompt,
                output_path,
            ) {
                Ok(()) => Ok(()),
                Err(ImageGenError::QuotaExhausted(msg)) => {
                    Err(ImageGenError::QuotaExhausted(msg))
                }
                Err(ImageGenError::Other(second_err)) => Err(ImageGenError::Other(
                    second_err.context(format!(
                        "Échec après 2 tentatives (1er essai: {:#})",
                        first_err
                    )),
                )),
            }
        }
    }
}

pub fn run_agy_generate_image(
    media_bin: &Path,
    media_cfg: &MediaConfig,
    working_dir: &Path,
    assets_dir: &Path,
    prompt: &str,
    output_path: &Path,
) -> std::result::Result<(), ImageGenError> {
    fs::create_dir_all(assets_dir)
        .with_context(|| format!("Impossible de créer {}", assets_dir.display()))?;

    let before_files = snapshot_dir_files(assets_dir)?;

    let mut cmd = Command::new(media_bin);
    cmd.current_dir(working_dir)
        .arg("--model")
        .arg(media_cfg.effective_agy_model())
        .args(&media_cfg.extra_args)
        .arg("--add-dir")
        .arg(assets_dir)
        .arg("--output-format")
        .arg("json")
        .arg(format!("-p={}", prompt))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Impossible de lancer {}", media_bin.display()))?;

    let timeout = Duration::from_secs(media_cfg.timeout_secs);
    let started = Instant::now();

    if media_cfg.timeout_secs > 0 {
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if started.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ImageGenError::Other(anyhow!(
                    "Timeout après {}s lors de la génération de {}",
                    media_cfg.timeout_secs,
                    output_path.display()
                )));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let raw_details = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let details = extract_agy_response_snippet(raw_details, 800);
        if let Some(quota_msg) = detect_quota_exhausted(None, &details) {
            return Err(ImageGenError::QuotaExhausted(quota_msg));
        }
        return Err(ImageGenError::Other(anyhow!(
            "{} a échoué ({}): {}",
            media_cfg.command,
            output.status,
            if details.is_empty() {
                "aucun détail".to_string()
            } else {
                details
            }
        )));
    }

    let stdout_text = String::from_utf8(output.stdout)
        .context("La sortie du sous-processus n'est pas en UTF-8 valide")?
        .trim()
        .to_string();

    let diag = extract_agy_response_snippet(&stdout_text, 800);
    if let Some(quota_msg) = detect_quota_exhausted(None, &diag) {
        return Err(ImageGenError::QuotaExhausted(quota_msg));
    }

    let target_ready = output_path.is_file() && fs::metadata(output_path)?.len() > 0;
    if !target_ready && let Some(found) = promote_new_image_from_dir(&before_files, assets_dir, output_path)? {
        eprintln!(
            "Image alternative détectée dans assets/ ({}) et renommée vers {}.",
            found.display(),
            output_path.display()
        );
    }

    if !output_path.is_file() {
        return Err(ImageGenError::Other(anyhow!(
            "{} n'a pas créé le fichier attendu {} (réponse: {})",
            media_cfg.command,
            output_path.display(),
            diag
        )));
    }

    let file_len = fs::metadata(output_path)?.len();
    if file_len == 0 {
        return Err(ImageGenError::Other(anyhow!(
            "Le fichier généré {} est vide (0 octet) (réponse: {})",
            output_path.display(),
            diag
        )));
    }

    Ok(())
}

#[derive(Debug, Deserialize)]
struct AgyCliOutput {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    response: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

pub fn extract_agy_response_snippet(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<AgyCliOutput>(trimmed) {
        if let Some(resp) = parsed.response.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let status_prefix = parsed
                .status
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!("[status={}] ", s))
                .unwrap_or_default();
            return snippet(&format!("{}{}", status_prefix, resp), max_chars);
        }
        if let Some(err) = parsed.error.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return snippet(err, max_chars);
        }
    }

    snippet(trimmed, max_chars)
}

fn snapshot_dir_files(dir: &Path) -> Result<HashSet<PathBuf>> {
    let mut files = HashSet::new();
    if !dir.exists() {
        return Ok(files);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            files.insert(path);
        }
    }
    Ok(files)
}

pub fn promote_new_image_from_dir(
    before_files: &HashSet<PathBuf>,
    assets_dir: &Path,
    output_path: &Path,
) -> Result<Option<PathBuf>> {
    if !assets_dir.exists() {
        return Ok(None);
    }

    let mut candidates = Vec::new();
    for entry in fs::read_dir(assets_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path == output_path || before_files.contains(&path) || !path.is_file() {
            continue;
        }
        if !is_supported_image_ext(&path) {
            continue;
        }
        let meta = fs::metadata(&path)?;
        if meta.len() == 0 {
            continue;
        }
        let modified = meta.modified().ok();
        candidates.push((modified, path));
    }

    if candidates.is_empty() {
        return Ok(None);
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let chosen = candidates.remove(0).1;

    if output_path.exists() {
        let _ = fs::remove_file(output_path);
    }
    fs::rename(&chosen, output_path).with_context(|| {
        format!(
            "Impossible de renommer {} vers {}",
            chosen.display(),
            output_path.display()
        )
    })?;

    Ok(Some(chosen))
}

fn is_supported_image_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

fn snippet(s: &str, max_chars: usize) -> String {
    let compact = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let mut out: String = compact.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn extract_stdout_or_err(output: Output, label: &str) -> Result<String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let raw_details = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let details = extract_agy_response_snippet(raw_details, 800);
        bail!(
            "{} a échoué ({}): {}",
            label,
            output.status,
            if details.is_empty() {
                "aucun détail".to_string()
            } else {
                details
            }
        );
    }

    let text = String::from_utf8(output.stdout)
        .context("La sortie du sous-processus n'est pas en UTF-8 valide")?;
    Ok(text.trim().to_string())
}

pub fn parse_extracted_idea(raw: &str) -> Result<ExtractedIdea> {
    let mut idea: ExtractedIdea = parse_json_payload(raw, '{', '}')
        .context("Impossible de parser l'idée JSON retournée par Claude")?;

    idea.hook = idea.hook.trim().to_string();
    idea.angle = idea.angle.trim().to_string();
    idea.notes = idea.notes.trim().to_string();
    idea.source_url = idea
        .source_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if idea.hook.is_empty() {
        bail!("L'idée extraite a un champ 'hook' vide");
    }
    if idea.angle.is_empty() {
        bail!("L'idée extraite a un champ 'angle' vide");
    }

    Ok(idea)
}

pub fn parse_watch_proposals(raw: &str) -> Result<Vec<WatchProposal>> {
    let mut items: Vec<WatchProposal> = parse_json_payload(raw, '[', ']')
        .context("Impossible de parser le tableau JSON retourné par la veille")?;

    for (idx, item) in items.iter_mut().enumerate() {
        item.hook = item.hook.trim().to_string();
        item.angle = item.angle.trim().to_string();
        item.notes = item.notes.trim().to_string();
        item.source_url = item.source_url.trim().to_string();

        if item.hook.is_empty() {
            bail!("Sujet #{} invalide : 'hook' vide", idx + 1);
        }
        if item.angle.is_empty() {
            bail!("Sujet #{} invalide : 'angle' vide", idx + 1);
        }
        if !item.source_url.starts_with("http://") && !item.source_url.starts_with("https://") {
            bail!(
                "Sujet #{} invalide : 'source_url' doit être une URL http(s) valide (reçu: '{}')",
                idx + 1,
                item.source_url
            );
        }
    }

    Ok(items)
}

pub fn parse_next_pack(raw: &str) -> Result<NextPackPayload> {
    let mut pack: NextPackPayload = parse_json_payload(raw, '{', '}')
        .context("Impossible de parser le JSON structuré retourné par 'brand next'")?;

    pack.hook = pack.hook.trim().to_string();
    pack.linkedin_post = pack.linkedin_post.trim().to_string();
    pack.facebook_post = pack.facebook_post.trim().to_string();

    if pack.hook.is_empty() {
        bail!("Pack invalide : 'hook' vide");
    }
    if pack.linkedin_post.is_empty() {
        bail!("Pack invalide : 'linkedin_post' vide");
    }
    if pack.facebook_post.is_empty() {
        bail!("Pack invalide : 'facebook_post' vide");
    }
    if pack.tiktok_script.is_empty() {
        bail!("Pack invalide : 'tiktok_script' vide");
    }
    if pack.assets.is_empty() || pack.assets.len() > 4 {
        bail!(
            "Pack invalide : 'assets' doit contenir entre 1 et 4 visuels (reçu: {})",
            pack.assets.len()
        );
    }

    let mut seen_names = HashSet::new();
    for asset in &mut pack.assets {
        asset.filename = sanitize_asset_filename(&asset.filename)?;
        asset.placement = asset.placement.trim().to_string();
        asset.aspect_ratio = asset.aspect_ratio.trim().to_string();
        asset.prompt = asset.prompt.trim().to_string();

        if !seen_names.insert(asset.filename.clone()) {
            bail!("Nom de fichier dupliqué dans 'assets' : {}", asset.filename);
        }
        if asset.placement.is_empty() {
            bail!("'placement' vide pour l'asset {}", asset.filename);
        }
        if asset.prompt.is_empty() {
            bail!("'prompt' vide pour l'asset {}", asset.filename);
        }
        if asset.aspect_ratio.is_empty() {
            asset.aspect_ratio = match asset.platform {
                AssetPlatform::TiktokMontage => "9:16".to_string(),
                _ => "4:5".to_string(),
            };
        }
    }

    Ok(pack)
}

fn parse_json_payload<T: for<'de> Deserialize<'de>>(
    raw: &str,
    open_delim: char,
    close_delim: char,
) -> Result<T> {
    let trimmed = raw.trim();
    if let Ok(parsed) = serde_json::from_str::<T>(trimmed) {
        return Ok(parsed);
    }

    for block in extract_fenced_blocks(trimmed) {
        if let Ok(parsed) = serde_json::from_str::<T>(block) {
            return Ok(parsed);
        }
    }

    if let (Some(start), Some(end)) = (trimmed.find(open_delim), trimmed.rfind(close_delim))
        && start < end
    {
        let slice = &trimmed[start..=end];
        if let Ok(parsed) = serde_json::from_str::<T>(slice) {
            return Ok(parsed);
        }
    }

    bail!("JSON attendu introuvable ou invalide dans la réponse :\n{}", trimmed);
}

fn extract_fenced_blocks(raw: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = raw;

    while let Some(open_idx) = rest.find("```") {
        let after_ticks = &rest[open_idx + 3..];
        let Some(newline_idx) = after_ticks.find('\n') else {
            break;
        };
        let body_start = &after_ticks[newline_idx + 1..];
        let Some(close_idx) = body_start.find("```") else {
            break;
        };
        blocks.push(body_start[..close_idx].trim());
        rest = &body_start[close_idx + 3..];
    }

    blocks
}

pub fn confirm_extract_idea<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> Result<bool> {
    write!(
        writer,
        "Aucune idée enregistrée. Extraire automatiquement l'idée de la session ? [O/n] "
    )?;
    writer.flush()?;

    let mut line = String::new();
    let bytes = reader.read_line(&mut line)?;
    if bytes == 0 {
        return Ok(false);
    }

    let answer = line.trim().to_ascii_lowercase();
    Ok(matches!(answer.as_str(), "" | "o" | "oui" | "y" | "yes"))
}

pub fn prompt_watch_selection<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    count: usize,
) -> Result<Vec<usize>> {
    write!(
        writer,
        "Enregistrer quelles idées dans ideas.jsonl ? (ex: 1,3 | all | Entrée pour ignorer) : "
    )?;
    writer.flush()?;

    let mut line = String::new();
    let bytes = reader.read_line(&mut line)?;
    if bytes == 0 {
        return Ok(Vec::new());
    }

    parse_watch_selection(&line, count)
}

pub fn parse_watch_selection(input: &str, max: usize) -> Result<Vec<usize>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "all" | "tout" | "tous") {
        return Ok((0..max).collect());
    }

    let mut selected = Vec::new();
    for token in trimmed.split([',', ' ', ';']).filter(|t| !t.is_empty()) {
        let num: usize = token.parse().with_context(|| {
            format!(
                "Sélection invalide '{}' : entrez des numéros (ex: 1,3), 'all' ou Entrée",
                token
            )
        })?;
        if num == 0 || num > max {
            bail!(
                "Numéro hors plage '{}' : doit être compris entre 1 et {}",
                num,
                max
            );
        }
        let idx = num - 1;
        if !selected.contains(&idx) {
            selected.push(idx);
        }
    }

    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static RUNNER_TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct RunnerTempDir {
        path: PathBuf,
    }

    impl RunnerTempDir {
        fn new(label: &str) -> Self {
            let n = RUNNER_TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "brand-cli-runner-test-{}-{}-{}",
                label,
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create runner test dir");
            Self { path }
        }
    }

    impl Drop for RunnerTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn extract_agy_response_snippet_preserves_up_to_800_chars() {
        let long_msg = format!(
            "Unable to generate image because of rate limit quota exceeded: {}",
            "x".repeat(400)
        );
        let raw_json = serde_json::json!({
            "conversation_id": "4327c7a7-0187-4be3-b367-447b9113f3e0",
            "status": "SUCCESS",
            "response": long_msg
        })
        .to_string();

        let extracted = extract_agy_response_snippet(&raw_json, 800);
        assert!(extracted.contains("[status=SUCCESS]"));
        assert!(extracted.contains("rate limit quota exceeded"));
        assert!(extracted.chars().count() > 400);
        assert!(extracted.chars().count() <= 800);
    }

    #[test]
    fn promote_new_image_from_dir_renames_alternative_image() {
        let tmp = RunnerTempDir::new("alt-img");
        let assets_dir = tmp.path.join("assets");
        fs::create_dir_all(&assets_dir).unwrap();

        let existing = assets_dir.join("01_linkedin_main.png");
        fs::write(&existing, b"existing-png").unwrap();

        let before = snapshot_dir_files(&assets_dir).unwrap();
        let alt_file = assets_dir.join("generated_neon_99.webp");
        fs::write(&alt_file, b"new-webp-bytes").unwrap();

        let expected = assets_dir.join("02_facebook_main.png");
        let promoted = promote_new_image_from_dir(&before, &assets_dir, &expected).unwrap();
        assert_eq!(promoted, Some(alt_file.clone()));
        assert!(expected.is_file());
        assert!(!alt_file.exists());
        assert_eq!(fs::read(&expected).unwrap(), b"new-webp-bytes");
        assert_eq!(fs::read(&existing).unwrap(), b"existing-png");
    }

    #[cfg(unix)]
    #[test]
    fn run_agy_generate_image_with_retry_recovers_on_second_attempt() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = RunnerTempDir::new("retry");
        let assets_dir = tmp.path.join("assets");
        fs::create_dir_all(&assets_dir).unwrap();

        let marker = tmp.path.join("attempt_count");
        let script = tmp.path.join("mock_agy.sh");
        let output_path = assets_dir.join("02_facebook_main.png");

        let script_body = format!(
            r#"#!/usr/bin/env bash
marker="{marker}"
out="{out}"
if [ ! -f "$marker" ]; then
  echo "1" > "$marker"
  echo '{{"conversation_id":"abc","status":"SUCCESS","response":"I have launched the image-generator subagent..."}}'
  exit 0
fi
printf '\x89PNG\r\n\x1a\nRETRY_OK' > "$out"
echo '{{"conversation_id":"abc","status":"SUCCESS","response":"'"$out"'"}}'
"#,
            marker = marker.display(),
            out = output_path.display()
        );
        fs::write(&script, script_body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = MediaConfig {
            provider: MediaProvider::Agy,
            base_url: None,
            endpoint: "/v1/images/generations".to_string(),
            api_key: None,
            api_key_env: None,
            claude_settings_path: None,
            model: "gemini-4-neon-medium".to_string(),
            command: script.display().to_string(),
            agy_model: Some("gemini-4-neon-medium".to_string()),
            subagent_model: "inherit".to_string(),
            extra_args: vec![],
            timeout_secs: 10,
            claude_mcp_tool: None,
            curl_command: "curl".to_string(),
        };

        run_agy_generate_image_with_retry_delay(
            &script,
            &cfg,
            &tmp.path,
            &assets_dir,
            "prompt",
            &output_path,
            Duration::from_millis(10),
        )
        .unwrap();

        assert!(output_path.is_file());
        assert!(marker.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn run_agy_generate_image_with_retry_fast_fails_on_resource_exhausted() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = RunnerTempDir::new("agy-429");
        let assets_dir = tmp.path.join("assets");
        fs::create_dir_all(&assets_dir).unwrap();

        let count_file = tmp.path.join("calls");
        let script = tmp.path.join("mock_agy_429.sh");
        let output_path = assets_dir.join("01.png");

        let script_body = format!(
            r#"#!/usr/bin/env bash
echo "x" >> "{count_file}"
echo '{{"conversation_id":"abc","status":"ERROR","response":"HTTP 429 RESOURCE_EXHAUSTED: quota resets in 45m"}}'
"#,
            count_file = count_file.display()
        );
        fs::write(&script, script_body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = MediaConfig {
            provider: MediaProvider::Agy,
            base_url: None,
            endpoint: "/v1/images/generations".to_string(),
            api_key: None,
            api_key_env: None,
            claude_settings_path: None,
            model: "gemini-4-neon-medium".to_string(),
            command: script.display().to_string(),
            agy_model: None,
            subagent_model: "inherit".to_string(),
            extra_args: vec![],
            timeout_secs: 10,
            claude_mcp_tool: None,
            curl_command: "curl".to_string(),
        };

        let err = run_agy_generate_image_with_retry_delay(
            &script,
            &cfg,
            &tmp.path,
            &assets_dir,
            "prompt",
            &output_path,
            Duration::from_millis(10),
        )
        .unwrap_err();

        assert!(matches!(err, ImageGenError::QuotaExhausted(_)));
        // Ne doit avoir été appelé qu'une seule fois (pas de retry sur 429/RESOURCE_EXHAUSTED)
        assert_eq!(fs::read_to_string(&count_file).unwrap().lines().count(), 1);
    }

    #[test]
    fn decode_base64_and_data_uri_works_correctly() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(
            decode_base64_or_data_uri("data:image/png;base64, iVBO\nRw== ").unwrap(),
            vec![0x89, 0x50, 0x4E, 0x47]
        );
        assert!(decode_base64("abc").is_err());
        assert!(decode_base64("@@@@").is_err());
    }

    #[test]
    fn detect_quota_exhausted_handles_429_and_resource_exhausted() {
        assert!(detect_quota_exhausted(Some(429), "rate limited").is_some());
        assert!(
            detect_quota_exhausted(
                Some(503),
                r#"{"error":{"message":"Quota RESOURCE_EXHAUSTED, reset in 2h"}}"#
            )
            .is_some()
        );
        assert!(detect_quota_exhausted(Some(500), "internal error 500").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn run_omniroute_generate_image_decodes_b64_and_fast_fails_on_429() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = RunnerTempDir::new("omniroute");
        let curl_ok = tmp.path.join("mock_curl_ok.sh");
        let output_ok = tmp.path.join("assets/01_li.png");

        // "iVBORw0KGgo=" decodes to "\x89PNG\r\n\x1a\n"
        fs::write(
            &curl_ok,
            "#!/usr/bin/env bash\ncat >/dev/null\nprintf '{\"created\":1,\"data\":[{\"b64_json\":\"iVBORw0KGgo=\"}]}\\n200'\n",
        )
        .unwrap();
        fs::set_permissions(&curl_ok, fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = MediaConfig {
            provider: MediaProvider::Omniroute,
            base_url: Some("http://localhost:20128".to_string()),
            endpoint: "/v1/images/generations".to_string(),
            api_key: Some("test-token".to_string()),
            api_key_env: None,
            claude_settings_path: None,
            model: "antigravity/gemini-3.1-flash-image".to_string(),
            command: "agy".to_string(),
            agy_model: None,
            subagent_model: "inherit".to_string(),
            extra_args: vec![],
            timeout_secs: 10,
            claude_mcp_tool: None,
            curl_command: curl_ok.display().to_string(),
        };

        let endpoint = resolve_omniroute_endpoint(&cfg).unwrap();
        assert_eq!(endpoint.url, "http://localhost:20128/v1/images/generations");
        assert_eq!(endpoint.auth_token.as_deref(), Some("test-token"));

        run_omniroute_generate_image(&curl_ok, &endpoint, &cfg, "prompt", "4:5", &output_ok)
            .unwrap();
        assert_eq!(fs::read(&output_ok).unwrap(), b"\x89PNG\r\n\x1a\n");

        let curl_429 = tmp.path.join("mock_curl_429.sh");
        let output_429 = tmp.path.join("assets/02_fb.png");
        fs::write(
            &curl_429,
            "#!/usr/bin/env bash\ncat >/dev/null\nprintf '{\"error\":{\"message\":\"RESOURCE_EXHAUSTED: resets in 1h\",\"code\":\"rate_limit\"}}\\n429'\n",
        )
        .unwrap();
        fs::set_permissions(&curl_429, fs::Permissions::from_mode(0o755)).unwrap();

        let err = run_omniroute_generate_image(
            &curl_429,
            &endpoint,
            &cfg,
            "prompt",
            "4:5",
            &output_429,
        )
        .unwrap_err();
        match err {
            ImageGenError::QuotaExhausted(msg) => {
                assert!(msg.contains("RESOURCE_EXHAUSTED"));
            }
            ImageGenError::Other(e) => panic!("Expected QuotaExhausted, got Other: {:#}", e),
        }
        assert!(!output_429.exists());
    }

    #[test]
    fn parse_next_pack_handles_raw_and_fenced_json() {
        let raw = r#"Voici le pack généré :

```json
{
  "pillar": "edu",
  "hook": "Arrêtez l'informatique de surface",
  "linkedin_post": "Texte LinkedIn de 200 mots...",
  "facebook_post": "Texte Facebook direct...",
  "tiktok_script": [
    {
      "time_range": "0-4s",
      "label": "Crochet",
      "spoken_text": "Votre outil ne tient pas la charge.",
      "visual_cue": "[INCRUSTATION: assets/03_tiktok_broll_probleme.png — plein écran 3s]"
    }
  ],
  "assets": [
    {
      "filename": "01_linkedin_main.png",
      "platform": "linkedin+facebook",
      "placement": "Image principale du post LinkedIn et Facebook",
      "aspect_ratio": "4:5",
      "prompt": "Minimalist tech architectural diagram on #0B132B background"
    },
    {
      "filename": "03_tiktok_broll_probleme.png",
      "platform": "tiktok_montage",
      "placement": "Montage TikTok 0:00-0:04",
      "aspect_ratio": "9:16",
      "prompt": "Vertical minimalist broken pipeline diagram with negative bottom space"
    }
  ]
}
```
"#;
        let parsed = parse_next_pack(raw).unwrap();
        assert_eq!(parsed.pillar, Some(Pillar::Edu));
        assert_eq!(parsed.assets.len(), 2);
        assert_eq!(parsed.assets[0].platform, AssetPlatform::LinkedinFacebook);
        assert_eq!(parsed.assets[1].aspect_ratio, "9:16");
    }

    #[test]
    fn parse_next_pack_rejects_traversal_and_too_many_assets() {
        let bad_path = r#"{
  "hook": "Test",
  "linkedin_post": "LI",
  "facebook_post": "FB",
  "tiktok_script": [{"time_range":"0-4s","label":"Crochet","spoken_text":"hi","visual_cue":"cam"}],
  "assets": [{"filename":"../evil.png","platform":"linkedin","placement":"main","aspect_ratio":"4:5","prompt":"p"}]
}"#;
        assert!(parse_next_pack(bad_path).is_err());

        let five_assets = r#"{
  "hook": "Test",
  "linkedin_post": "LI",
  "facebook_post": "FB",
  "tiktok_script": [{"time_range":"0-4s","label":"Crochet","spoken_text":"hi","visual_cue":"cam"}],
  "assets": [
    {"filename":"1.png","platform":"linkedin","placement":"p","aspect_ratio":"4:5","prompt":"p"},
    {"filename":"2.png","platform":"facebook","placement":"p","aspect_ratio":"4:5","prompt":"p"},
    {"filename":"3.png","platform":"tiktok_montage","placement":"p","aspect_ratio":"9:16","prompt":"p"},
    {"filename":"4.png","platform":"tiktok_montage","placement":"p","aspect_ratio":"9:16","prompt":"p"},
    {"filename":"5.png","platform":"tiktok_montage","placement":"p","aspect_ratio":"9:16","prompt":"p"}
  ]
}"#;
        assert!(parse_next_pack(five_assets).is_err());
    }

    #[test]
    fn parse_watch_proposals_handles_raw_and_fenced_json() {
        let raw_json = r#"[
  {
    "pillar": "vision",
    "hook": "Pourquoi 70% des migrations ERP échouent en silence",
    "angle": "Au lieu de copier vos vieux tableaux Excel dans un ERP, redessinez vos flux métier.",
    "notes": "Rapport 2026 sur l'échec d'adoption des progiciels standards.",
    "source_url": "https://example.com/erp-report"
  },
  {
    "pillar": "spotlight",
    "hook": "À Ouagadougou, une équipe de 3 jeunes code un outil logistique hors-ligne",
    "angle": "Leçon terrain : l'innovation utile part des coupures réseau réelles.",
    "notes": "Lancement pilote en novembre 2026.",
    "source_url": "https://example.com/ouaga-tech"
  }
]"#;

        let parsed = parse_watch_proposals(raw_json).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].pillar, Pillar::Vision);
        assert_eq!(parsed[1].pillar, Pillar::Spotlight);
        assert_eq!(parsed[1].source_url, "https://example.com/ouaga-tech");

        let fenced = format!(
            "Voici les sujets trouvés après recherche :\n\n```json\n{}\n```\n\nDis-moi si tu veux affiner.",
            raw_json
        );
        let parsed_fenced = parse_watch_proposals(&fenced).unwrap();
        assert_eq!(parsed_fenced, parsed);
    }

    #[test]
    fn parse_watch_proposals_rejects_missing_or_invalid_url() {
        let bad = r#"[{"pillar":"edu","hook":"Hook","angle":"Angle","notes":"Note","source_url":"not-a-url"}]"#;
        assert!(parse_watch_proposals(bad).is_err());
    }

    #[test]
    fn parse_extracted_idea_handles_prose_and_fences() {
        let raw = r#"```json
{
  "pillar": "coulisses",
  "hook": "Pourquoi nous refusons les abstractions magiques",
  "angle": "Au lieu de masquer la complexité, rendez les invariants explicites.",
  "notes": "Sans mentionner le moteur interne.",
  "source_url": null
}
```"#;
        let parsed = parse_extracted_idea(raw).unwrap();
        assert_eq!(parsed.pillar, Pillar::Coulisses);
        assert_eq!(parsed.source_url, None);
    }

    #[test]
    fn confirm_extract_idea_handles_default_yes_and_no() {
        let mut out = Vec::new();
        assert!(confirm_extract_idea(Cursor::new("\n"), &mut out).unwrap());
        assert!(confirm_extract_idea(Cursor::new("o\n"), &mut out).unwrap());
        assert!(confirm_extract_idea(Cursor::new("OUI\n"), &mut out).unwrap());
        assert!(!confirm_extract_idea(Cursor::new("n\n"), &mut out).unwrap());
        assert!(!confirm_extract_idea(Cursor::new(""), &mut out).unwrap());
    }

    #[test]
    fn parse_watch_selection_handles_indices_all_and_empty() {
        assert_eq!(parse_watch_selection("", 4).unwrap(), Vec::<usize>::new());
        assert_eq!(parse_watch_selection("all", 4).unwrap(), vec![0, 1, 2, 3]);
        assert_eq!(parse_watch_selection("1, 3, 1", 4).unwrap(), vec![0, 2]);
        assert!(parse_watch_selection("5", 4).is_err());
        assert!(parse_watch_selection("0", 4).is_err());
        assert!(parse_watch_selection("abc", 4).is_err());
    }
}
