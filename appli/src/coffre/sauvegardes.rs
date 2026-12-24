//! Les sauvegardes du coffre pour l'interface : le dossier, le chiffrement, la liste, « sauvegarder maintenant »,
//! restaurer, importer un ancien dossier `data`, et la sauvegarde quotidienne.
//!
//! La copie elle-même est dans `sauvegarde` ; ici, ce qui l'entoure :
//!
//! - **Vaultwarden est arrêté pendant la copie ou le remplacement** (sa base serait copiée en plein travail), puis
//!   relancé s'il tournait. L'opération tient le verrou du service : ni la surveillance ni un clic de l'utilisateur
//!   ne peut démarrer ou arrêter le coffre entre-temps.
//! - **Rien ne se touche tant qu'une ancienne version (0.8.x) tourne ou que ses données attendent d'être reprises** :
//!   copier ou remplacer le coffre sous elle le corromprait.
//! - **La phrase des sauvegardes est un secret** (`secrets\phrase-sauvegardes`), jamais renvoyée à l'interface.
//! - **Une phrase fausse ou une archive abîmée se découvrent avant l'arrêt du coffre** : on relit l'archive d'abord.
//! - La sauvegarde quotidienne, comme celle de la 0.8.x : toutes les 24 heures tant que l'appli tourne (premier passage
//!   deux minutes après le lancement, puis toutes les 30 minutes), si un dossier est choisi et que le coffre existe.

use std::path::{Path, PathBuf};
use std::time::Duration;

use aria_coeur::fenetre::{Etat, taches};
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::commandes::{ServiceCoffre, tache_du_coffre};
use super::reglages::{ErreursDeSaisie, generale};
use super::services::enregistrer;
use super::{Attente, EtatMoteur};
use crate::parametres::{Parametres, SECRET_PHRASE};
use crate::sauvegarde::{self, ErreurSauvegarde, Info, chiffre};

/// Ce qu'on dit tant qu'aucun dossier n'est choisi.
const DOSSIER_NON_CHOISI: &str = "choisis d'abord le dossier des sauvegardes";

/// Le premier passage de la sauvegarde quotidienne, après le lancement : le coffre a le temps de démarrer.
const PREMIER_PASSAGE: Duration = Duration::from_secs(2 * 60);
/// Le rythme des passages suivants.
const PAS_DE_PASSAGE: Duration = Duration::from_secs(30 * 60);
/// Le temps entre deux sauvegardes quotidiennes.
const UN_JOUR: time::Duration = time::Duration::hours(24);

/// Le dossier du coffre de Vaultwarden.
pub fn dossier_du_coffre(dossier: &Dossier) -> PathBuf {
    dossier.racine().join("data")
}

// ---------------------------------------------------------------------------------------------------------------
// Ce que la page voit
// ---------------------------------------------------------------------------------------------------------------

/// L'état de la page Sauvegardes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VueDesSauvegardes {
    /// Vide tant qu'il n'est pas choisi.
    pub dossier: String,
    /// Sur le même lecteur que le coffre, et hors OneDrive : une panne du disque emporterait les deux.
    pub meme_disque: bool,
    pub auto: bool,
    /// La date de la dernière sauvegarde (RFC 3339), s'il y en a eu une.
    pub derniere: Option<String>,
    pub liste: Vec<Info>,
    pub garder: usize,
    /// Les nouvelles sauvegardes sont chiffrées (et la phrase est rangée).
    pub chiffrees: bool,
    /// Pourquoi la liste n'a pas pu être lue, s'il y a un souci.
    pub erreur: Option<String>,
}

/// Les deux chemins sont-ils sur le même lecteur (`C:`, `D:`…) ?
pub fn meme_disque(a: &Path, b: &Path) -> bool {
    use std::path::Component;
    let lecteur = |p: &Path| match p.components().next() {
        Some(Component::Prefix(prefixe)) => Some(prefixe.as_os_str().to_string_lossy().to_lowercase()),
        _ => None,
    };
    matches!((lecteur(a), lecteur(b)), (Some(x), Some(y)) if x == y)
}

