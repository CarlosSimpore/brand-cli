use chrono::NaiveDate;
use std::fmt::Write as _;
use std::path::Path;

use crate::cli::WatchFocus;
use crate::storage::{AssetPlatform, DraftManifest, Idea, ManifestAsset, Pillar};

pub const DEFAULT_CONTEXT_MD: &str = r#"# Contexte Éditorial — Carlos Simporé

## Identité & Positionnement
- **Nom :** Carlos Simporé
- **Rôle :** Stratège tech & fondateur de **Scalario** (plateforme d'ingénierie de systèmes métier).
- **Combat principal :** Dénoncer et remplacer **« l'informatique de surface »** — les empilements fragiles d'outils déconnectés, les tableurs critiques non maîtrisés, le no-code bricolé et les logiciels plaqués sans compréhension des flux réels de l'entreprise.
- **Posture :** Ingénieur et stratège de terrain, lucide, exigeant sur la robustesse des systèmes, accessible pour les dirigeants non techniques et inspirant pour la nouvelle génération de bâtisseurs tech.

## Audiences cibles
1. **Décideurs & DG de PME :** Cherchent de la maîtrise opérationnelle, de la fiabilité et du ROI concret, pas du jargon technique ni des promesses magiques.
2. **Entrepreneurs locaux (Afrique de l'Ouest / Burkina Faso & diaspora) :** Ont besoin de systèmes pragmatiques, souverains et adaptés aux contraintes réelles du terrain.
3. **Jeunes talents tech :** Développeurs, designers, fondateurs émergents qui veulent passer du simple codage de surface à une vraie pensée système.

## Voix & Ton
- Direct, structuré, ancré dans le réel, sans emphase creuse ni buzzwords vides.
- Pédagogique sans condescendance : partir d'une situation vécue, nommer la faille structurelle, proposer une bascule claire (« Au lieu de X, faites Y »).
- Sobre et élégant dans la forme ; exigence d'exactitude factuelle absolue.
"#;

pub const DEFAULT_RULES_MD: &str = r#"# Règles Éditoriales & Lignes Rouges

## 1. Les 5 piliers éditoriaux
- **`edu` — Éducatif (« Au lieu de X, faites Y ») :** Déconstruire une mauvaise habitude numérique ou organisationnelle et montrer la bascule architecturale ou méthodologique qui change tout.
- **`story` — Storytelling terrain & événements tech :** Récits concrets tirés de rencontres, conférences, chantiers ou observations terrain, centrés sur la leçon humaine et systémique.
- **`spotlight` — Coup de projecteur :** Mettre en lumière un jeune innovateur, une équipe ou une initiative tech locale/africaine qui construit des solutions solides et utiles.
- **`vision` — Prise de position :** Opinion tranchée et argumentée sur l'évolution du logiciel, de l'IA, de la souveraineté numérique ou de l'ingénierie métier.
- **`coulisses` — Principes d'architecture sans secrets :** Partager la philosophie de conception, les choix structurants et les standards de qualité derrière des systèmes robustes, sans jamais exposer de secrets techniques.

## 2. Formats cibles par réseau
- **LinkedIn (150–250 mots) :**
  - Accroche forte en 1 à 2 lignes qui crée la tension.
  - Analyse claire, aérée, pragmatique (pas de pavés).
  - Question finale ouverte qui invite dirigeants et praticiens à réagir.
- **Facebook (100–180 mots) :**
  - Récit direct et chaleureux, orienté entrepreneurs et réalités locales.
  - Message concret et immédiatement transposable, conclu par une question ouverte simple.
- **TikTok Face-Cam (45–60 secondes) :**
  - Script rythmé à dire face caméra avec les 4 tranches temporelles obligatoires :
    - `0-4s` : Crochet
    - `4-20s` : Problème réel
    - `20-45s` : Bascule « Au lieu de... »
    - `45-60s` : Phrase signature
  - Chaque tranche doit indiquer explicitement quel visuel de `assets/` incruster en B-roll ou écran partagé.

## 3. Charte visuelle obligatoire (`neon`)
- **Direction artistique :** Éditorial tech minimaliste et stratégique, rendu plat et net (style Stripe Press / MIT Tech Review).
- **Palette stricte :** Fond bleu nuit profond (`#0B132B`), éléments/lignes blanc cassé (`#F8FAFC`), accents or ambré (`#F59E0B`).
- **Ratios :** `"4:5"` pour LinkedIn/Facebook, `"9:16"` pour les assets TikTok.
- **Ergonomie TikTok (`9:16`) :** Laisser de l'espace libre en bas et sur le bord droit (zones occupées par l'interface TikTok) et privilégier des schémas/métaphores visuelles épurés sans texte surchargé.
- **Interdiction absolue :** Ne jamais faire apparaître le nom « Scalario » ou un logo produit sur les visuels.

## 4. Lignes rouges absolues (CONFIDENTIALITÉ & ÉTHIQUE)
1. **Aucun secret technique :** Ne jamais divulguer les mécanismes internes du compilateur, des structures de données ou du moteur d'exécution de Scalario.
2. **Protection des partenaires :** Ne jamais citer le nom d'une entreprise partenaire ou pilote sans mention explicite d'autorisation dans les notes de l'idée.
3. **Zéro autopromotion déguisée :** Ne jamais faire de promotion commerciale directe dans les contenus `edu` ou `vision`, et ne jamais placer de nom de produit sur les visuels.
"#;

pub const DEFAULT_WATCH_MD: &str = r#"# Axes de Veille Éditoriale

1. **Architecture & logiciels d'entreprise** : échecs de projets ERP/SaaS, limites du no-code, débats « informatique de surface » vs systèmes robustes, IA déterministe vs agents autonomes.
2. **Tech Afrique & Burkina Faso** : startups, jeunes innovateurs locaux/africains, initiatives de souveraineté numérique, solutions terrain à fort impact (pour nourrir les piliers `spotlight` et `story`).
3. **Stratégie produit & IA** : nouvelles façons de concevoir des systèmes métier, décisions d'architecture contre-intuitives.
"#;

pub const DEFAULT_MEDIA_JSON: &str = r#"{
  "provider": "omniroute",
  "base_url": "http://localhost:20128",
  "endpoint": "/v1/images/generations",
  "api_key_env": "ANTHROPIC_AUTH_TOKEN",
  "claude_settings_path": "~/.claude/settings.json",
  "model": "antigravity/gemini-3.1-flash-image",
  "command": "agy",
  "agy_model": "gemini-4-neon-medium",
  "subagent_model": "inherit",
  "extra_args": [
    "--dangerously-skip-permissions"
  ],
  "timeout_secs": 180,
  "claude_mcp_tool": ""
}
"#;

