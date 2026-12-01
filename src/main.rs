mod cli;
mod runner;
mod storage;
mod templates;

use anyhow::{Context, Result, bail};
use chrono::{Local, SecondsFormat, Utc};
use clap::Parser;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use crate::cli::{Cli, Commands, WatchFocus};
use crate::runner::{
    ImageGenError, ResolvedMediaBackend, confirm_extract_idea, ensure_claude_available,
    parse_extracted_idea, parse_next_pack, parse_watch_proposals, prompt_watch_selection,
    resolve_media_backend, run_agy_generate_image_with_retry, run_claude_continue_extract,
    run_claude_generate_image, run_claude_interactive, run_claude_next, run_claude_watch,
    run_omniroute_generate_image,
};
use crate::storage::{
    AssetRenderStatus, BrandPaths, DraftManifest, Idea, IdeaStatus, ManifestAsset, Pillar,
    append_idea, ensure_initialized, init_workspace, load_ideas, load_manifest, load_media_config,
    next_idea_id, read_ideas_fingerprint, recent_draft_pillars, save_manifest, select_next_idea,
    unique_draft_dir, update_idea_status,
};
use crate::templates::{
    NextInput, build_agy_image_prompt, build_claude_image_prompt, build_idea_extraction_prompt,
    build_idea_system_prompt, build_next_prompt, build_omniroute_image_prompt, build_watch_prompt,
    render_post_markdown,
};