/// Ce chemin est-il dans un dossier que OneDrive synchronise ? `variable` lit une variable d'environnement.
pub fn sur_onedrive(chemin: &Path, variable: impl Fn(&str) -> Option<String>) -> bool {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .any(|nom| {
            variable(nom)
                .filter(|racine| !racine.trim().is_empty())
                .is_some_and(|racine| minuscules(chemin).starts_with(&minuscules(Path::new(&racine))))
        })
}

/// Un chemin comparable : minuscules, séparateurs droits, sans barre finale.
fn minuscules(chemin: &Path) -> String {
    let texte = chemin.to_string_lossy().to_lowercase().replace('\\', "/");
    let texte = texte.trim_end_matches('/').to_owned();
    // Une racine voisine (`c:/onedrive2`) n'est pas un enfant de `c:/onedrive` : on compare par dossiers entiers.
    format!("{texte}/")
}

/// Lit la page : les réglages, et la liste des sauvegardes du dossier choisi.
pub fn vue(dossier: &Dossier, variable: impl Fn(&str) -> Option<String>) -> VueDesSauvegardes {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let mut vue = VueDesSauvegardes {
        dossier: parametres.dossier_sauvegarde.clone(),
        meme_disque: false,
        auto: parametres.sauvegarde_auto,
        derniere: parametres.derniere_sauvegarde.clone(),
        liste: Vec::new(),
        garder: sauvegarde::GARDER,
        chiffrees: parametres.sauvegardes_chiffrees,
        erreur: None,
    };
    if parametres.dossier_sauvegarde.is_empty() {
        return vue;
    }
    let choisi = Path::new(&parametres.dossier_sauvegarde);
    vue.meme_disque = meme_disque(choisi, &dossier_du_coffre(dossier)) && !sur_onedrive(choisi, &variable);
    match sauvegarde::lister(choisi) {
        Ok(liste) => vue.liste = liste,
        Err(erreur) => vue.erreur = Some(erreur.to_string()),
    }
    vue
}

// ---------------------------------------------------------------------------------------------------------------
// Les réglages
// ---------------------------------------------------------------------------------------------------------------

/// Range le dossier des sauvegardes, qu'on crée s'il n'existe pas. Rien n'est écrit si le dossier est refusé.
///
/// # Errors
/// Le dossier est vide, relatif, dans le coffre lui-même (une restauration le mettrait de côté avec lui), ou ne se
/// crée pas.
pub fn ranger_le_dossier(dossier: &Dossier, saisie: &str) -> Result<Parametres, ErreursDeSaisie> {
    let saisie = saisie.trim().trim_matches('"').trim();
    if saisie.is_empty() {
        return Err(generale(DOSSIER_NON_CHOISI));
    }
    let chemin = Path::new(saisie);
    if !chemin.is_absolute() {
        return Err(generale(
            "donne un chemin complet, qui commence par un lecteur (exemple : D:\\Sauvegardes\\Aria-Vault)",
        ));
    }
    let chemin = std::path::absolute(chemin).map_err(|e| generale(format!("chemin invalide : {e}")))?;
    let coffre = dossier_du_coffre(dossier);
    if minuscules(&chemin).starts_with(&minuscules(&coffre)) {
        return Err(generale(
            "ce dossier est dans celui du coffre : une restauration le mettrait de côté avec lui ; choisis-en un autre",
        ));
    }
    std::fs::create_dir_all(&chemin).map_err(|e| {
        generale(format!(
            "le dossier {} ne peut pas être créé : {e}",
            chemin.display()
        ))
    })?;
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.dossier_sauvegarde = chemin.to_string_lossy().into_owned();
    enregistrer(dossier, &mut reglages, &parametres)?;
    Ok(parametres)
}

/// La phrase rangée des sauvegardes, s'il y en a une qui se relit.
pub fn phrase_rangee(dossier: &Dossier, protection: &impl Protection) -> Option<String> {
    Coffre::du_dossier(dossier, protection)
        .lire(SECRET_PHRASE)
        .ok()
        .flatten()
        .filter(|p| !p.is_empty())
}

