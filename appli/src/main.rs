//! Aria Vault : l'exe Windows. Le socle (crate aria-coeur, fonction `fenetre`) prépare le dossier de données,
//! propose l'installation, ouvre la fenêtre Tauri et tient tout le contrat ; l'appli lui donne son identité et ses
//! propres commandes, listées dans build.rs.

// Pas de console derrière la fenêtre, sauf en débogage.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod certificat;
mod coffre;
mod commandes;
mod disque;
mod dns;
mod moteur;
mod parametres;
mod relais;
mod releve;
mod reprise;
mod vaultwarden;

use aria_coeur::fenetre::{self, Appli};
use aria_coeur::identite::Identite;

/// La promesse de l'appli, en une phrase.
// Laissée sur une ligne quelle que soit sa longueur : init.ps1 y écrit une promesse de 200 caractères au plus, et
// rustfmt couperait la ligne au-delà de la largeur fixée par rustfmt.toml (issue #57).
#[rustfmt::skip]
const PROMESSE: &str = "Ton coffre de mots de passe Vaultwarden, en HTTPS, dans un seul exe Windows.";

/// Ce que l'appli dit d'elle-même, rempli par init.ps1.
const IDENTITE: Identite = Identite {
    nom: "Vault",
    promesse: PROMESSE,
    // La version de `[workspace.package]` dans Cargo.toml : celle de l'appli, pas celle du socle.
    version: env!("CARGO_PKG_VERSION"),
    en_fond: true,
};

fn main() {
    // Avant tout le reste, sans fenêtre : `Aria-Vault.exe --versions-embarquees <fichier>` écrit ce que l'exe
    // embarque, `Aria-Vault.exe --extraire-moteur <dossier>` en sort le moteur et le vérifie, `--essayer-moteur`
    // le lance, `--essayer-reprise <dossier> <rapport>` joue la reprise des données de la 0.8.x sur un dossier
    // désigné. La release s'en sert pour vérifier l'exe qu'elle livre.
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = vaultwarden::diagnostic(arguments.iter().cloned())
        .or_else(|| moteur::diagnostic(arguments.iter().cloned()))
        .or_else(|| reprise::diagnostic(arguments.iter().cloned(), IDENTITE))
    {
        std::process::exit(code);
    }
    fenetre::lancer(
        IDENTITE,
        Appli::new(
            tauri::generate_context!(),
            tauri::generate_handler![commandes::mesurer_disque, commandes::essayer_tache_longue],
        ),
    );
}
