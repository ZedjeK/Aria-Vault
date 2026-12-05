//! Les réglages du coffre que l'interface lit et écrit : le domaine, le fournisseur DNS, l'e-mail de Let's Encrypt, et
//! les identifiants du fournisseur.
//!
//! Les réglages sont dans `reglages.json` (clé `appli`, voir `Parametres`) ; **les identifiants du fournisseur sont un
//! secret**, rangé chiffré dans `secrets\dns-identifiants` et jamais renvoyé à l'interface : elle sait seulement s'ils
//! sont là et valides, pas ce qu'ils valent. Une saisie refusée n'écrit rien, et son message dit quel champ pose
//! problème sans jamais recopier la valeur.
//!
//! La liste des fournisseurs et de leurs champs vient d'ici : l'interface ne la double pas.

use std::collections::BTreeMap;

use aria_coeur::fenetre::Etat;
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::dns::{self, Fournisseur};
use crate::parametres::{Parametres, SECRET_DNS};

/// Les erreurs d'une saisie, par champ ; la clé `general` pour ce qui n'est pas d'un champ.
pub type ErreursDeSaisie = BTreeMap<String, String>;

/// Un champ à saisir pour un fournisseur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampVu {
    pub cle: &'static str,
    pub libelle: &'static str,
    /// Un secret : le champ se saisit masqué.
    pub secret: bool,
    /// Les valeurs permises, si la liste est fermée ; vide sinon.
    pub choix: Vec<&'static str>,
    pub defaut: Option<&'static str>,
}

/// Un fournisseur DNS, tel que l'interface le montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FournisseurVu {
    pub id: &'static str,
    pub nom: &'static str,
    /// Un domaine d'exemple, pour la saisie.
    pub exemple: &'static str,
    /// Le domaine imposé par le fournisseur, s'il y en a un (`.duckdns.org`).
    pub suffixe: Option<&'static str>,
    pub champs: Vec<ChampVu>,
}

/// Les fournisseurs gérés, DuckDNS d'abord.
pub fn fournisseurs() -> Vec<FournisseurVu> {
    Fournisseur::TOUS
        .into_iter()
        .map(|f| FournisseurVu {
            id: f.id(),
            nom: f.nom(),
            exemple: f.exemple(),
            suffixe: f.suffixe(),
            champs: f
                .champs()
                .iter()
                .map(|c| ChampVu {
                    cle: c.cle,
                    libelle: c.libelle,
                    secret: c.secret,
                    choix: c.choix.to_vec(),
                    defaut: c.defaut,
                })
                .collect(),
        })
        .collect()
}

/// Ce que l'interface sait des réglages du coffre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReglagesVus {
    pub parametres: Parametres,
    /// Des identifiants sont rangés, se relisent, et sont valides pour le fournisseur réglé. Faux si le fournisseur a
    /// changé depuis : des identifiants d'un autre fournisseur ne servent à rien.
    pub identifiants_dns_valides: bool,
}

/// Les réglages et l'état des identifiants.
pub fn lire(dossier: &Dossier, protection: &impl Protection) -> ReglagesVus {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let valides = Fournisseur::depuis_id(&parametres.fournisseur).is_some_and(|fournisseur| {
        Coffre::du_dossier(dossier, protection)
            .lire(SECRET_DNS)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<BTreeMap<String, String>>(&json).ok())
            .is_some_and(|saisis| dns::valider(fournisseur, &saisis).is_ok())
    });
    ReglagesVus {
        parametres,
        identifiants_dns_valides: valides,
    }
}

/// Ce que l'utilisateur a saisi pour le domaine.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaisieDuDomaine {
    pub domaine: String,
    pub fournisseur: String,
    pub email: String,
    pub certificat_de_test: bool,
}

/// Une erreur qui n'est pas d'un champ.
pub(super) fn generale(message: impl Into<String>) -> ErreursDeSaisie {
    BTreeMap::from([("general".to_owned(), message.into())])
}

