use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

use crate::storage::Pillar;

#[derive(Debug, Parser)]
#[command(
    name = "brand",
    version,
    about = "CLI éditorial personnel pour Carlos Simporé propulsé par Claude Code & agy/neon"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WatchFocus {
    All,
    Tech,
    Africa,
    Innovators,
}

impl WatchFocus {
    pub fn as_str(self) -> &'static str {
        match self {
            WatchFocus::All => "all",
            WatchFocus::Tech => "tech",
            WatchFocus::Africa => "africa",
            WatchFocus::Innovators => "innovators",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            WatchFocus::All => {
                "Tous les axes de watch.md (architecture/logiciels d'entreprise, tech Afrique/Burkina Faso, stratégie produit & IA)"
            }
            WatchFocus::Tech => {
                "Architecture logicielle, échecs ERP/SaaS, limites du no-code, informatique de surface vs systèmes robustes, IA déterministe vs agents autonomes"
            }
            WatchFocus::Africa => {
                "Tech Afrique & Burkina Faso : startups locales, souveraineté numérique, solutions terrain à fort impact"
            }
            WatchFocus::Innovators => {
                "Jeunes innovateurs et talents tech africains/burkinabè qui construisent des projets concrets (pour nourrir les piliers spotlight et story)"
            }
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Initialise ~/.brand-cli/ avec context.md, rules.md, watch.md, media.json, ideas.jsonl et drafts/
    Init {
        /// Écrase les fichiers templates existants (context.md, rules.md, watch.md, media.json)
        #[arg(long)]
        force: bool,
    },

    /// Ouvre une session interactive Claude pour affiner et enregistrer une idée
    Idea {
        /// Intuition ou note de départ facultative
        #[arg(value_name = "NOTE_INITIALE")]
        note: Option<String>,
    },

    /// Recherche des actualités et projets récents sur internet et propose des idées prêtes à enregistrer
    Watch {
        /// Thème ou mot-clé spécifique à explorer
        #[arg(long)]
        topic: Option<String>,

        /// Axe de veille ciblé
        #[arg(long, value_enum, default_value_t = WatchFocus::All)]
        focus: WatchFocus,

        /// Nombre de sujets à proposer
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(usize))]
        count: usize,
    },

    /// Génère un dossier complet (post.md, manifest.json, assets/ via neon) depuis ideas.jsonl ou --sujet
    Next {
        /// Sujet libre pour générer un pack sans piocher dans ideas.jsonl
        #[arg(long)]
        sujet: Option<String>,

        /// Force le pilier éditorial ciblé
        #[arg(long, value_enum)]
        pilier: Option<Pillar>,

        /// Génère uniquement post.md et manifest.json sans appeler neon pour les images
        #[arg(long)]
        no_images: bool,
    },

    /// Génère ou régénère les images via neon à partir d'un dossier draft existant
    Render {
        /// Chemin du dossier draft contenant manifest.json
        #[arg(value_name = "CHEMIN_DOSSIER_DRAFT")]
        draft_dir: PathBuf,

        /// Ne traiter qu'un nom de fichier précis dans manifest.json
        #[arg(long)]
        only: Option<String>,

        /// Régénère même si l'image existe déjà et est marquée OK
        #[arg(long)]
        force: bool,
    },

    /// Affiche les idées enregistrées (uniquement 'pending' par défaut)
    List {
        /// Affiche toutes les idées (pending, drafted, published)
        #[arg(long)]
        all: bool,
    },

    /// Marque une idée comme publiée ('published')
    Done {
        /// Identifiant de l'idée (ex: id_20261201_01)
        id: String,
    },
}
