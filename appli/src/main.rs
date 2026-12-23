//! Aria Vault : l'exe Windows. Le socle (crate aria-coeur, fonction `fenetre`) prépare le dossier de données,
//! propose l'installation, ouvre la fenêtre Tauri et tient tout le contrat ; l'appli lui donne son identité et ses
//! propres commandes, listées dans build.rs.

// Pas de console derrière la fenêtre, sauf en débogage.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod carnet;
mod certificat;
mod coffre;
mod courriel;
mod dns;
mod eveil;
mod ipdyn;
mod moteur;
mod occupant;
mod parametres;
mod relais;
mod releve;
mod reprise;
mod sauvegarde;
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
    // Les arguments en texte, pour le greffon du coffre (`--sans-coffre`) ; un argument qui n'est pas de l'Unicode ne
    // peut être aucun des nôtres.
    let arguments_texte: Vec<String> = arguments
        .iter()
        .filter_map(|a| a.to_str().map(str::to_owned))
        .collect();
    fenetre::lancer(
        IDENTITE,
        Appli::new(
            tauri::generate_context!(),
            tauri::generate_handler![
                coffre::commandes::etat_du_coffre,
                coffre::commandes::fermer_l_ancienne_version,
                coffre::commandes::reprendre_les_donnees,
                coffre::commandes::demarrer_le_coffre,
                coffre::commandes::arreter_le_coffre,
                coffre::commandes::appliquer_les_reglages,
                coffre::commandes::obtenir_le_certificat,
                coffre::commandes::ouvrir_le_coffre,
                coffre::reglages::liste_des_fournisseurs,
                coffre::reglages::lire_les_reglages_du_coffre,
                coffre::reglages::enregistrer_le_domaine,
                coffre::reglages::enregistrer_les_identifiants_dns,
                coffre::services::enregistrer_le_push,
                coffre::services::desactiver_le_push,
                coffre::services::regler_un_interrupteur_du_coffre,
                coffre::smtp::enregistrer_le_smtp,
                coffre::smtp::desactiver_le_smtp,
                coffre::smtp::tester_le_smtp,
                coffre::sauvegardes::lire_les_sauvegardes,
                coffre::sauvegardes::regler_le_dossier_des_sauvegardes,
                coffre::sauvegardes::ouvrir_le_dossier_des_sauvegardes,
                coffre::sauvegardes::regler_le_chiffrement_des_sauvegardes,
                coffre::sauvegardes::sauvegarder_maintenant,
                coffre::sauvegardes::restaurer_une_sauvegarde,
                coffre::sauvegardes::importer_un_ancien_coffre,
                coffre::export::exporter_les_reglages,
                coffre::export::importer_les_reglages,
                coffre::ip::lire_l_ip,
                coffre::ip::verifier_l_ip_maintenant,
            ],
        )
        // Les réglages de Vault (domaine, e-mail, serveur d'envoi) ne sortent pas dans le diagnostic ; `carnet` en
        // fait autant pour les lignes du journal.
        .diagnostic_sans_reglages_propres()
        // « Ouvrir le coffre » dans le menu de l'icône (voir `coffre::presence`).
        .menu_icone(coffre::presence::MENU)
        .sur_menu(coffre::commandes::sur_menu)
        // Le service du coffre : son état, son démarrage, sa surveillance, son arrêt (voir `coffre::greffon`).
        .preparer(move |constructeur| constructeur.plugin(coffre::greffon::greffon(arguments_texte))),
    );
}