/// Une adresse e-mail plausible : une arobase, rien d'autre qu'un nom et un domaine, pas d'espace. Elle sert à
/// prévenir de l'expiration d'un certificat ; Let's Encrypt la juge lui-même.
pub(super) fn email_plausible(email: &str) -> bool {
    let Some((nom, domaine)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 254
        && !nom.is_empty()
        && !domaine.contains('@')
        && domaine.contains('.')
        && !domaine.starts_with('.')
        && !domaine.ends_with('.')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Range le domaine, le fournisseur et l'e-mail. Rien n'est écrit si un champ est refusé.
///
/// # Errors
/// Un message par champ refusé : domaine, fournisseur, e-mail.
pub fn ranger_le_domaine(dossier: &Dossier, saisie: &SaisieDuDomaine) -> Result<Parametres, ErreursDeSaisie> {
    let mut erreurs = ErreursDeSaisie::new();
    let fournisseur = Fournisseur::depuis_id(saisie.fournisseur.trim());
    if fournisseur.is_none() {
        erreurs.insert(
            "fournisseur".to_owned(),
            "choisis un fournisseur DNS de la liste".to_owned(),
        );
    }
    let domaine = fournisseur.map(|f| dns::normaliser_domaine(f, &saisie.domaine));
    if let Some(Err(message)) = &domaine {
        erreurs.insert("domaine".to_owned(), message.clone());
    }
    let email = saisie.email.trim();
    if !email.is_empty() && !email_plausible(email) {
        erreurs.insert(
            "email".to_owned(),
            "cette adresse e-mail n'est pas valide (exemple : moi@exemple.org)".to_owned(),
        );
    }
    if !erreurs.is_empty() {
        return Err(erreurs);
    }
    // Sans fournisseur, `erreurs` aurait été remplie : les deux sont là.
    let (Some(fournisseur), Some(Ok(domaine))) = (fournisseur, domaine) else {
        return Err(generale("saisie incomplète"));
    };
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.domaine = domaine;
    parametres.fournisseur = fournisseur.id().to_owned();
    parametres.email = email.to_owned();
    parametres.certificat_de_test = saisie.certificat_de_test;
    reglages.regler_l_appli(&parametres).map_err(generale)?;
    reglages
        .enregistrer(dossier)
        .map_err(|e| generale(format!("les réglages n'ont pas pu être enregistrés : {e}")))?;
    Ok(parametres)
}

/// Range les identifiants du fournisseur réglé, chiffrés. Rien n'est écrit si un champ est refusé.
///
/// # Errors
/// Un message par champ refusé (sans citer la valeur saisie), ou `general` : fournisseur pas encore réglé, secret
/// impossible à écrire.
pub fn ranger_les_identifiants_dns(
    dossier: &Dossier,
    protection: &impl Protection,
    valeurs: &BTreeMap<String, String>,
) -> Result<(), ErreursDeSaisie> {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let fournisseur = Fournisseur::depuis_id(&parametres.fournisseur)
        .ok_or_else(|| generale("choisis d'abord un fournisseur DNS"))?;
    let identifiants = dns::valider(fournisseur, valeurs)?;
    let json = serde_json::to_string(identifiants.valeurs())
        .map_err(|_| generale("les identifiants n'ont pas pu être préparés"))?;
    Coffre::du_dossier(dossier, protection)
        .enregistrer(SECRET_DNS, &json)
        .map_err(|e| generale(format!("les identifiants n'ont pas pu être rangés : {e}")))
}

/// Les fournisseurs DNS et les champs de chacun.
#[tauri::command]
pub fn liste_des_fournisseurs() -> Vec<FournisseurVu> {
    fournisseurs()
}

/// Les réglages du coffre, et si les identifiants du fournisseur sont rangés et valides.
#[tauri::command]
pub fn lire_les_reglages_du_coffre(etat: State<'_, Etat>) -> ReglagesVus {
    lire(&etat.dossier, &Dpapi)
}

/// Range le domaine, le fournisseur, l'e-mail et le choix du certificat de test.
#[tauri::command]
pub fn enregistrer_le_domaine(
    etat: State<'_, Etat>,
    saisie: SaisieDuDomaine,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = ranger_le_domaine(&etat.dossier, &saisie)?;
    aria_coeur::journal::consigner(
        &etat.dossier,
        "réglages",
        "domaine et fournisseur DNS enregistrés",
    );
    Ok(parametres)
}

/// Range les identifiants du fournisseur DNS (chiffrés, jamais renvoyés).
#[tauri::command]
pub fn enregistrer_les_identifiants_dns(
    etat: State<'_, Etat>,
    valeurs: BTreeMap<String, String>,
) -> Result<(), ErreursDeSaisie> {
    ranger_les_identifiants_dns(&etat.dossier, &Dpapi, &valeurs)?;
    aria_coeur::journal::consigner(
        &etat.dossier,
        "réglages",
        "identifiants du fournisseur DNS enregistrés",
    );
    Ok(())
}

#[cfg(test)]
#[path = "reglages_tests.rs"]
mod tests;
