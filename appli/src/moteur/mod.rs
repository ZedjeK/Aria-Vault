//! Le moteur : tout ce qu'il faut pour lancer et arrêter Vaultwarden depuis l'exe.
//!
//! - `extraction` sort Vaultwarden et son interface web de l'exe vers le disque, en vérifiant leurs empreintes ;
//! - `environnement` construit la configuration de Vaultwarden (liste blanche de l'environnement, réglages d'Aria) ;
//! - `admin` garde le panneau `/admin` fermé ;
//! - `processus` lance Vaultwarden sans console, rattaché à l'exe, et attend qu'il réponde ;
//! - `service` enchaîne le tout : démarrer, arrêter.
//!
//! L'enchaînement se teste sur n'importe quel système ; seul le rattachement à l'exe (le job de Windows) est propre à
//! Windows.

pub mod admin;
pub mod environnement;
pub mod extraction;
pub mod processus;
pub mod service;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use environnement::Options;
use service::{Demande, Service};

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

    /// Un autre programme écoute déjà sur le port local de Vaultwarden. `par` finit la phrase : « par caddy (PID 1234) »,
    /// ou « par un autre programme, ou une autre instance de Vaultwarden » quand Windows ne dit pas lequel.
    #[error("le port {port} est déjà utilisé sur 127.0.0.1 {par}")]
    PortOccupe { port: u16, par: String },

    /// Windows refuse de lancer Vaultwarden, ou son fichier de console ne peut pas être écrit.
    #[error("lancement de Vaultwarden : {0}")]
    Lancement(String),

    /// Vaultwarden s'est arrêté tout seul pendant son démarrage ; le détail est la dernière ligne de sa console.
    #[error("Vaultwarden s'est arrêté au démarrage : {0}")]
    ArreteAuDemarrage(String),

    /// Vaultwarden tourne mais ne répond pas dans le délai.
    #[error("Vaultwarden ne répond pas après {secondes} s : voir {console}")]
    PasDeReponse { secondes: u64, console: PathBuf },

    /// Vaultwarden est déjà lancé par ce service.
    #[error("Vaultwarden tourne déjà")]
    DejaLance,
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
const ARGUMENT_EXTRAIRE: &str = "--extraire-moteur";

/// L'argument qui demande d'essayer le moteur pour de bon, sans ouvrir de fenêtre :
/// `Aria-Vault.exe --essayer-moteur <dossier>`. Il sort le moteur, lance Vaultwarden sur un port libre avec un coffre
/// neuf dans ce dossier, attend sa réponse, puis l'arrête.
const ARGUMENT_ESSAYER: &str = "--essayer-moteur";

/// Le délai de l'essai : la première ouverture d'un coffre neuf crée sa base et ses clés.
const DELAI_ESSAI: Duration = Duration::from_secs(120);

/// Si les arguments demandent `--extraire-moteur <dossier>` ou `--essayer-moteur <dossier>`, fait ce travail dans ce
/// dossier, écrit `extraction.json` ou `essai.json` à côté et rend le code de sortie : 0 si tout a marché, 1 si le
/// travail échoue, 2 s'il manque le dossier, 3 si l'exe est compilé sans Vaultwarden. Sinon `None` : l'appli démarre
/// normalement. La release s'en sert pour prouver que l'exe qu'elle livre sait sortir son moteur et le lancer. Sans
/// console, le code de sortie et le fichier disent tout.
pub fn diagnostic(arguments: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut arguments = arguments.into_iter();
    let argument = arguments.next()?;
    let essai = if argument == ARGUMENT_ESSAYER {
        true
    } else if argument == ARGUMENT_EXTRAIRE {
        false
    } else {
        return None;
    };
    let Some(dossier) = arguments.next() else {
        return Some(2);
    };
    let dossier = Path::new(&dossier);
    let resultat = if essai {
        essayer_et_noter(dossier)
    } else {
        sortir_et_noter(dossier)
    };
    Some(match resultat {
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
    ecrire_note(&dossier.join("extraction.json"), &note)
}

/// Lance Vaultwarden pour de bon dans `dossier` (moteur dans `moteur\`, coffre neuf dans `data\`), sur un port libre,
/// attend sa réponse, l'arrête, et note ce qui s'est passé dans `essai.json`.
fn essayer_et_noter(dossier: &Path) -> Result<(), Erreur> {
    let archives = crate::vaultwarden::archives()?;
    fs::create_dir_all(dossier).map_err(|e| Erreur::fichier("création de", dossier, e))?;
    let options = Options {
        domaine: "essai.exemple.org".to_owned(),
        port: processus::port_au_hasard()?,
        inscriptions: false,
        invitations: false,
        push: None,
        smtp: None,
    };
    let moteur = dossier.join("moteur");
    let donnees = dossier.join("data");
    let service = Service::new();
    let mut journal: Vec<String> = Vec::new();
    let resultat = service.demarrer(
        &Demande {
            moteur: &moteur,
            donnees: &donnees,
            options: &options,
            archives: &archives,
            delai: DELAI_ESSAI,
        },
        &mut |ligne| journal.push(ligne.to_owned()),
    );
    let tournait = service.arreter();
    let port_libere = processus::port_libre(options.port).is_ok();
    let note = json!({
        "ok": resultat.is_ok() && tournait && port_libere,
        "port": options.port,
        "pid": resultat.as_ref().ok().map(|d| d.pid),
        "rattache": resultat.as_ref().ok().map(|d| d.rattache),
        "arrete": tournait,
        "portLibereALArret": port_libere,
        "erreur": resultat.as_ref().err().map(ToString::to_string),
        "journal": journal,
    });
    ecrire_note(&dossier.join("essai.json"), &note)?;
    resultat?;
    if tournait && port_libere {
        Ok(())
    } else {
        Err(Erreur::Lancement(
            "Vaultwarden ne s'est pas arrêté proprement".to_owned(),
        ))
    }
}

fn ecrire_note(chemin: &Path, note: &serde_json::Value) -> Result<(), Erreur> {
    let texte = serde_json::to_string_pretty(note).map_err(|e| Erreur::Releve(e.to_string()))?;
    fs::write(chemin, texte).map_err(|e| Erreur::fichier("écriture de", chemin, e))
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
        assert_eq!(diagnostic(args(&["--essayer-moteur"])), Some(2));
    }

    #[test]
    fn sans_vaultwarden_embarque_les_diagnostics_echouent_avec_le_code_3() {
        // Les tests sont compilés sans Vaultwarden (build.rs ne reçoit pas ARIA_VAULTWARDEN).
        for argument in ["--extraire-moteur", "--essayer-moteur"] {
            let dossier = tempfile::tempdir().unwrap();
            let code = diagnostic(args(&[argument, &dossier.path().to_string_lossy()]));
            assert_eq!(code, Some(3), "{argument}");
            assert!(!dossier.path().join("vaultwarden.exe").exists());
            assert!(!dossier.path().join("moteur").exists());
        }
    }

    #[test]
    fn l_hexadecimal_est_en_minuscules_sur_deux_chiffres() {
        assert_eq!(hexa(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
