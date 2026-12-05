//! Ce que Vaultwarden fait en plus de garder les mots de passe : la synchronisation instantanée des téléphones (push),
//! les inscriptions, les invitations, et la veille du PC.
//!
//! Les réglages sont dans `reglages.json` (clé `appli`, voir `Parametres`) ; **la clé d'installation du push est un
//! secret**, rangée chiffrée dans `secrets\push-cle` et jamais renvoyée à l'interface : elle sait seulement si un push
//! est réglé, pas ce que vaut sa clé. Une saisie refusée n'écrit rien, et son message dit quel champ pose problème
//! sans jamais recopier la valeur.
//!
//! Ces réglages ne touchent pas Vaultwarden qui tourne : il les lit à son démarrage. L'interface propose « Appliquer »
//! (`appliquer_les_reglages`), qui le redémarre. La veille, elle, s'applique tout de suite.

use aria_coeur::fenetre::Etat;
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages};
use serde::Deserialize;
use tauri::State;

use super::commandes::ServiceCoffre;
use super::reglages::{ErreursDeSaisie, generale};
use crate::parametres::{Parametres, ParametresPush, SECRET_PUSH};

/// Les régions du relais de notifications de Bitwarden.
const REGIONS_DU_PUSH: [&str; 2] = ["us", "eu"];

/// Ce que l'utilisateur a saisi pour la synchronisation instantanée.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaisieDuPush {
    pub region: String,
    pub id: String,
    /// Vide : garder la clé déjà rangée.
    pub cle: String,
}

// Pas de `Debug` dérivé : la clé ne doit pas pouvoir finir dans un journal par un `{:?}`.
impl std::fmt::Debug for SaisieDuPush {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaisieDuPush")
            .field("region", &self.region)
            .field("id", &self.id)
            .field("cle", &"…")
            .finish()
    }
}

/// Un identifiant d'installation : un UUID en minuscules, `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
fn identifiant_plausible(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_digit() || ('a'..='f').contains(&c),
        })
}

/// Une clé d'installation : de 8 à 200 caractères imprimables, sans espace ni accent (un copier-coller sans reste).
fn cle_plausible(cle: &str) -> bool {
    (8..=200).contains(&cle.len()) && cle.chars().all(|c| c.is_ascii_graphic())
}

/// La synchronisation instantanée telle qu'elle sera rangée, une fois validée.
pub(super) struct PushValide {
    pub parametres: ParametresPush,
    /// La clé à ranger ; rien pour garder celle qui est rangée.
    pub cle: Option<String>,
}

/// Valide une saisie du push, sans rien écrire. `cle_rangee` : une clé est déjà rangée (et un push réglé), qu'une clé vide
/// peut donc garder.
///
/// # Errors
/// Un message par champ refusé : région, identifiant, clé (sans citer la valeur saisie).
pub(super) fn valider_le_push(
    saisie: &SaisieDuPush,
    cle_rangee: bool,
) -> Result<PushValide, ErreursDeSaisie> {
    let mut erreurs = ErreursDeSaisie::new();
    let region = saisie.region.trim().to_lowercase();
    if !REGIONS_DU_PUSH.contains(&region.as_str()) {
        erreurs.insert(
            "region".to_owned(),
            "choisis la région des données : États-Unis ou Union européenne".to_owned(),
        );
    }
    let id = saisie.id.trim().to_lowercase();
    if !identifiant_plausible(&id) {
        erreurs.insert(
            "id".to_owned(),
            "l'Installation ID ressemble à xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx".to_owned(),
        );
    }
    let cle = saisie.cle.trim();
    // `None` : garder la clé rangée ; `Some` : en ranger une nouvelle.
    let nouvelle_cle = if cle.is_empty() {
        if !cle_rangee {
            erreurs.insert("cle".to_owned(), "l'Installation Key est obligatoire".to_owned());
        }
        None
    } else if cle_plausible(cle) {
        Some(cle.to_owned())
    } else {
        erreurs.insert(
            "cle".to_owned(),
            "Installation Key invalide (vérifie le copier-coller, sans espace)".to_owned(),
        );
        None
    };
    if !erreurs.is_empty() {
        return Err(erreurs);
    }
    Ok(PushValide {
        parametres: ParametresPush { region, id },
        cle: nouvelle_cle,
    })
}

/// Enregistre la synchronisation instantanée : région, identifiant, et clé chiffrée. Une clé vide garde celle qui est
/// rangée, si elle est là. Rien n'est écrit si un champ est refusé.
///
/// # Errors
/// Un message par champ refusé : région, identifiant, clé (sans citer la valeur saisie), ou `general`.
pub fn ranger_le_push(
    dossier: &Dossier,
    protection: &impl Protection,
    saisie: &SaisieDuPush,
) -> Result<Parametres, ErreursDeSaisie> {
    let coffre = Coffre::du_dossier(dossier, protection);
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    let cle_rangee = parametres.push.is_some() && coffre.lire(SECRET_PUSH).ok().flatten().is_some();
    let valide = valider_le_push(saisie, cle_rangee)?;
    // La clé d'abord : si les réglages échouent ensuite, il reste une clé sans réglage, qui ne sert à rien mais ne
    // fait rien non plus ; l'inverse activerait un push sans clé.
    if let Some(cle) = &valide.cle {
        coffre
            .enregistrer(SECRET_PUSH, cle)
            .map_err(|e| generale(format!("la clé n'a pas pu être rangée : {e}")))?;
    }
    parametres.push = Some(valide.parametres);
    enregistrer(dossier, &mut reglages, &parametres)?;
    Ok(parametres)
}

