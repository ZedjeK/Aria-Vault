//! Vaultwarden embarqué dans l'exe.
//!
//! `build.rs` y met ce que `tools\vaultwarden.ps1` a préparé (Vaultwarden compilé, son interface web, le relevé de
//! leurs versions) quand `build.ps1 -Vaultwarden` lui en donne le dossier. Sans cela, l'exe est compilé sans
//! Vaultwarden (tests, développement) et `EMBARQUE` vaut faux.
//!
//! Ce module dit ce qui est embarqué, pour que la release puisse le vérifier sur l'exe lui-même, et donne ces octets au
//! module `moteur`, qui les sort et les vérifie. Le lancement de Vaultwarden n'est pas encore là.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::moteur::extraction::Archives;
use crate::moteur::{Erreur, hexa};

// EMBARQUE, MOTEUR_GZ, INTERFACE_TGZ et RELEVE, écrits par build.rs.
include!(concat!(env!("OUT_DIR"), "/embarque.rs"));

/// L'argument qui demande ce que l'exe embarque, sans ouvrir de fenêtre : `Aria-Vault.exe --versions-embarquees
/// <fichier>`.
const ARGUMENT: &str = "--versions-embarquees";

/// L'empreinte SHA-256 d'octets, en hexadécimal minuscule.
fn empreinte(octets: &[u8]) -> String {
    hexa(&Sha256::digest(octets))
}

/// Ce que l'exe embarque, avec les empreintes que le relevé de préparation en donne : de quoi sortir le moteur et
/// le vérifier (module `moteur`).
///
/// # Errors
/// L'exe est compilé sans Vaultwarden, ou son relevé de préparation est illisible ou sans ces empreintes.
pub fn archives() -> Result<Archives<'static>, Erreur> {
    if !EMBARQUE {
        return Err(Erreur::NonEmbarque);
    }
    let releve: Value =
        serde_json::from_str(RELEVE).map_err(|e| Erreur::Releve(format!("illisible ({e})")))?;
    let empreinte_de = |objet: &str, champ: &str| {
        releve
            .get(objet)
            .and_then(|o| o.get(champ))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| Erreur::Releve(format!("{objet}.{champ} manque")))
    };
    Ok(Archives {
        moteur_gz: MOTEUR_GZ,
        sha256_exe: empreinte_de("vaultwarden", "sha256Exe")?,
        interface_tgz: INTERFACE_TGZ,
        sha256_interface: empreinte_de("interfaceWeb", "sha256")?,
    })
}

/// La version de Vaultwarden embarquée, telle que le relevé de préparation la donne.
///
/// # Errors
/// Le relevé est illisible ou ne la donne pas.
pub fn version() -> Result<String, Erreur> {
    let releve: Value =
        serde_json::from_str(RELEVE).map_err(|e| Erreur::Releve(format!("illisible ({e})")))?;
    releve
        .get("vaultwarden")
        .and_then(|o| o.get("version"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Erreur::Releve("vaultwarden.version manque".to_owned()))
}

/// Ce que l'exe embarque : tailles et empreintes recalculées sur les octets eux-mêmes, et le relevé que
/// `tools\vaultwarden.ps1` y a joint. C'est ce que la release compare à la préparation de Vaultwarden.
pub fn releve() -> Value {
    json!({
        "embarque": EMBARQUE,
        "moteur": { "taille": MOTEUR_GZ.len(), "sha256": empreinte(MOTEUR_GZ) },
        "interfaceWeb": { "taille": INTERFACE_TGZ.len(), "sha256": empreinte(INTERFACE_TGZ) },
        "preparation": serde_json::from_str::<Value>(RELEVE).unwrap_or(Value::Null),
    })
}

fn ecrire_releve(fichier: &Path) -> io::Result<()> {
    let texte = serde_json::to_string_pretty(&releve()).map_err(io::Error::other)?;
    fs::write(fichier, texte)
}

/// Si les arguments demandent `--versions-embarquees <fichier>`, écrit le relevé dans le fichier et rend le code de
/// sortie : 0 s'il est écrit, 1 si l'écriture échoue, 2 s'il manque le fichier. Sinon `None` : l'appli démarre
/// normalement. Sans console, l'exe ne peut rien afficher : le code de sortie et le fichier disent tout.
pub fn diagnostic(arguments: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut arguments = arguments.into_iter();
    if arguments.next()? != ARGUMENT {
        return None;
    }
    let Some(fichier) = arguments.next() else {
        return Some(2);
    };
    Some(match ecrire_releve(Path::new(&fichier)) {
        Ok(()) => 0,
        Err(_) => 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_empreinte_est_celle_de_sha_256() {
        assert_eq!(
            empreinte(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            empreinte(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn sans_argument_l_appli_demarre() {
        assert_eq!(diagnostic(Vec::<OsString>::new()), None);
    }

    #[test]
    fn un_autre_argument_ne_declenche_rien() {
        assert_eq!(diagnostic([OsString::from("--silencieux")]), None);
    }

    #[test]
    fn sans_fichier_le_diagnostic_echoue_avec_le_code_2() {
        assert_eq!(diagnostic([OsString::from(ARGUMENT)]), Some(2));
    }

    #[test]
    fn un_fichier_impossible_a_ecrire_donne_le_code_1() {
        let dossier = std::env::temp_dir().join(format!("aria-vault-essai-absent-{}", std::process::id()));
        let fichier = dossier.join("sous-dossier-absent").join("releve.json");
        assert_eq!(
            diagnostic([OsString::from(ARGUMENT), fichier.into_os_string()]),
            Some(1)
        );
    }

    #[test]
    fn le_diagnostic_ecrit_un_releve_lisible_et_fidele_aux_octets() {
        let dossier = std::env::temp_dir().join(format!("aria-vault-essai-{}", std::process::id()));
        fs::create_dir_all(&dossier).unwrap();
        let fichier = dossier.join("releve.json");
        assert_eq!(
            diagnostic([OsString::from(ARGUMENT), fichier.clone().into_os_string()]),
            Some(0)
        );
        let lu: Value = serde_json::from_str(&fs::read_to_string(&fichier).unwrap()).unwrap();
        fs::remove_dir_all(&dossier).unwrap();
        assert_eq!(lu["embarque"], json!(EMBARQUE));
        assert_eq!(lu["moteur"]["taille"], json!(MOTEUR_GZ.len()));
        assert_eq!(lu["moteur"]["sha256"], json!(empreinte(MOTEUR_GZ)));
        assert_eq!(lu["interfaceWeb"]["sha256"], json!(empreinte(INTERFACE_TGZ)));
    }

    #[test]
    fn sans_vaultwarden_le_releve_le_dit() {
        // Vrai pour la compilation des tests ; une compilation faite avec ARIA_VAULTWARDEN passe son chemin.
        if EMBARQUE {
            return;
        }
        let releve_lu = releve();
        assert_eq!(releve_lu["embarque"], json!(false));
        assert_eq!(releve_lu["moteur"]["taille"], json!(0));
        assert_eq!(releve_lu["preparation"], Value::Null);
    }
}
