// Prépare la compilation Tauri : icône et version dans l'exe, et une autorisation par commande. Une commande absente
// de ces listes n'est pas appelable depuis l'interface, même si le code Rust l'expose.
//
// Les commandes du socle viennent du socle lui-même (DEP_ARIA_COEUR_COMMANDES, publiée par son build.rs) : l'appli
// ne liste que les siennes.
//
// Prépare aussi Vaultwarden à embarquer : voir `preparer_vaultwarden`.

use std::path::{Path, PathBuf};
use std::{env, fs};

/// Les commandes de l'appli (main.rs, `generate_handler!`).
const COMMANDES_APPLI: &[&str] = &[
    // Le service du coffre (src/coffre/commandes.rs).
    "etat_du_coffre",
    "fermer_l_ancienne_version",
    "reprendre_les_donnees",
    "demarrer_le_coffre",
    "arreter_le_coffre",
    "appliquer_les_reglages",
    "obtenir_le_certificat",
    "ouvrir_le_coffre",
    // Les réglages du coffre (src/coffre/reglages.rs).
    "liste_des_fournisseurs",
    "lire_les_reglages_du_coffre",
    "enregistrer_le_domaine",
    "enregistrer_les_identifiants_dns",
    // Les services (src/coffre/services.rs).
    "enregistrer_le_push",
    "desactiver_le_push",
    "regler_un_interrupteur_du_coffre",
    // Les e-mails (src/coffre/smtp.rs).
    "enregistrer_le_smtp",
    "desactiver_le_smtp",
    "tester_le_smtp",
    // Les sauvegardes (src/coffre/sauvegardes.rs).
    "lire_les_sauvegardes",
    "regler_le_dossier_des_sauvegardes",
    "ouvrir_le_dossier_des_sauvegardes",
    "regler_le_chiffrement_des_sauvegardes",
    "sauvegarder_maintenant",
    "restaurer_une_sauvegarde",
    "importer_un_ancien_coffre",
    // L'export et l'import des réglages (src/coffre/export.rs).
    "exporter_les_reglages",
    "importer_les_reglages",
    // La publication de l'IP (src/coffre/ip.rs).
    "lire_l_ip",
    "verifier_l_ip_maintenant",
];

/// Ce que `tools\vaultwarden.ps1` prépare, et que l'exe embarque.
const MOTEUR: &str = "vaultwarden.exe.gz";
const INTERFACE_WEB: &str = "web-vault.tar.gz";
const RELEVE: &str = "embarque.json";

fn main() {
    preparer_vaultwarden();

    let socle = std::env::var("DEP_ARIA_COEUR_COMMANDES").unwrap_or_default();
    let mut commandes: Vec<&'static str> = socle
        .split(',')
        .filter(|c| !c.is_empty())
        .map(|c| &*c.to_owned().leak())
        .collect();
    if commandes.is_empty() {
        // Un script de build signale son échec en s'arrêtant : cargo affiche le message.
        panic!("le socle (aria-coeur) n'a pas publié ses commandes");
    }
    commandes.extend_from_slice(COMMANDES_APPLI);
    let commandes = tauri_build::AppManifest::new().commands(commandes.leak());
    let attributs = tauri_build::Attributes::new().app_manifest(commandes);
    // Les bibliothèques de Windows se chargent depuis System32 : un fichier posé à côté de l'exe n'en prend pas la place.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    if let Err(erreur) = tauri_build::try_build(attributs) {
        panic!("préparation de Tauri impossible : {erreur:#}");
    }
}

/// Écrit `embarque.rs` dans OUT_DIR, que `src/vaultwarden.rs` inclut.
///
/// Avec la variable ARIA_VAULTWARDEN (le dossier de `tools\vaultwarden.ps1`, posée par `build.ps1 -Vaultwarden`),
/// les octets de Vaultwarden et de son interface web entrent dans l'exe. Sans elle, rien n'est embarqué : c'est la
/// compilation des tests et du développement, qui n'a ni besoin ni moyen de compiler Vaultwarden.
fn preparer_vaultwarden() {
    println!("cargo:rerun-if-env-changed=ARIA_VAULTWARDEN");
    let Some(sortie) = env::var_os("OUT_DIR").map(PathBuf::from) else {
        panic!("OUT_DIR n'est pas défini par cargo");
    };
    let contenu = match env::var_os("ARIA_VAULTWARDEN") {
        Some(dossier) if !dossier.is_empty() => embarque(&PathBuf::from(dossier)),
        _ => rien_a_embarquer(),
    };
    if let Err(erreur) = fs::write(sortie.join("embarque.rs"), contenu) {
        panic!("écriture de embarque.rs impossible : {erreur}");
    }
}

fn rien_a_embarquer() -> String {
    "pub const EMBARQUE: bool = false;\n\
     pub static MOTEUR_GZ: &[u8] = &[];\n\
     pub static INTERFACE_TGZ: &[u8] = &[];\n\
     pub const RELEVE: &str = \"\";\n"
        .to_owned()
}

fn embarque(dossier: &Path) -> String {
    let moteur = fichier_a_embarquer(dossier, MOTEUR);
    let interface = fichier_a_embarquer(dossier, INTERFACE_WEB);
    let releve = fichier_a_embarquer(dossier, RELEVE);

    // Une préparation sans compilation (`tools\vaultwarden.ps1 -SansCompilation`) n'a pas de vaultwarden.exe.gz
    // utilisable : l'embarquer ferait une appli sans moteur, sans que rien ne le dise.
    let texte = fs::read_to_string(dossier.join(RELEVE)).unwrap_or_default();
    let sans_espaces: String = texte.split_whitespace().collect();
    if !sans_espaces.contains("\"compile\":true") {
        panic!("{RELEVE} dit que Vaultwarden n'a pas été compilé : refus de l'embarquer.");
    }

    format!(
        "pub const EMBARQUE: bool = true;\n\
         pub static MOTEUR_GZ: &[u8] = include_bytes!(\"{moteur}\");\n\
         pub static INTERFACE_TGZ: &[u8] = include_bytes!(\"{interface}\");\n\
         pub const RELEVE: &str = include_str!(\"{releve}\");\n"
    )
}

/// Le chemin absolu d'un fichier de `dossier`, écrit pour `include_bytes!`, après avoir vérifié qu'il existe et
/// qu'il n'est pas vide. Cargo relance la compilation s'il change.
fn fichier_a_embarquer(dossier: &Path, nom: &str) -> String {
    let chemin = dossier.join(nom);
    let taille = fs::metadata(&chemin).map(|m| m.len()).unwrap_or(0);
    if taille == 0 {
        panic!(
            "{} est absent ou vide : tools\\vaultwarden.ps1 prépare Vaultwarden dans ce dossier.",
            chemin.display()
        );
    }
    println!("cargo:rerun-if-changed={}", chemin.display());
    // Un chemin absolu sans le préfixe `\\?\` de canonicalize, avec des `/` : valable dans une chaîne Rust.
    let Ok(absolu) = std::path::absolute(&chemin) else {
        panic!("chemin absolu impossible pour {}", chemin.display());
    };
    let Some(texte) = absolu.to_str() else {
        panic!("{} n'est pas un chemin en Unicode", absolu.display());
    };
    if texte.contains('"') {
        panic!("{texte} contient un guillemet : refusé");
    }
    texte.replace('\\', "/")
}