/// Désactive la synchronisation instantanée et efface sa clé.
///
/// # Errors
/// Les réglages ne peuvent pas être écrits.
pub fn retirer_le_push(
    dossier: &Dossier,
    protection: &impl Protection,
) -> Result<Parametres, ErreursDeSaisie> {
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.push = None;
    enregistrer(dossier, &mut reglages, &parametres)?;
    // Réglage d'abord : si la clé résiste, le push est quand même coupé. Une clé qui reste est dite.
    Coffre::du_dossier(dossier, protection)
        .supprimer(SECRET_PUSH)
        .map_err(|e| {
            generale(format!(
                "la synchronisation est désactivée, mais sa clé n'a pas pu être effacée : {e}"
            ))
        })?;
    Ok(parametres)
}

/// Un réglage que l'on coche ou décoche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interrupteur {
    /// Les inscriptions : n'importe qui peut-il créer un compte ?
    Inscriptions,
    /// Les invitations (organisations, accès d'urgence).
    Invitations,
    /// Le PC ne se met pas en veille tant que le coffre est servi.
    Veille,
    /// La sauvegarde quotidienne du coffre.
    SauvegardeAuto,
    /// La publication de l'adresse IP de ce PC chez le fournisseur DNS.
    IpAuto,
}

/// Règle un interrupteur.
///
/// # Errors
/// Les réglages ne peuvent pas être écrits.
pub fn regler_un_interrupteur(
    dossier: &Dossier,
    interrupteur: Interrupteur,
    actif: bool,
) -> Result<Parametres, ErreursDeSaisie> {
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    match interrupteur {
        Interrupteur::Inscriptions => parametres.inscriptions = actif,
        Interrupteur::Invitations => parametres.invitations = actif,
        Interrupteur::Veille => parametres.empecher_veille = actif,
        Interrupteur::SauvegardeAuto => parametres.sauvegarde_auto = actif,
        Interrupteur::IpAuto => parametres.ip_auto = actif,
    }
    enregistrer(dossier, &mut reglages, &parametres)?;
    Ok(parametres)
}

pub(super) fn enregistrer(
    dossier: &Dossier,
    reglages: &mut Reglages,
    parametres: &Parametres,
) -> Result<(), ErreursDeSaisie> {
    reglages.regler_l_appli(parametres).map_err(generale)?;
    reglages
        .enregistrer(dossier)
        .map_err(|e| generale(format!("les réglages n'ont pas pu être enregistrés : {e}")))
}

/// Range la synchronisation instantanée (région, identifiant, clé chiffrée).
#[tauri::command]
pub fn enregistrer_le_push(
    etat: State<'_, Etat>,
    saisie: SaisieDuPush,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = ranger_le_push(&etat.dossier, &Dpapi, &saisie)?;
    aria_coeur::journal::consigner(
        &etat.dossier,
        "services",
        "synchronisation instantanée enregistrée",
    );
    Ok(parametres)
}

/// Désactive la synchronisation instantanée.
#[tauri::command]
pub fn desactiver_le_push(etat: State<'_, Etat>) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = retirer_le_push(&etat.dossier, &Dpapi)?;
    aria_coeur::journal::consigner(
        &etat.dossier,
        "services",
        "synchronisation instantanée désactivée",
    );
    Ok(parametres)
}

/// Règle un interrupteur : les inscriptions, les invitations ou la veille. La veille s'applique tout de suite ; le
/// reste au prochain démarrage de Vaultwarden.
#[tauri::command]
pub fn regler_un_interrupteur_du_coffre(
    etat: State<'_, Etat>,
    service: State<'_, ServiceCoffre>,
    interrupteur: Interrupteur,
    actif: bool,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = regler_un_interrupteur(&etat.dossier, interrupteur, actif)?;
    let (nom, dit) = match interrupteur {
        Interrupteur::Inscriptions => ("inscriptions", if actif { "autorisées" } else { "refusées" }),
        Interrupteur::Invitations => ("invitations", if actif { "autorisées" } else { "refusées" }),
        Interrupteur::Veille => (
            "veille",
            if actif {
                "empêchée tant que le coffre sert"
            } else {
                "permise"
            },
        ),
        Interrupteur::IpAuto => (
            "publication de l'IP",
            if actif { "activée" } else { "désactivée" },
        ),
        Interrupteur::SauvegardeAuto => (
            "sauvegarde quotidienne",
            if actif { "activée" } else { "désactivée" },
        ),
    };
    aria_coeur::journal::consigner(&etat.dossier, "services", &format!("{nom} : {dit}"));
    if interrupteur == Interrupteur::Veille {
        service.regler_la_veille();
    }
    Ok(parametres)
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