fn main() {
    if let Err(err) = run() {
        eprintln!("Erreur : {:#}", err);
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = BrandPaths::default_home()?;

    if !matches!(cli.command, Commands::Init { .. }) && ensure_initialized(&paths)? {
        eprintln!(
            "Workspace initialisé automatiquement dans {}",
            paths.root.display()
        );
    }

    match cli.command {
        Commands::Init { force } => handle_init(&paths, force),
        Commands::Idea { note } => handle_idea(&paths, note),
        Commands::Watch {
            topic,
            focus,
            count,
        } => handle_watch(&paths, topic, focus, count),
        Commands::Next {
            sujet,
            pilier,
            no_images,
        } => handle_next(&paths, sujet, pilier, no_images),
        Commands::Render {
            draft_dir,
            only,
            force,
        } => handle_render(&paths, draft_dir, only, force),
        Commands::List { all } => handle_list(&paths, all),
        Commands::Done { id } => handle_done(&paths, &id),
    }
}

fn handle_init(paths: &BrandPaths, force: bool) -> Result<()> {
    let report = init_workspace(paths, force)?;
    println!("Workspace prêt : {}", paths.root.display());

    for path in &report.created_files {
        println!("  + Créé      : {}", path.display());
    }
    for path in &report.overwritten_files {
        println!("  ~ Écrasé    : {}", path.display());
    }
    for path in &report.kept_files {
        println!("  = Conservé  : {}", path.display());
    }
    Ok(())
}

fn handle_idea(paths: &BrandPaths, note: Option<String>) -> Result<()> {
    let claude_bin = ensure_claude_available()?;
    let context = read_required(&paths.context)?;
    let rules = read_required(&paths.rules)?;
    let ideas = load_ideas(&paths.ideas)?;

    let recent_start = ideas.len().saturating_sub(15);
    let recent_ideas = &ideas[recent_start..];

    let today = Local::now().date_naive();
    let next_id = next_idea_id(&ideas, today);
    let now_iso = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

    let system_prompt = build_idea_system_prompt(
        &context,
        &rules,
        recent_ideas,
        &paths.ideas,
        &next_id,
        &now_iso,
    );

    let before_bytes = read_ideas_fingerprint(&paths.ideas)?;
    run_claude_interactive(&claude_bin, &paths.root, &system_prompt, note.as_deref())?;
    let after_bytes = read_ideas_fingerprint(&paths.ideas)?;

    if before_bytes == after_bytes {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let should_extract = confirm_extract_idea(stdin.lock(), stdout.lock())?;
        if !should_extract {
            println!("Aucune idée enregistrée.");
            return Ok(());
        }

        eprintln!("Extraction de l'idée depuis la session en cours...");
        let raw = run_claude_continue_extract(
            &claude_bin,
            &paths.root,
            build_idea_extraction_prompt(),
        )?;
        let extracted = parse_extracted_idea(&raw)?;

        let current_ideas = load_ideas(&paths.ideas)?;
        let id = next_idea_id(&current_ideas, Local::now().date_naive());
        let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

        let idea = Idea {
            id: id.clone(),
            created_at,
            pillar: extracted.pillar,
            hook: extracted.hook,
            angle: extracted.angle,
            notes: extracted.notes,
            status: IdeaStatus::Pending,
            source_url: extracted.source_url,
        };

        append_idea(&paths.ideas, &idea)?;
        println!("Idée enregistrée : {} [{}] — {}", idea.id, idea.pillar, idea.hook);
    } else {
        let updated_ideas = load_ideas(&paths.ideas)
            .context("ideas.jsonl a été modifié pendant la session mais contient du JSON invalide")?;
        if let Some(last) = updated_ideas.last() {
            println!("Idée enregistrée : {} [{}] — {}", last.id, last.pillar, last.hook);
        }
    }

    Ok(())
}

fn handle_watch(
    paths: &BrandPaths,
    topic: Option<String>,
    focus: WatchFocus,
    count: usize,
) -> Result<()> {
    if count == 0 {
        bail!("--count doit être supérieur ou égal à 1");
    }

    let claude_bin = ensure_claude_available()?;
    let context = read_required(&paths.context)?;
    let rules = read_required(&paths.rules)?;
    let watch_rules = read_required(&paths.watch)?;
    let mut ideas = load_ideas(&paths.ideas)?;

    let recent_start = ideas.len().saturating_sub(20);
    let recent_ideas = &ideas[recent_start..];
    let today = Local::now().date_naive();

    let prompt = build_watch_prompt(
        &context,
        &rules,
        &watch_rules,
        recent_ideas,
        focus,
        topic.as_deref(),
        count,
        today,
    );

    eprintln!(
        "Veille en cours (focus: {}, max {} sujets)...",
        focus.as_str(),
        count
    );
    let raw = run_claude_watch(&claude_bin, &paths.root, &prompt)?;
    let proposals = parse_watch_proposals(&raw)?;

    if proposals.is_empty() {
        println!("Aucun sujet pertinent trouvé pour ces critères.");
        return Ok(());
    }

    println!();
    for (idx, item) in proposals.iter().enumerate() {
        println!(
            "[{}] [{}] {}",
            idx + 1,
            item.pillar.as_str().to_uppercase(),
            item.hook
        );
        println!("    Angle  : {}", item.angle);
        if !item.notes.is_empty() {
            println!("    Faits  : {}", item.notes);
        }
        println!("    Source : {}", item.source_url);
        println!();
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let selected = prompt_watch_selection(stdin.lock(), stdout.lock(), proposals.len())?;

    if selected.is_empty() {
        println!("Aucune idée ajoutée.");
        return Ok(());
    }

    let mut added_count = 0usize;
    for idx in selected {
        let proposal = &proposals[idx];
        let id = next_idea_id(&ideas, today);
        let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

        let idea = Idea {
            id,
            created_at,
            pillar: proposal.pillar,
            hook: proposal.hook.clone(),
            angle: proposal.angle.clone(),
            notes: proposal.notes.clone(),
            status: IdeaStatus::Pending,
            source_url: Some(proposal.source_url.clone()),
        };

        append_idea(&paths.ideas, &idea)?;
        ideas.push(idea);
        added_count += 1;
    }

    println!(
        "{} idée(s) ajoutée(s) dans {}.",
        added_count,
        paths.ideas.display()
    );
    Ok(())
}

fn handle_next(
    paths: &BrandPaths,
    sujet: Option<String>,
    pilier: Option<Pillar>,
    no_images: bool,
) -> Result<()> {
    let claude_bin = ensure_claude_available()?;
    let context = read_required(&paths.context)?;
    let rules = read_required(&paths.rules)?;
    let ideas = load_ideas(&paths.ideas)?;
    let today = Local::now().date_naive();
    let now_iso = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

    let (raw_response, draft_dir, idea_id, resolved_pillar, source_url) =
        if let Some(subject) = sujet {
            let prompt = build_next_prompt(
                &context,
                &rules,
                NextInput::FromTopic {
                    subject: &subject,
                    pillar: pilier,
                },
                today,
            );
            eprintln!("Génération du pack structuré sur sujet libre...");
            let raw = run_claude_next(&claude_bin, &paths.root, &prompt, false)?;
            let dir = unique_draft_dir(&paths.drafts_dir, today, "sujet", &subject);
            (raw, dir, None, pilier, None)
        } else {
            let excluded = recent_draft_pillars(&paths.drafts_dir, &ideas, 2)?;
            let Some(selected) = select_next_idea(&ideas, pilier, &excluded) else {
                match pilier {
                    Some(p) => bail!("Aucune idée 'pending' trouvée pour le pilier '{}'.", p),
                    None => bail!(
                        "Aucune idée 'pending' disponible. Lancez 'brand idea', 'brand watch' ou utilisez '--sujet'."
                    ),
                }
            };

            let allow_web_fetch = selected
                .source_url
                .as_deref()
                .is_some_and(|u| !u.trim().is_empty());

            let prompt =
                build_next_prompt(&context, &rules, NextInput::FromIdea(selected), today);
            eprintln!(
                "Génération du pack structuré pour {} [{}]...",
                selected.id, selected.pillar
            );
            let raw = run_claude_next(&claude_bin, &paths.root, &prompt, allow_web_fetch)?;
            let dir = unique_draft_dir(&paths.drafts_dir, today, &selected.id, &selected.hook);
            (
                raw,
                dir,
                Some(selected.id.clone()),
                Some(selected.pillar),
                selected.source_url.clone(),
            )
        };

    let pack = parse_next_pack(&raw_response)?;

    let assets_dir = draft_dir.join("assets");
    fs::create_dir_all(&assets_dir)
        .with_context(|| format!("Impossible de créer {}", assets_dir.display()))?;

    let mut manifest = DraftManifest {
        created_at: now_iso,
        date: today.format("%Y-%m-%d").to_string(),
        idea_id: idea_id.clone(),
        pillar: resolved_pillar.or(pack.pillar),
        hook: pack.hook,
        source_url,
        linkedin_post: pack.linkedin_post,
        facebook_post: pack.facebook_post,
        tiktok_script: pack.tiktok_script,
        assets: pack
            .assets
            .into_iter()
            .map(|a| ManifestAsset {
                filename: a.filename,
                platform: a.platform,
                placement: a.placement,
                aspect_ratio: a.aspect_ratio,
                prompt: a.prompt,
                status: AssetRenderStatus::Pending,
                error: None,
            })
            .collect(),
    };

    save_manifest(&draft_dir, &manifest)?;

    if !no_images {
        render_manifest_assets(paths, &draft_dir, &mut manifest, None, true, false)?;
    }

    save_manifest(&draft_dir, &manifest)?;
    write_post_md(&draft_dir, &manifest)?;

    if let Some(id) = idea_id.as_deref() {
        update_idea_status(&paths.ideas, id, IdeaStatus::Drafted)?;
    }

    println!("{}", draft_dir.display());
    Ok(())
}

fn handle_render(
    paths: &BrandPaths,
    raw_draft_dir: PathBuf,
    only: Option<String>,
    force: bool,
) -> Result<()> {
    let draft_dir = resolve_draft_dir(paths, raw_draft_dir);
    let mut manifest = load_manifest(&draft_dir)?;

    render_manifest_assets(
        paths,
        &draft_dir,
        &mut manifest,
        only.as_deref(),
        force,
        true,
    )?;

    save_manifest(&draft_dir, &manifest)?;
    write_post_md(&draft_dir, &manifest)?;

    let ok_count = manifest
        .assets
        .iter()
        .filter(|a| a.status == AssetRenderStatus::Ok)
        .count();
    println!(
        "Rendu terminé pour {} ({}/{} visuels OK).",
        draft_dir.display(),
        ok_count,
        manifest.assets.len()
    );
    Ok(())
}

fn resolve_draft_dir(paths: &BrandPaths, input: PathBuf) -> PathBuf {
    if input.exists() {
        return input;
    }
    if input.components().count() == 1 {
        let in_drafts = paths.drafts_dir.join(&input);
        if in_drafts.exists() {
            return in_drafts;
        }
    }
    input
}

fn render_manifest_assets(
    paths: &BrandPaths,
    draft_dir: &Path,
    manifest: &mut DraftManifest,
    only: Option<&str>,
    force: bool,
    strict_media_setup: bool,
) -> Result<()> {
    let assets_dir = draft_dir.join("assets");
    fs::create_dir_all(&assets_dir)
        .with_context(|| format!("Impossible de créer {}", assets_dir.display()))?;

    if let Some(target_file) = only
        && !manifest.assets.iter().any(|a| a.filename == target_file)
    {
        let available: Vec<&str> = manifest
            .assets
            .iter()
            .map(|a| a.filename.as_str())
            .collect();
        bail!(
            "Fichier '{}' introuvable dans manifest.json (disponibles : {})",
            target_file,
            available.join(", ")
        );
    }

    let media_setup = load_media_config(&paths.media)
        .and_then(|cfg| resolve_media_backend(&cfg).map(|backend| (cfg, backend)));

    let (media_cfg, backend) = match media_setup {
        Ok(pair) => pair,
        Err(err) => {
            if strict_media_setup {
                return Err(err);
            }
            let msg = format!("{:#}", err);
            eprintln!(
                "Avertissement : génération des images ignorée ({}). post.md sera tout de même créé.",
                msg
            );
            for asset in &mut manifest.assets {
                asset.status = AssetRenderStatus::Error;
                asset.error = Some(msg.clone());
            }
            return Ok(());
        }
    };

    let targets_total = manifest
        .assets
        .iter()
        .filter(|a| only.is_none_or(|t| t == a.filename))
        .count();

    let mut current_idx = 0usize;
    let mut made_call = false;
    for asset in &mut manifest.assets {
        if let Some(target_file) = only
            && asset.filename != target_file
        {
            continue;
        }

        current_idx += 1;
        let output_path = assets_dir.join(&asset.filename);

        if !force && asset.status == AssetRenderStatus::Ok && output_path.is_file() {
            eprintln!(
                "[{}/{}] Déjà présent : assets/{} (utilisez --force pour régénérer)",
                current_idx, targets_total, asset.filename
            );
            continue;
        }

        if made_call {
            let pause_secs = match &backend {
                ResolvedMediaBackend::Agy { .. } => 3,
                ResolvedMediaBackend::Omniroute { .. } | ResolvedMediaBackend::Claude { .. } => 1,
            };
            eprintln!("Pause anti rate-limit ({}s)...", pause_secs);
            thread::sleep(Duration::from_secs(pause_secs));
        }
        made_call = true;

        let result = match &backend {
            ResolvedMediaBackend::Omniroute { curl_bin, endpoint } => {
                eprintln!(
                    "[{}/{}] Génération via OmniRoute ({} -> {}) : assets/{}...",
                    current_idx, targets_total, endpoint.url, media_cfg.model, asset.filename
                );
                let prompt = build_omniroute_image_prompt(asset);
                run_omniroute_generate_image(
                    curl_bin,
                    endpoint,
                    &media_cfg,
                    &prompt,
                    &asset.aspect_ratio,
                    &output_path,
                )
            }
            ResolvedMediaBackend::Claude {
                claude_bin,
                mcp_tool,
            } => {
                eprintln!(
                    "[{}/{}] Génération via Claude MCP ({}) : assets/{}...",
                    current_idx, targets_total, mcp_tool, asset.filename
                );
                let prompt = build_claude_image_prompt(asset, &output_path);
                run_claude_generate_image(
                    claude_bin,
                    mcp_tool,
                    draft_dir,
                    &assets_dir,
                    &prompt,
                    &output_path,
                )
            }
            ResolvedMediaBackend::Agy { agy_bin } => {
                eprintln!(
                    "[{}/{}] Génération via {} ({}) : assets/{}...",
                    current_idx,
                    targets_total,
                    media_cfg.command,
                    media_cfg.effective_agy_model(),
                    asset.filename
                );
                let prompt = build_agy_image_prompt(asset, &output_path, &media_cfg.subagent_model);
                run_agy_generate_image_with_retry(
                    agy_bin,
                    &media_cfg,
                    draft_dir,
                    &assets_dir,
                    &prompt,
                    &output_path,
                )
            }
        };

        match result {
            Ok(()) => {
                asset.status = AssetRenderStatus::Ok;
                asset.error = None;
            }
            Err(ImageGenError::QuotaExhausted(msg)) => {
                eprintln!(
                    "Quota épuisé (429 / RESOURCE_EXHAUSTED) sur assets/{} — arrêt immédiat de la boucle de rendu : {}",
                    asset.filename, msg
                );
                asset.status = AssetRenderStatus::Error;
                asset.error = Some(msg);
                break;
            }
            Err(ImageGenError::Other(err)) => {
                let err_msg = format!("{:#}", err);
                eprintln!(
                    "Avertissement : échec de génération pour assets/{} — {}",
                    asset.filename, err_msg
                );
                asset.status = AssetRenderStatus::Error;
                asset.error = Some(err_msg);
            }
        }
    }

    Ok(())
}

fn write_post_md(draft_dir: &Path, manifest: &DraftManifest) -> Result<PathBuf> {
    let post_path = draft_dir.join("post.md");
    let content = render_post_markdown(manifest);
    fs::write(&post_path, content)
        .with_context(|| format!("Impossible d'écrire {}", post_path.display()))?;
    Ok(post_path)
}

fn handle_list(paths: &BrandPaths, all: bool) -> Result<()> {
    let ideas = load_ideas(&paths.ideas)?;
    let filtered: Vec<&Idea> = if all {
        ideas.iter().collect()
    } else {
        ideas
            .iter()
            .filter(|idea| idea.status == IdeaStatus::Pending)
            .collect()
    };

    if filtered.is_empty() {
        if all {
            println!("Aucune idée enregistrée dans {}.", paths.ideas.display());
        } else {
            println!("Aucune idée en attente ('pending'). Utilisez --all pour tout afficher.");
        }
        return Ok(());
    }

    let id_w = filtered
        .iter()
        .map(|i| i.id.chars().count())
        .max()
        .unwrap_or(2)
        .max(2);
    let pil_w = filtered
        .iter()
        .map(|i| i.pillar.as_str().chars().count())
        .max()
        .unwrap_or(6)
        .max(6);
    let st_w = filtered
        .iter()
        .map(|i| i.status.as_str().chars().count())
        .max()
        .unwrap_or(6)
        .max(6);

    println!(
        "{:<id_w$} | {:<pil_w$} | {:<st_w$} | ACCROCHE",
        "ID",
        "PILIER",
        "STATUT",
        id_w = id_w,
        pil_w = pil_w,
        st_w = st_w
    );
    println!(
        "{:-<id_w$}-+-{:-<pil_w$}-+-{:-<st_w$}-+---------",
        "",
        "",
        "",
        id_w = id_w,
        pil_w = pil_w,
        st_w = st_w
    );

    for idea in filtered {
        let hook = truncate_chars(&idea.hook, 72);
        println!(
            "{:<id_w$} | {:<pil_w$} | {:<st_w$} | {}",
            idea.id,
            idea.pillar.as_str(),
            idea.status.as_str(),
            hook,
            id_w = id_w,
            pil_w = pil_w,
            st_w = st_w
        );
    }

    Ok(())
}

fn handle_done(paths: &BrandPaths, id: &str) -> Result<()> {
    let updated = update_idea_status(&paths.ideas, id, IdeaStatus::Published)?;
    println!(
        "Idée {} marquée comme '{}' — {}",
        updated.id, updated.status, updated.hook
    );
    Ok(())
}

fn read_required(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("Impossible de lire {}", path.display()))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = single_line.chars().count();
    if count <= max_chars {
        return single_line;
    }
    let mut out: String = single_line.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}