/// Active (avec la phrase) ou désactive le chiffrement des **nouvelles** sauvegardes. Les anciennes ne changent pas.
///
/// # Errors
/// La phrase est trop courte, ou ne se range pas.
pub fn ranger_le_chiffrement(
    dossier: &Dossier,
    protection: &impl Protection,
    actif: bool,
    phrase: &str,
) -> Result<Parametres, ErreursDeSaisie> {
    let coffre = Coffre::du_dossier(dossier, protection);
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    if actif {
        chiffre::verifier_la_phrase(phrase).map_err(|e| generale(e.to_string()))?;
        // La phrase d'abord : si les réglages échouent ensuite, il reste une phrase sans effet, jamais l'inverse (des
        // sauvegardes « chiffrées » sans phrase).
        coffre
            .enregistrer(SECRET_PHRASE, phrase)
            .map_err(|e| generale(format!("la phrase n'a pas pu être rangée : {e}")))?;
        parametres.sauvegardes_chiffrees = true;
        enregistrer(dossier, &mut reglages, &parametres)?;
    } else {
        parametres.sauvegardes_chiffrees = false;
        enregistrer(dossier, &mut reglages, &parametres)?;
        coffre.supprimer(SECRET_PHRASE).map_err(|e| {
            generale(format!(
                "le chiffrement est désactivé, mais la phrase n'a pas pu être effacée : {e}"
            ))
        })?;
    }
    Ok(parametres)
}