pub enum NextInput<'a> {
    FromIdea(&'a Idea),
    FromTopic {
        subject: &'a str,
        pillar: Option<Pillar>,
    },
}

pub fn build_idea_system_prompt(
    context: &str,
    rules: &str,
    recent_ideas: &[Idea],
    ideas_path: &Path,
    next_id: &str,
    now_iso: &str,
) -> String {
    let mut recent_block = String::new();
    if recent_ideas.is_empty() {
        recent_block.push_str("(Aucune idée enregistrée pour le moment.)\n");
    } else {
        for idea in recent_ideas {
            let _ = writeln!(
                recent_block,
                "- [{}] ({} | {}) {} — {}",
                idea.id, idea.pillar, idea.status, idea.hook, idea.angle
            );
        }
    }

    format!(
        r#"Tu es le rédacteur en chef stratégique de Carlos Simporé.

Voici son contexte et ses règles éditoriales :
<context>
{context}
</context>

<rules>
{rules}
</rules>

Voici les dernières idées déjà présentes dans la banque (pour éviter les doublons) :
<recent_ideas>
{recent_block}
</recent_ideas>

Ta mission pendant cette session interactive :
1. Discute brièvement et efficacement avec Carlos (2 à 4 échanges max) pour transformer son intuition brute en un angle éditorial fort (« Au lieu de X, faites Y » ou leçon terrain claire), choisir le bon pilier (`edu`, `story`, `spotlight`, `vision` ou `coulisses`) et vérifier le strict respect des lignes rouges de confidentialité (aucun mécanisme interne compilateur/structures/moteur d'exécution, aucun nom de client/partenaire sans autorisation explicite, aucune promo commerciale directe en `edu`/`vision`).
2. Dès que Carlos valide l'angle ou écrit « enregistre » (ou équivalent), ajoute **une seule ligne JSON valide** à la fin du fichier `{ideas_path}` en utilisant exactement ce format (une seule ligne, pas de JSON multi-lignes) :
{{"id":"{next_id}","created_at":"{now_iso}","pillar":"edu","hook":"...","angle":"...","notes":"...","status":"pending","source_url":null}}
   - `pillar` doit être exactement l'un de : `edu`, `story`, `spotlight`, `vision`, `coulisses`.
   - `status` doit être `"pending"`.
   - `source_url` doit être `null` ou une URL réelle citée dans l'échange.
3. Une fois la ligne ajoutée au fichier, confirme explicitement à Carlos que l'idée `{next_id}` est enregistrée dans `{ideas_path}` et qu'il peut taper `/exit` pour quitter."#,
        context = context.trim(),
        rules = rules.trim(),
        recent_block = recent_block.trim_end(),
        ideas_path = ideas_path.display(),
        next_id = next_id,
        now_iso = now_iso,
    )
}

pub fn build_idea_extraction_prompt() -> &'static str {
    r#"L'utilisateur n'a pas encore enregistré l'idée dans ideas.jsonl avant de quitter la session.
Extrais l'idée principale discutée dans cette conversation et retourne STRICTEMENT un seul objet JSON valide, sans texte autour ni bloc markdown, avec exactement ces champs :
{
  "pillar": "edu | story | spotlight | vision | coulisses",
  "hook": "phrase d'accroche principale percutante",
  "angle": "résumé de la bascule stratégique (Au lieu de X, faites Y) ou leçon terrain",
  "notes": "détails complémentaires utiles issus de la discussion, en respectant les règles de confidentialité",
  "source_url": null
}
Utilise uniquement une URL réelle mentionnée dans la conversation pour `source_url`, sinon `null`."#
}

