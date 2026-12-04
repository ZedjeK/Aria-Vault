//! Le moteur : tout ce qu'il faut pour lancer Vaultwarden depuis l'exe, hors le lancement lui-même.
//!
//! - `extraction` sort Vaultwarden et son interface web de l'exe vers le disque, en vérifiant leurs empreintes ;
//! - `environnement` construit la configuration de Vaultwarden (liste blanche de l'environnement, réglages d'Aria) ;
//! - `admin` garde le panneau `/admin` fermé.
//!
//! Tout se teste sur n'importe quel système : rien ici n'appelle Windows.

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "branché par la PR du processus enfant, qui lance Vaultwarden"
    )
)]
pub mod admin;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "branché par la PR du processus enfant, qui lance Vaultwarden"
    )
)]
pub mod environnement;
pub mod extraction;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

/// Les erreurs du moteur, en français : elles peuvent être montrées telles quelles à l'utilisateur. Aucune ne
/// contient de secret.
#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    /// L'exe est compilé sans Vaultwarden (tests, développement).
    #[error("Vaultwarden n'est pas embarqué dans cette compilation : lance build.ps1 avec -Vaultwarden")]
    NonEmbarque,

    /// Le relevé de préparation joint à l'exe est illisible ou incomplet.
    #[error("relevé de préparation de Vaultwarden : {0}")]
    Releve(String),

    /// Une lecture, une écriture ou un renommage a échoué ; le chemin dit où.
    #[error("{action} {chemin} : {source}")]
    Fichier {
        action: &'static str,
        chemin: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Le fichier à remplacer est tenu par un autre programme, sans doute une instance qui tourne encore.
    #[error("{0} est verrouillé : une autre instance tourne-t-elle encore ?")]
    Verrouille(PathBuf),

    /// Ce qui sort de l'archive n'est pas ce que l'exe a embarqué.
    #[error("{objet} : empreinte SHA-256 inattendue (attendue {attendue}, obtenue {obtenue})")]
    Empreinte {
        objet: &'static str,
        attendue: String,
        obtenue: String,
    },

    /// Une archive abîmée ou qui contient ce qu'elle ne doit pas contenir.
    #[error("archive refusée : {0}")]
    Archive(String),

    /// Un réglage qui ne peut pas être transmis à Vaultwarden.
    #[error("réglage refusé : {0}")]
    Reglage(String),

    /// Le `config.json` de Vaultwarden ne peut pas être vérifié ou réécrit.
    #[error("{0}")]
    Config(String),
}

impl Erreur {
    /// Raccourci pour une erreur de fichier.
    pub(crate) fn fichier(action: &'static str, chemin: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Fichier {
            action,
            chemin: chemin.into(),
            source,
        }
    }
}

/// Des octets en hexadécimal minuscule.
pub(crate) fn hexa(octets: &[u8]) -> String {
    octets.iter().map(|o| format!("{o:02x}")).collect()
}

/// L'argument qui demande de sortir le moteur dans un dossier, sans ouvrir de fenêtre :
/// `Aria-Vault.exe --extraire-moteur <dossier>`.
const ARGUMENT: &str = "--extraire-moteur";

/// Si les arguments demandent `--extraire-moteur <dossier>`, sort le moteur embarqué dans ce dossier, écrit
/// `extraction.json` à côté et rend le code de sortie : 0 si tout est sorti et vérifié, 1 si l'extraction échoue,
/// 2 s'il manque le dossier, 3 si l'exe est compilé sans Vaultwarden. Sinon `None` : l'appli démarre normalement.
/// La release s'en sert pour prouver que l'exe qu'elle livre sait sortir son moteur. Sans console, le code de sortie
/// et le fichier disent tout.
pub fn diagnostic(arguments: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut arguments = arguments.into_iter();
    if arguments.next()? != ARGUMENT {
        return None;
    }
    let Some(dossier) = arguments.next() else {
        return Some(2);
    };
    Some(match sortir_et_noter(Path::new(&dossier)) {
        Ok(()) => 0,
        Err(Erreur::NonEmbarque) => 3,
        Err(_) => 1,
    })
}

fn sortir_et_noter(dossier: &Path) -> Result<(), Erreur> {
    let archives = crate::vaultwarden::archives()?;
    let extrait = extraction::extraire(dossier, &archives)?;
    let note = json!({
        "moteur": { "fichier": extraction::EXE, "sha256": extrait.sha256_exe },
        "interfaceWeb": {
            "dossier": extraction::DOSSIER_INTERFACE,
            "version": extrait.version_interface,
            "sha256Archive": archives.sha256_interface,
        },
    });
    let texte = serde_json::to_string_pretty(&note).map_err(|e| Erreur::Releve(e.to_string()))?;
    let chemin = dossier.join("extraction.json");
    fs::write(&chemin, texte).map_err(|e| Erreur::fichier("écriture de", chemin, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(liste: &[&str]) -> Vec<OsString> {
        liste.iter().map(OsString::from).collect()
    }

    #[test]
    fn hors_diagnostic_l_appli_demarre_normalement() {
        assert_eq!(diagnostic(args(&[])), None);
        assert_eq!(diagnostic(args(&["--silencieux"])), None);
    }

    #[test]
    fn sans_dossier_le_diagnostic_echoue_avec_le_code_2() {
        assert_eq!(diagnostic(args(&["--extraire-moteur"])), Some(2));
    }

    #[test]
    fn sans_vaultwarden_embarque_le_diagnostic_echoue_avec_le_code_3() {
        // Les tests sont compilés sans Vaultwarden (build.rs ne reçoit pas ARIA_VAULTWARDEN).
        let dossier = tempfile::tempdir().unwrap();
        let code = diagnostic(args(&["--extraire-moteur", &dossier.path().to_string_lossy()]));
        assert_eq!(code, Some(3));
        assert!(!dossier.path().join("vaultwarden.exe").exists());
    }

    #[test]
    fn l_hexadecimal_est_en_minuscules_sur_deux_chiffres() {
        assert_eq!(hexa(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
