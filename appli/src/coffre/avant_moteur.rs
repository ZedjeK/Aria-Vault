//! La copie du coffre avant de le confier à une autre version de Vaultwarden.
//!
//! Vaultwarden transforme la base au premier démarrage d'une version neuve, et l'ancienne ne sait plus la lire : seule
//! une copie faite avant permet de revenir. `data\aria-moteur.txt` note la version à qui le coffre a été confié en
//! dernier. Ce fichier n'est dans aucune sauvegarde : un coffre restauré ou importé est donc recopié lui aussi.
//!
//! La copie va dans le dossier des sauvegardes (chiffrée si les sauvegardes le sont). Sans dossier choisi, ou s'il ne
//! répond pas, elle va à côté du coffre, dans `data.avant-vaultwarden-<version>-<date>` : on la reprend par « Importer
//! un ancien coffre ». **Sans copie, Vaultwarden n'est pas lancé.**

use std::fs;
use std::path::Path;

use aria_coeur::secrets::Protection;
use aria_coeur::{Dossier, Reglages};

use super::sauvegardes::{dossier_du_coffre, noter_la_date, phrase_rangee};
use crate::parametres::Parametres;
use crate::sauvegarde;

/// Le fichier, dans le coffre, qui note la version de Vaultwarden à qui il a été confié.
pub const MARQUE: &str = "aria-moteur.txt";

/// Lance Vaultwarden par `lancer`, après avoir copié le coffre s'il n'a pas encore été confié à cette `version`.
/// `consigner` reçoit ce qui a été fait, pour le journal.
///
/// # Errors
/// La copie n'a pu se faire ni dans le dossier des sauvegardes ni à côté du coffre (`lancer` n'est alors pas appelé),
/// ou `lancer` échoue.
pub fn proteger_puis_lancer<T>(
    dossier: &Dossier,
    protection: &impl Protection,
    version: &str,
    consigner: &mut dyn FnMut(&str),
    lancer: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let donnees = dossier_du_coffre(dossier);
    let marque = donnees.join(MARQUE);
    if !deja_confie(&donnees, version) {
        if donnees.join(sauvegarde::BASE).is_file() {
            copier(dossier, protection, &donnees, version, consigner)?;
        }
        // La marque se pose avant le lancement : un démarrage raté puis retenté ne doit pas refaire, sur une base déjà
        // transformée, une copie qui chasserait la bonne à la rotation. Si elle ne s'écrit pas, la prochaine fois
        // recopie : rien n'est perdu.
        if let Err(erreur) = aria_coeur::donnees::ecrire_entier(&marque, version.as_bytes()) {
            consigner(&format!(
                "la version de Vaultwarden n'a pas pu être notée : {erreur}"
            ));
        }
    }
    lancer()
}

/// Le prochain lancement de Vaultwarden trouvera-t-il une base qu'il n'a pas encore reçue dans cette `version` ? C'est
/// le démarrage long, celui que l'utilisateur attend : une copie, puis la transformation de la base.
pub fn change_de_moteur(dossier: &Dossier, version: &str) -> bool {
    let donnees = dossier_du_coffre(dossier);
    !deja_confie(&donnees, version) && donnees.join(sauvegarde::BASE).is_file()
}

/// La marque du coffre nomme-t-elle cette `version` ?
fn deja_confie(donnees: &Path, version: &str) -> bool {
    fs::read_to_string(donnees.join(MARQUE)).is_ok_and(|texte| texte.trim() == version)
}

fn copier(
    dossier: &Dossier,
    protection: &impl Protection,
    donnees: &Path,
    version: &str,
    consigner: &mut dyn FnMut(&str),
) -> Result<(), String> {
    consigner(&format!(
        "copie du coffre avant de le confier à Vaultwarden {version}"
    ));
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    if !parametres.dossier_sauvegarde.is_empty() {
        let phrase = parametres
            .sauvegardes_chiffrees
            .then(|| phrase_rangee(dossier, protection))
            .flatten();
        if parametres.sauvegardes_chiffrees && phrase.is_none() {
            // Jamais de copie en clair dans un dossier que l'utilisateur veut chiffré.
            consigner("la phrase des sauvegardes ne se relit pas : copie à côté du coffre");
        } else {
            match sauvegarde::creer(
                donnees,
                Path::new(&parametres.dossier_sauvegarde),
                sauvegarde::maintenant_locale(),
                phrase.as_deref(),
            ) {
                Ok(info) => {
                    consigner(&format!("sauvegarde créée avant la mise à jour : {}", info.nom));
                    noter_la_date(dossier);
                    return Ok(());
                }
                Err(erreur) => consigner(&format!(
                    "sauvegarde impossible ({erreur}) : copie à côté du coffre"
                )),
            }
        }
    }
    let copie = sauvegarde::mettre_de_cote(
        donnees,
        &format!("avant-vaultwarden-{version}"),
        sauvegarde::maintenant_locale(),
    )
    .map_err(|erreur| {
        format!(
            "le coffre n'a pas pu être copié avant de passer à Vaultwarden {version} ({erreur}) : il n'est pas \
             démarré. Libère de la place ou choisis un dossier de sauvegardes, puis démarre-le de nouveau."
        )
    })?;
    let nom = copie
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    consigner(&format!(
        "coffre copié à côté, dans {nom} (à reprendre par « Importer un ancien coffre », page Sauvegardes)"
    ));
    Ok(())
}

#[cfg(test)]
#[path = "avant_moteur_tests.rs"]
mod tests;