/// Faut-il faire la sauvegarde quotidienne maintenant ?
pub fn est_due(parametres: &Parametres, maintenant: OffsetDateTime, coffre_present: bool) -> bool {
    if !parametres.sauvegarde_auto
        || parametres.dossier_sauvegarde.is_empty()
        || parametres.domaine.trim().is_empty()
    {
        return false;
    }
    if !coffre_present {
        return false;
    }
    match parametres
        .derniere_sauvegarde
        .as_deref()
        .and_then(|texte| OffsetDateTime::parse(texte, &Rfc3339).ok())
    {
        Some(derniere) => maintenant - derniere >= UN_JOUR,
        None => true,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Les gestes
// ---------------------------------------------------------------------------------------------------------------

/// Ce qui attend l'utilisateur, en une phrase.
fn phrase_de_l_attente(attente: &Attente) -> String {
    match attente {
        Attente::AncienneVersion { version } => {
            format!("Une ancienne version d'Aria Vault ({version}) tourne encore : elle tient le coffre.")
        }
        Attente::Reprise => "Les données de ta 0.8.x attendent d'être reprises.".to_owned(),
    }
}

/// Pourquoi on ne touche pas au coffre maintenant : une ancienne version le tient, ou ses données attendent.
fn refus_si_attente(service: &ServiceCoffre) -> Option<String> {
    service
        .apercu()
        .etat
        .attente
        .map(|a| format!("{} Fais-le d'abord sur l'accueil.", phrase_de_l_attente(&a)))
}

/// Fait un travail qui demande que Vaultwarden soit arrêté : l'arrête s'il tournait, fait le travail (sur un fil à part),
/// puis le relance — s'il tournait, ou, avec `relancer_meme_arrete`, s'il est configuré.
///
/// # Errors
/// Le message du travail, ou de son fil s'il s'est interrompu. Une relance qui échoue est écrite au journal.
async fn coffre_en_pause<R: Send + 'static>(
    app: &AppHandle,
    service: &ServiceCoffre,
    operation: &str,
    relancer_meme_arrete: bool,
    travail: impl FnOnce() -> Result<R, String> + Send + 'static,
) -> Result<R, String> {
    let domaine = service.domaine();
    let mut coffre = service.coffre.lock().await;
    let tournait = matches!(coffre.etat().moteur, EtatMoteur::Actif { .. });
    service.commencer(app, operation);
    if tournait {
        crate::carnet::consigner(
            service.dossier(),
            "sauvegarde",
            &format!("coffre mis en pause : {operation}"),
        );
        coffre.arreter().await;
    }
    let resultat = tokio::task::spawn_blocking(travail)
        .await
        .map_err(|e| format!("l'opération s'est interrompue ({e})"))
        .and_then(|r| r);
    if (tournait || relancer_meme_arrete)
        && !domaine.is_empty()
        && let Err(erreur) = coffre.demarrer(&domaine).await
    {
        crate::carnet::consigner(
            service.dossier(),
            "coffre",
            &format!("relance après {operation} : {erreur}"),
        );
    }
    service.terminer(app, &coffre);
    resultat
}

/// Fait une sauvegarde maintenant, avec ce qui est réglé. `attendue` : l'utilisateur l'a demandée et l'attend (écran
/// « en cours ») ; la sauvegarde quotidienne, elle, reste discrète.
async fn sauvegarder(
    app: &AppHandle,
    service: &ServiceCoffre,
    protection: Dpapi,
    attendue: bool,
) -> Result<Info, String> {
    if let Some(refus) = refus_si_attente(service) {
        return Err(refus);
    }
    let dossier = service.dossier().clone();
    let parametres: Parametres = Reglages::charger(&dossier).de_l_appli();
    if parametres.dossier_sauvegarde.is_empty() {
        return Err(DOSSIER_NON_CHOISI.to_owned());
    }
    let phrase = if parametres.sauvegardes_chiffrees {
        match phrase_rangee(&dossier, &protection) {
            Some(phrase) => Some(phrase),
            None => {
                let message =
                    "sauvegardes chiffrées activées, mais aucune phrase ne se relit : choisis-la de nouveau";
                crate::carnet::consigner(
                    &dossier,
                    "sauvegarde",
                    &format!("sauvegarde impossible : {message}"),
                );
                return Err(message.to_owned());
            }
        }
    } else {
        None
    };
    let tache = tache_du_coffre(app, "Sauvegarde du coffre", "copie, puis relecture");
    if attendue {
        tache.en_grand();
    }
    let (donnees, dest) = (
        dossier_du_coffre(&dossier),
        PathBuf::from(&parametres.dossier_sauvegarde),
    );
    let resultat = coffre_en_pause(app, service, "Sauvegarde du coffre", false, move || {
        let info = sauvegarde::creer(
            &donnees,
            &dest,
            sauvegarde::maintenant_locale(),
            phrase.as_deref(),
        )
        .map_err(|e| e.to_string())?;
        // La rotation vient après la copie vérifiée : on ne supprime les anciennes que quand la nouvelle est bonne.
        let purge = sauvegarde::purger(&dest, sauvegarde::GARDER).map_err(|e| format!("rotation : {e}"));
        Ok((info, purge))
    })
    .await;
    match resultat {
        Ok((info, purge)) => {
            let taille = taille_lisible(info.taille);
            let chiffree = if info.chiffree { " chiffrée" } else { "" };
            crate::carnet::consigner(
                &dossier,
                "sauvegarde",
                &format!("sauvegarde{chiffree} créée : {} ({taille})", info.nom),
            );
            match purge {
                Ok(supprimees) if !supprimees.is_empty() => crate::carnet::consigner(
                    &dossier,
                    "sauvegarde",
                    &format!(
                        "rotation : {} ancienne(s) sauvegarde(s) supprimée(s)",
                        supprimees.len()
                    ),
                ),
                Ok(_) => {}
                Err(erreur) => crate::carnet::consigner(&dossier, "sauvegarde", &erreur),
            }
            noter_la_date(&dossier);
            tache.finir(Ok(format!("{} ({taille})", info.nom)));
            Ok(info)
        }
        Err(message) => {
            crate::carnet::consigner(
                &dossier,
                "sauvegarde",
                &format!("sauvegarde impossible : {message}"),
            );
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

/// Note que la dernière sauvegarde vient d'être faite. Un échec n'annule pas la sauvegarde : on le dit, c'est tout.
pub(super) fn noter_la_date(dossier: &Dossier) {
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.derniere_sauvegarde = OffsetDateTime::now_utc().format(&Rfc3339).ok();
    if let Err(e) = enregistrer(dossier, &mut reglages, &parametres) {
        crate::carnet::consigner(
            dossier,
            "sauvegarde",
            &format!(
                "la date de la sauvegarde n'a pas pu être notée : {}",
                e.values().cloned().collect::<String>()
            ),
        );
    }
}

/// `48,3 Mo`, `812 Ko` : une taille que l'utilisateur lit.
fn taille_lisible(octets: u64) -> String {
    const KO: u64 = 1024;
    const MO: u64 = 1024 * KO;
    const GO: u64 = 1024 * MO;
    // Une taille de fichier tient largement dans la précision d'un flottant : l'arrondi d'affichage est voulu.
    #[allow(clippy::cast_precision_loss, reason = "affichage arrondi")]
    let en = |unite: u64| octets as f64 / unite as f64;
    let (valeur, unite) = if octets >= GO {
        (en(GO), "Go")
    } else if octets >= MO {
        (en(MO), "Mo")
    } else {
        (en(KO), "Ko")
    };
    format!("{valeur:.1} {unite}").replace('.', ",")
}

// ---------------------------------------------------------------------------------------------------------------
// Les commandes
// ---------------------------------------------------------------------------------------------------------------

/// Ce que la page Sauvegardes affiche.
#[tauri::command]
pub async fn lire_les_sauvegardes(etat: State<'_, Etat>) -> Result<VueDesSauvegardes, String> {
    let dossier = etat.dossier.clone();
    // La liste lit un dossier (peut-être sur le réseau ou OneDrive) : sur un fil à part.
    tokio::task::spawn_blocking(move || vue(&dossier, |nom| std::env::var(nom).ok()))
        .await
        .map_err(|e| format!("la lecture s'est interrompue ({e})"))
}

/// Range le dossier des sauvegardes.
#[tauri::command]
pub fn regler_le_dossier_des_sauvegardes(
    etat: State<'_, Etat>,
    chemin: String,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = ranger_le_dossier(&etat.dossier, &chemin)?;
    crate::carnet::consigner(
        &etat.dossier,
        "sauvegarde",
        &format!("dossier des sauvegardes : {}", parametres.dossier_sauvegarde),
    );
    Ok(parametres)
}

/// Ouvre le dossier des sauvegardes dans l'Explorateur.
#[tauri::command]
pub fn ouvrir_le_dossier_des_sauvegardes(etat: State<'_, Etat>) -> Result<(), String> {
    let parametres: Parametres = Reglages::charger(&etat.dossier).de_l_appli();
    if parametres.dossier_sauvegarde.is_empty() {
        return Err(DOSSIER_NON_CHOISI.to_owned());
    }
    std::fs::create_dir_all(&parametres.dossier_sauvegarde)
        .map_err(|e| format!("le dossier ne peut pas être créé : {e}"))?;
    std::process::Command::new("explorer")
        .arg(&parametres.dossier_sauvegarde)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("l'Explorateur ne s'est pas ouvert : {e}"))
}

/// Active (avec la phrase) ou désactive le chiffrement des nouvelles sauvegardes.
#[tauri::command]
pub fn regler_le_chiffrement_des_sauvegardes(
    etat: State<'_, Etat>,
    actif: bool,
    phrase: String,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = ranger_le_chiffrement(&etat.dossier, &Dpapi, actif, &phrase)?;
    crate::carnet::consigner(
        &etat.dossier,
        "sauvegarde",
        if actif {
            "les prochaines sauvegardes seront chiffrées par ta phrase de passe"
        } else {
            "les prochaines sauvegardes ne seront plus chiffrées"
        },
    );
    Ok(parametres)
}

/// Sauvegarde le coffre maintenant. Il est mis en pause quelques secondes pendant la copie.
#[tauri::command]
pub async fn sauvegarder_maintenant(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<Info, String> {
    sauvegarder(&app, &service, Dpapi, true).await
}

/// L'issue d'une demande de restauration : faite, ou la phrase d'une sauvegarde chiffrée est à donner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "quoi", rename_all = "camelCase")]
pub enum IssueDeLaRestauration {
    /// Le coffre est remplacé ; l'ancien est à côté, dans ce dossier.
    #[serde(rename_all = "camelCase")]
    Faite { ancien: Option<String> },
    /// Il faut la phrase de cette sauvegarde chiffrée, ou celle qu'on a donnée est fausse. Rien n'a été modifié.
    #[serde(rename_all = "camelCase")]
    PhraseDemandee { message: Option<String> },
}

/// Remplace le coffre par une sauvegarde de la liste. Pour une sauvegarde chiffrée, une phrase vide veut dire « celle
/// qui est rangée sur ce PC ». **Une phrase fausse ou une archive abîmée se découvrent avant que le coffre soit arrêté.**
#[tauri::command]
pub async fn restaurer_une_sauvegarde(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
    nom: String,
    phrase: String,
) -> Result<IssueDeLaRestauration, String> {
    if sauvegarde::date_du_nom(&nom).is_none() {
        return Err("nom de sauvegarde invalide".to_owned());
    }
    if let Some(refus) = refus_si_attente(&service) {
        return Err(refus);
    }
    let dossier = service.dossier().clone();
    let parametres: Parametres = Reglages::charger(&dossier).de_l_appli();
    if parametres.dossier_sauvegarde.is_empty() {
        return Err(DOSSIER_NON_CHOISI.to_owned());
    }
    let archive = PathBuf::from(&parametres.dossier_sauvegarde).join(&nom);
    let chiffree = sauvegarde::est_chiffree(&nom);
    let (phrase, rangee) = if chiffree && phrase.is_empty() {
        match phrase_rangee(&dossier, &Dpapi) {
            Some(rangee) => (Some(rangee), true),
            None => return Ok(IssueDeLaRestauration::PhraseDemandee { message: None }),
        }
    } else {
        (chiffree.then_some(phrase), false)
    };
    let donnees = dossier_du_coffre(&dossier);
    let travail = dossier.racine().to_path_buf();
    // 1. L'archive se relit en entier, phrase comprise, avant que le coffre soit arrêté.
    let a_relire = (archive.clone(), phrase.clone(), travail);
    let relecture = tokio::task::spawn_blocking(move || {
        sauvegarde::verifier(&a_relire.0, a_relire.1.as_deref(), &a_relire.2)
    })
    .await
    .map_err(|e| format!("la relecture s'est interrompue ({e})"))?;
    match relecture {
        Ok(()) => {}
        Err(ErreurSauvegarde::Chiffre(chiffre::ErreurChiffre::Phrase)) => {
            let message = if rangee {
                "cette sauvegarde a été chiffrée avec une autre phrase : saisis celle de l'époque"
            } else {
                "phrase incorrecte : rien n'a été modifié"
            };
            return Ok(IssueDeLaRestauration::PhraseDemandee {
                message: Some(message.to_owned()),
            });
        }
        Err(erreur) => {
            crate::carnet::consigner(
                &dossier,
                "sauvegarde",
                &format!("restauration de {nom} : {erreur}"),
            );
            return Err(erreur.to_string());
        }
    }
    // 2. Le remplacement, coffre arrêté. Il repart ensuite s'il est configuré, même s'il était arrêté.
    let tache = tache_du_coffre(&app, "Restauration du coffre", "remplacement du coffre");
    tache.en_grand();
    let titre = format!("Restauration de {nom}");
    let resultat = coffre_en_pause(&app, &service, "Restauration du coffre", true, move || {
        sauvegarde::restaurer(
            &archive,
            &donnees,
            sauvegarde::maintenant_locale(),
            phrase.as_deref(),
        )
        .map_err(|e| e.to_string())
    })
    .await;
    conclure(&dossier, tache, &titre, resultat).map(|ancien| IssueDeLaRestauration::Faite { ancien })
}

/// Remplace le coffre par un autre dossier `data` (par exemple celui de l'ancien Vaultwarden), dont seul l'essentiel
/// est copié. L'ancien coffre est mis de côté, rien n'est supprimé.
#[tauri::command]
pub async fn importer_un_ancien_coffre(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
    chemin: String,
) -> Result<Option<String>, String> {
    if let Some(refus) = refus_si_attente(&service) {
        return Err(refus);
    }
    let source = PathBuf::from(chemin.trim().trim_matches('"').trim());
    if source.as_os_str().is_empty() || !source.is_absolute() {
        return Err(
            "donne le chemin complet de l'ancien dossier data (celui qui contient db.sqlite3)".to_owned(),
        );
    }
    if !source.join("db.sqlite3").is_file() {
        return Err(ErreurSauvegarde::PasDeCoffre.to_string());
    }
    let dossier = service.dossier().clone();
    let donnees = dossier_du_coffre(&dossier);
    let tache = tache_du_coffre(&app, "Import d'un ancien coffre", "copie de l'essentiel");
    tache.en_grand();
    // Sans le dossier choisi : le journal ne nomme aucun fichier de l'utilisateur.
    let titre = "Importation d'un ancien coffre";
    let resultat = coffre_en_pause(&app, &service, "Import d'un ancien coffre", true, move || {
        sauvegarde::importer(&source, &donnees, sauvegarde::maintenant_locale()).map_err(|e| e.to_string())
    })
    .await;
    conclure(&dossier, tache, titre, resultat)
}

/// Écrit l'issue d'un remplacement du coffre au journal et dans la tâche ; rend le dossier de l'ancien coffre.
fn conclure(
    dossier: &Dossier,
    tache: taches::Tache,
    titre: &str,
    resultat: Result<Option<PathBuf>, String>,
) -> Result<Option<String>, String> {
    match resultat {
        Ok(ancien) => {
            let ancien = ancien.map(|a| a.to_string_lossy().into_owned());
            if let Some(a) = &ancien {
                crate::carnet::consigner(dossier, "sauvegarde", &format!("ancien coffre mis de côté : {a}"));
            }
            crate::carnet::consigner(dossier, "sauvegarde", &format!("{titre} terminée"));
            tache.finir(Ok(format!("{titre} terminée")));
            Ok(ancien)
        }
        Err(message) => {
            crate::carnet::consigner(dossier, "sauvegarde", &format!("{titre} : {message}"));
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Au lancement et chaque jour
// ---------------------------------------------------------------------------------------------------------------

/// Au lancement, avant Vaultwarden : termine ou annule un remplacement du coffre interrompu (coupure, plantage).
pub fn reparer_au_lancement(dossier: &Dossier) {
    match sauvegarde::reparer(&dossier_du_coffre(dossier)) {
        Ok(Some(message)) => crate::carnet::consigner(dossier, "sauvegarde", &message),
        Ok(None) => {}
        Err(erreur) => {
            crate::carnet::consigner(dossier, "sauvegarde", &format!("réparation du coffre : {erreur}"))
        }
    }
}

/// La sauvegarde quotidienne : un premier passage deux minutes après le lancement, puis toutes les 30 minutes. Chaque
/// passage ne fait rien tant que 24 heures ne se sont pas écoulées depuis la dernière sauvegarde.
pub async fn boucle_quotidienne(app: AppHandle) {
    tokio::time::sleep(PREMIER_PASSAGE).await;
    loop {
        passage_quotidien(&app).await;
        tokio::time::sleep(PAS_DE_PASSAGE).await;
    }
}

async fn passage_quotidien(app: &AppHandle) {
    let Some(service) = app.try_state::<ServiceCoffre>() else {
        return;
    };
    let dossier = service.dossier().clone();
    let parametres: Parametres = Reglages::charger(&dossier).de_l_appli();
    let coffre_present = dossier_du_coffre(&dossier).join("db.sqlite3").is_file();
    if !est_due(&parametres, OffsetDateTime::now_utc(), coffre_present) {
        return;
    }
    crate::carnet::consigner(&dossier, "sauvegarde", "sauvegarde quotidienne");
    // Une erreur est déjà au journal, avec son message : la sauvegarde quotidienne n'a personne à qui la montrer.
    let _ = sauvegarder(app, &service, Dpapi, false).await;
}

#[cfg(test)]
#[path = "sauvegardes_tests.rs"]
mod tests;