#[allow(clippy::too_many_arguments)]
pub fn build_watch_prompt(
    context: &str,
    rules: &str,
    watch_rules: &str,
    recent_ideas: &[Idea],
    focus: WatchFocus,
    topic: Option<&str>,
    count: usize,
    today: NaiveDate,
) -> String {
    let mut recent_block = String::new();
    if recent_ideas.is_empty() {
        recent_block.push_str("(Aucune idée existante.)\n");
    } else {
        for idea in recent_ideas {
            let url_info = idea
                .source_url
                .as_deref()
                .map(|u| format!(" [source: {}]", u))
                .unwrap_or_default();
            let _ = writeln!(
                recent_block,
                "- [{}] ({}) {} — {}{}",
                idea.id, idea.pillar, idea.hook, idea.angle, url_info
            );
        }
    }

    let topic_instruction = match topic {
        Some(t) if !t.trim().is_empty() => {
            format!("- **Thème prioritaire demandé :** {}\n", t.trim())
        }
        _ => String::new(),
    };

    format!(
        r#"Tu es le veilleur stratégique et rédacteur en chef de Carlos Simporé.
Date du jour (système) : {today}

<context>
{context}
</context>

<rules>
{rules}
</rules>

<watch_axes>
{watch_rules}
</watch_axes>

Idées déjà enregistrées récemment (à ne PAS répéter) :
<recent_ideas>
{recent_block}
</recent_ideas>

Consignes de recherche :
- **Focus demandé (`--focus {focus_key}`) :** {focus_desc}
{topic_instruction}- **Nombre exact de sujets à retourner :** {count}
- Utilise `WebSearch` (et `WebFetch` si besoin pour vérifier le contenu exact) afin de trouver des faits, annonces, débats ou projets tech **récents** par rapport au {today}.
- Exigence stricte de véracité : ne sélectionne QUE des faits réels vérifiés sur le web avec une véritable URL (`https://...`) obtenue depuis tes recherches. N'invente jamais une nouvelle, un projet ou une URL.
- Transforme chaque actualité en un angle de stratège fidèle au positionnement de Carlos (bascule « Au lieu de X, faites Y », critique constructive de l'informatique de surface, ou coup de projecteur sur un jeune innovateur), tout en respectant les lignes rouges de confidentialité.

Format de réponse OBLIGATOIRE :
Retourne STRICTEMENT un tableau JSON valide de {count} objets (sans texte introductif ni commentaire final) respectant ce schéma exact :
[
  {{
    "pillar": "edu | story | spotlight | vision | coulisses",
    "hook": "Phrase d'accroche forte en français",
    "angle": "Résumé de la bascule stratégique (Au lieu de X, faites Y) ou leçon terrain",
    "notes": "Résumé factuel court et précis de la source (avec dates/chiffres vérifiés si pertinents)",
    "source_url": "https://..."
  }}
]"#,
        today = today.format("%Y-%m-%d"),
        context = context.trim(),
        rules = rules.trim(),
        watch_rules = watch_rules.trim(),
        recent_block = recent_block.trim_end(),
        focus_key = focus.as_str(),
        focus_desc = focus.description(),
        topic_instruction = topic_instruction,
        count = count,
    )
}

pub fn build_next_prompt(
    context: &str,
    rules: &str,
    input: NextInput<'_>,
    today: NaiveDate,
) -> String {
    let date_str = today.format("%Y-%m-%d").to_string();

    let (idea_block, source_instruction) = match input {
        NextInput::FromIdea(idea) => {
            let source_url = idea.source_url.as_deref().filter(|s| !s.trim().is_empty());
            let src_instr = match source_url {
                Some(url) => format!(
                    "\n- **Source factuelle associée :** {url}\n  Si besoin, utilise `WebFetch` sur cette URL pour vérifier un détail factuel avant de rédiger."
                ),
                None => String::new(),
            };
            let block = format!(
                "ID : {}\nPilier : {} ({})\nAccroche : {}\nAngle stratégique : {}\nNotes : {}",
                idea.id,
                idea.pillar,
                idea.pillar.label(),
                idea.hook,
                idea.angle,
                if idea.notes.trim().is_empty() {
                    "(aucune)"
                } else {
                    idea.notes.trim()
                }
            );
            (block, src_instr)
        }
        NextInput::FromTopic { subject, pillar } => {
            let pillar_str = pillar
                .map(|p| format!("{} ({})", p, p.label()))
                .unwrap_or_else(|| {
                    "à choisir parmi edu, story, spotlight, vision, coulisses".to_string()
                });
            let block = format!(
                "Sujet libre demandé : {}\nPilier cible : {}",
                subject.trim(),
                pillar_str
            );
            (block, String::new())
        }
    };

    format!(
        r#"Tu es le rédacteur stratégique et directeur artistique de Carlos Simporé.
Génère aujourd'hui ({date_str}) un pack complet structuré à partir des éléments ci-dessous.

<context>
{context}
</context>

<rules>
{rules}
</rules>

<subject>
{idea_block}
</subject>{source_instruction}

Règles impératives de rédaction & direction artistique :
1. Respecte strictement les lignes rouges de confidentialité (aucun détail interne compilateur/structures/moteur d'exécution, aucun nom de client/partenaire sans autorisation, zéro promo commerciale directe en `edu`/`vision`).
2. `linkedin_post` : 150 à 250 mots, accroche forte, analyse claire, question finale ouverte.
3. `facebook_post` : 100 à 180 mots, récit direct orienté entrepreneurs, question ouverte.
4. `tiktok_script` : 4 segments couvrant `0-4s`, `4-20s`, `20-45s`, `45-60s`. Chaque segment indique son `visual_cue` explicite référençant un fichier de `assets/` (ex: `[INCRUSTATION: assets/03_tiktok_broll_probleme.png — plein écran 3s]`).
5. `assets` : liste de **3 à 4 objets visuels maximum** :
   - Chaque `filename` est un nom `.png` simple sans chemin (ex: `01_linkedin_main.png`, `02_facebook_main.png`, `03_tiktok_broll_probleme.png`, `04_tiktok_broll_solution.png`). Tu peux mutualiser LinkedIn & Facebook avec `"linkedin+facebook"` si pertinent.
   - `platform` doit être exactement l'un de : `"linkedin"`, `"facebook"`, `"linkedin+facebook"`, `"tiktok_montage"`.
   - `aspect_ratio` doit être `"4:5"` pour LinkedIn/Facebook, et `"9:16"` pour les assets `"tiktok_montage"`.
   - `prompt` (en anglais, optimisé pour le modèle d'image `neon`) doit IMPÉRATIVEMENT inclure :
     * Minimalist strategic tech editorial illustration, crisp flat geometric style (Stripe Press / MIT Tech Review editorial aesthetic).
     * Deep midnight navy blue background (`#0B132B`), off-white architectural/diagram elements (`#F8FAFC`), and amber gold focal accents (`#F59E0B`).
     * NO text clutter, NO product logos, NEVER include the word "Scalario".
     * For `"9:16"` TikTok assets: explicitly specify generous clean negative space along the bottom 25% and right 20% edges (safe zone for TikTok UI overlays) and focus on clean visual metaphors/diagrams without dense text.

Format de réponse OBLIGATOIRE :
Retourne STRICTEMENT un seul objet JSON valide (sans texte introductif ni commentaire autour) avec exactement ces champs :
{{
  "pillar": "edu | story | spotlight | vision | coulisses",
  "hook": "Phrase d'accroche synthétique",
  "linkedin_post": "...",
  "facebook_post": "...",
  "tiktok_script": [
    {{
      "time_range": "0-4s",
      "label": "Crochet",
      "spoken_text": "...",
      "visual_cue": "[FACE-CAM + TEXTE ÉCRAN ou INCRUSTATION: assets/...]"
    }},
    {{
      "time_range": "4-20s",
      "label": "Problème réel",
      "spoken_text": "...",
      "visual_cue": "[INCRUSTATION: assets/03_tiktok_broll_probleme.png — plein écran 3s]"
    }},
    {{
      "time_range": "20-45s",
      "label": "Bascule Au lieu de...",
      "spoken_text": "...",
      "visual_cue": "[ÉCRAN PARTAGÉ: assets/04_tiktok_broll_solution.png — haut de l'écran]"
    }},
    {{
      "time_range": "45-60s",
      "label": "Phrase signature",
      "spoken_text": "...",
      "visual_cue": "[FACE-CAM]"
    }}
  ],
  "assets": [
    {{
      "filename": "01_linkedin_main.png",
      "platform": "linkedin+facebook",
      "placement": "Image principale du post LinkedIn et Facebook",
      "aspect_ratio": "4:5",
      "prompt": "..."
    }}
  ]
}}"#,
        date_str = date_str,
        context = context.trim(),
        rules = rules.trim(),
        idea_block = idea_block,
        source_instruction = source_instruction,
    )
}

pub fn build_omniroute_image_prompt(asset: &ManifestAsset) -> String {
    let tiktok_safe = if asset.aspect_ratio.trim() == "9:16" {
        " Keep generous clean uncluttered negative space along the bottom 25% and right 20% edges (TikTok UI safe zone), avoid overloaded text."
    } else {
        ""
    };

    format!(
        "{prompt} — Art direction: minimalist strategic tech editorial illustration, crisp flat geometric style (Stripe Press / MIT Tech Review), deep midnight navy blue background (#0B132B), crisp off-white elements (#F8FAFC), warm amber gold accents (#F59E0B). Strictly NO Scalario wordmark, NO brand names, NO product logos, NO watermarks.{tiktok_safe}",
        prompt = asset.prompt.trim(),
        tiktok_safe = tiktok_safe
    )
}

pub fn build_claude_image_prompt(asset: &ManifestAsset, output_path: &Path) -> String {
    let tiktok_safe = if asset.aspect_ratio.trim() == "9:16" {
        "- TikTok 9:16 framing: leave clean uncluttered negative space on the bottom 25% and right 20% edge, no overloaded text.\n"
    } else {
        ""
    };

    format!(
        r#"Generate exactly ONE PNG image using your available image generation MCP tool and save the resulting PNG file directly to `{output_path}`.

Image specifications:
- Aspect ratio: {aspect_ratio}
- Art direction: Minimalist strategic tech editorial illustration, crisp flat vector aesthetic (Stripe Press / MIT Tech Review).
- Palette: deep midnight navy blue background (#0B132B), off-white elements (#F8FAFC), amber gold accents (#F59E0B).
- Exclusions: NO "Scalario" wordmark, NO brand names, NO product logos, NO watermarks.
{tiktok_safe}- Visual prompt: {prompt}

Save the PNG to `{output_path}` and reply only with `{output_path}`."#,
        output_path = output_path.display(),
        aspect_ratio = asset.aspect_ratio,
        tiktok_safe = tiktok_safe,
        prompt = asset.prompt.trim(),
    )
}

pub fn build_agy_image_prompt(
    asset: &ManifestAsset,
    output_path: &Path,
    subagent_model: &str,
) -> String {
    let tiktok_safe = if asset.aspect_ratio.trim() == "9:16" {
        "- TikTok 9:16 framing constraint: leave clean uncluttered negative space on the bottom 25% and right 20% edge (TikTok UI safe zone), no overloaded text.\n"
    } else {
        ""
    };

    format!(
        r#"Use the `image-generator` subagent (Model="{subagent_model}") to generate exactly ONE image and save the PNG file directly to `{output_path}`.

CRITICAL EXECUTION RULES (MUST FOLLOW):
1. Run `image-generator` synchronously and wait until it completely finishes and delivers its final output.
2. NEVER launch `image-generator` and return early with messages like "Generating the image now..." or "I have launched the image-generator subagent...". Do NOT end your turn while generation is still in progress.
3. Before replying, run a verification command (`run_command`) to confirm `{output_path}` exists and is non-empty (`test -s "{output_path}"`). If the subagent is still writing, wait/check until it completes; if it saved the image under another path or filename, copy or move (`mv` or `cp`) that PNG file directly to `{output_path}` and re-verify `test -s "{output_path}"`.

Image specifications:
- Aspect ratio: {aspect_ratio}
- Art direction (MANDATORY): Minimalist strategic tech editorial illustration, crisp flat vector/editorial aesthetic (Stripe Press / MIT Tech Review style).
- Strict color palette: deep midnight navy blue background (#0B132B), crisp off-white elements (#F8FAFC), warm amber gold accents (#F59E0B).
- Strict exclusions: NO "Scalario" wordmark, NO brand names, NO product logos, NO watermarks.
{tiktok_safe}- Visual prompt: {prompt}

Only after `test -s "{output_path}"` succeeds, reply with `{output_path}`."#,
        subagent_model = subagent_model,
        output_path = output_path.display(),
        aspect_ratio = asset.aspect_ratio,
        tiktok_safe = tiktok_safe,
        prompt = asset.prompt.trim(),
    )
}

pub fn render_post_markdown(manifest: &DraftManifest) -> String {
    let mut out = String::new();

    let _ = writeln!(out, "# Pack Éditorial — {}\n", manifest.hook);
    let _ = writeln!(out, "- **Date :** {}", manifest.date);
    if let Some(pillar) = manifest.pillar {
        let _ = writeln!(out, "- **Pilier :** {} ({})", pillar, pillar.label());
    }
    if let Some(id) = manifest.idea_id.as_deref() {
        let _ = writeln!(out, "- **ID idée :** {}", id);
    } else {
        let _ = writeln!(out, "- **ID idée :** sujet-libre");
    }
    if let Some(url) = manifest.source_url.as_deref().filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(out, "- **Source :** {}", url);
    }

    let _ = writeln!(out, "\n## Tableau de déploiement des médias\n");
    let _ = writeln!(out, "| Fichier | Plateforme | Emplacement exact | Statut |");
    let _ = writeln!(out, "| --- | --- | --- | --- |");

    for asset in &manifest.assets {
        let status_cell = match (&asset.status, &asset.error) {
            (crate::storage::AssetRenderStatus::Error, Some(err)) => {
                format!("Erreur ({})", sanitize_md_cell(err))
            }
            _ => asset.status.display_label().to_string(),
        };
        let _ = writeln!(
            out,
            "| `assets/{}` | `{}` | {} ({}) | {} |",
            sanitize_md_cell(&asset.filename),
            asset.platform.as_str(),
            sanitize_md_cell(&asset.placement),
            sanitize_md_cell(&asset.aspect_ratio),
            status_cell
        );
    }

    let _ = writeln!(out, "\n---\n\n## LinkedIn\n");
    let li_assets = collect_platform_assets(&manifest.assets, |p| p.includes_linkedin());
    if li_assets.is_empty() {
        let _ = writeln!(out, "*Visuel à joindre : aucun asset LinkedIn déclaré.*\n");
    } else {
        for asset in li_assets {
            let _ = writeln!(
                out,
                "- **Visuel à joindre :** `assets/{}` — {}",
                asset.filename, asset.placement
            );
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "{}\n", manifest.linkedin_post.trim());

    let _ = writeln!(out, "---\n\n## Facebook\n");
    let fb_assets = collect_platform_assets(&manifest.assets, |p| p.includes_facebook());
    if fb_assets.is_empty() {
        let _ = writeln!(out, "*Visuel à joindre : aucun asset Facebook déclaré.*\n");
    } else {
        for asset in fb_assets {
            let _ = writeln!(
                out,
                "- **Visuel à joindre :** `assets/{}` — {}",
                asset.filename, asset.placement
            );
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "{}\n", manifest.facebook_post.trim());

    let _ = writeln!(out, "---\n\n## Script & Guide de montage TikTok\n");
    let tiktok_assets =
        collect_platform_assets(&manifest.assets, |p| p == AssetPlatform::TiktokMontage);
    if !tiktok_assets.is_empty() {
        let _ = writeln!(out, "**Assets dédiés au montage (`9:16`) :**");
        for asset in tiktok_assets {
            let _ = writeln!(
                out,
                "- `assets/{}` — {}",
                asset.filename, asset.placement
            );
        }
        let _ = writeln!(out);
    }

    for seg in &manifest.tiktok_script {
        let heading = if seg.label.trim().is_empty() {
            format!("[{}]", seg.time_range.trim())
        } else {
            format!("[{}] {}", seg.time_range.trim(), seg.label.trim())
        };
        let _ = writeln!(out, "### {}", heading);
        if !seg.visual_cue.trim().is_empty() {
            let _ = writeln!(out, "- **Montage :** {}", seg.visual_cue.trim());
        }
        let _ = writeln!(out, "- **Face-cam :** {}\n", seg.spoken_text.trim());
    }

    out
}

fn collect_platform_assets<F>(assets: &[ManifestAsset], predicate: F) -> Vec<&ManifestAsset>
where
    F: Fn(AssetPlatform) -> bool,
{
    assets.iter().filter(|a| predicate(a.platform)).collect()
}

fn sanitize_md_cell(s: &str) -> String {
    s.replace('|', "\\|")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{AssetRenderStatus, TikTokSegment};

    #[test]
    fn render_post_markdown_includes_deployment_table_and_platforms() {
        let manifest = DraftManifest {
            created_at: "2026-12-01T11:30:00Z".to_string(),
            date: "2026-12-01".to_string(),
            idea_id: Some("id_20261201_01".to_string()),
            pillar: Some(Pillar::Edu),
            hook: "Pourquoi vos tableurs ralentissent vos décisions".to_string(),
            source_url: Some("https://example.com/etude".to_string()),
            linkedin_post: "Texte LinkedIn complet.".to_string(),
            facebook_post: "Texte Facebook complet.".to_string(),
            tiktok_script: vec![
                TikTokSegment {
                    time_range: "0-4s".to_string(),
                    label: "Crochet".to_string(),
                    spoken_text: "Votre entreprise tourne sur 12 fichiers Excel.".to_string(),
                    visual_cue: "[INCRUSTATION: assets/03_tiktok_broll_probleme.png — plein écran 3s]".to_string(),
                },
            ],
            assets: vec![
                ManifestAsset {
                    filename: "01_linkedin_main.png".to_string(),
                    platform: AssetPlatform::LinkedinFacebook,
                    placement: "Image principale du post".to_string(),
                    aspect_ratio: "4:5".to_string(),
                    prompt: "Minimalist diagram".to_string(),
                    status: AssetRenderStatus::Ok,
                    error: None,
                },
                ManifestAsset {
                    filename: "03_tiktok_broll_probleme.png".to_string(),
                    platform: AssetPlatform::TiktokMontage,
                    placement: "B-roll 0-4s".to_string(),
                    aspect_ratio: "9:16".to_string(),
                    prompt: "Vertical diagram".to_string(),
                    status: AssetRenderStatus::Error,
                    error: Some("timeout agy".to_string()),
                },
            ],
        };

        let md = render_post_markdown(&manifest);
        assert!(md.contains("## Tableau de déploiement des médias"));
        assert!(md.contains("| `assets/01_linkedin_main.png` | `linkedin+facebook` | Image principale du post (4:5) | OK |"));
        assert!(md.contains("| `assets/03_tiktok_broll_probleme.png` | `tiktok_montage` | B-roll 0-4s (9:16) | Erreur (timeout agy) |"));
        assert!(md.contains("- **Source :** https://example.com/etude"));
        assert!(md.contains("## LinkedIn"));
        assert!(md.contains("- **Visuel à joindre :** `assets/01_linkedin_main.png`"));
        assert!(md.contains("## Facebook"));
        assert!(md.contains("## Script & Guide de montage TikTok"));
        assert!(md.contains("[INCRUSTATION: assets/03_tiktok_broll_probleme.png — plein écran 3s]"));
    }
}
