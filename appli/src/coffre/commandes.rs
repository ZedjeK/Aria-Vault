//! Les commandes du coffre pour l'interface, et l'état qu'elles partagent.
//!
//! Chaque commande est aussi dans `build.rs` et dans `capabilities\principale.json`, sinon l'interface ne peut pas
//! l'appeler. Les erreurs remontent en texte français que l'interface montre telles quelles : jamais un secret, une
//! adresse de requête ni un identifiant dedans (les pièces y veillent).
//!
//! **Deux commandes sont des gestes que l'utilisateur accepte** : `fermer_l_ancienne_version` (ferme sa 0.8.x) et
//! `reprendre_les_donnees` (copie et convertit ses données). Le service ne les fait jamais de lui-même ; il dit
//! seulement qu'elles attendent (`attente` dans l'état).
//!
//! Une opération longue (démarrer Vaultwarden, obtenir un certificat) tient le verrou du service pendant qu'elle
//! dure ; l'état que `etat_du_coffre` rend est donc un aperçu gardé à part, qui ne fait jamais attendre
//! l'interface, avec le nom de l'opération en cours.

use std::sync::Mutex as VerrouStd;
use std::time::Duration;

use aria_coeur::fenetre::{FENETRE, icone, taches};
use aria_coeur::reprise::Bilan;
use aria_coeur::secrets::Dpapi;
use aria_coeur::{Dossier, Reglages};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

use super::reel::heritage::dossier_de_l_ancienne;
use super::reel::{CoffreReel, accepter_l_accord_d_abonne, coffre_reel};
use super::{ErreurCoffre, EtatCoffre, EtatMoteur, avant_moteur, presence};
use crate::dns::Fournisseur;
use crate::parametres::Parametres;
use crate::releve::systeme_windows::SystemeWindows;
use crate::releve::{self, Delais};
use crate::reprise::{self, dpapi_ancien::DpapiAncien};

/// La version de l'appli : celle de `Cargo.toml`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// L'événement que l'interface écoute pour suivre l'état du coffre.
pub const EVENEMENT: &str = "coffre-etat";

/// Ce que l'interface reçoit : l'état du coffre, et l'opération en cours s'il y en a une.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtatPourLInterface {
    #[serde(flatten)]
    pub etat: EtatCoffre,
    /// Par exemple « Démarrage du coffre » ; rien quand le service est au repos.
    pub operation: Option<String>,
}

/// Le service du coffre, tel que les commandes et le greffon le partagent.
pub struct ServiceCoffre {
    pub coffre: Mutex<CoffreReel>,
    dossier: Dossier,
    apercu: VerrouStd<EtatPourLInterface>,
}

impl ServiceCoffre {
    pub fn new(dossier: Dossier) -> Self {
        let mut coffre = coffre_reel(dossier.clone(), VERSION);
        // Ce qui attend l'utilisateur se voit dès le lancement, sans rien démarrer.
        coffre.reevaluer_l_attente();
        let apercu = EtatPourLInterface {
            etat: coffre.etat().clone(),
            operation: None,
        };
        Self {
            coffre: Mutex::new(coffre),
            dossier,
            apercu: VerrouStd::new(apercu),
        }
    }

    /// Le domaine du coffre, tel que les réglages le disent ; vide s'il n'est pas réglé.
    pub fn domaine(&self) -> String {
        let parametres: Parametres = Reglages::charger(&self.dossier).de_l_appli();
        parametres.domaine.trim().to_owned()
    }

    pub fn dossier(&self) -> &Dossier {
        &self.dossier
    }

    pub fn apercu(&self) -> EtatPourLInterface {
        self.apercu
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Une opération commence : l'aperçu le dit, l'interface l'apprend.
    pub(super) fn commencer(&self, app: &AppHandle, operation: &str) {
        self.apercu
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .operation = Some(operation.to_owned());
        self.diffuser(app);
    }

    /// L'opération est finie : l'aperçu reprend l'état du service.
    pub fn terminer(&self, app: &AppHandle, coffre: &CoffreReel) {
        *self
            .apercu
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = EtatPourLInterface {
            etat: coffre.etat().clone(),
            operation: None,
        };
        self.regler_la_veille();
        self.diffuser(app);
    }

    /// La veille du PC : empêchée tant que Vaultwarden tourne et que l'utilisateur l'a demandé, permise sinon. Appelée à
    /// chaque changement d'état, et quand l'utilisateur coche ou décoche le réglage.
    pub fn regler_la_veille(&self) {
        let parametres: Parametres = Reglages::charger(&self.dossier).de_l_appli();
        let servi = matches!(self.apercu().etat.moteur, EtatMoteur::Actif { .. });
        if let Err(message) = crate::eveil::regler(parametres.empecher_veille && servi) {
            crate::carnet::consigner(&self.dossier, "veille", &message);
        }
    }

    /// Dit à l'interface où en est le coffre. Sans fenêtre à l'écoute, rien ne se perd : elle relit l'état à l'ouverture.
    pub fn diffuser(&self, app: &AppHandle) {
        // Aucune fenêtre ouverte (appli rangée dans la zone de notification) : l'événement n'a pas de destinataire.
        let _ = app.emit_to(FENETRE, EVENEMENT, self.apercu());
        self.montrer_sur_l_icone(app);
    }

    /// L'icône de notification dit où en est le coffre. Seuls « actif » et « à regarder » sont posés ici : les tâches
    /// en cours et les mises à jour viennent du socle.
    fn montrer_sur_l_icone(&self, app: &AppHandle) {
        let apercu = self.apercu();
        let presence = presence::du_coffre(&apercu.etat);
        icone::changer(app, |etat| {
            etat.actif = presence.actif;
            etat.attention = presence.attention;
        });
        // « Ouvrir le coffre » est grisée tant qu'il n'y a rien à ouvrir.
        let ouvrable = matches!(apercu.etat.moteur, EtatMoteur::Actif { .. });
        icone::activer_entree(app, presence::OUVRIR, ouvrable);
    }
}

/// Le bouton « Ouvrir le coffre » de l'accueil.
#[tauri::command]
pub fn ouvrir_le_coffre(service: State<'_, ServiceCoffre>) -> Result<(), String> {
    ouvrir(&service)
}

/// Les lignes d'Aria Vault dans le menu de l'icône. Sans fenêtre pour montrer une erreur, elle va au journal.
pub fn sur_menu(app: &AppHandle, id: &str) {
    if id != presence::OUVRIR {
        return;
    }
    let Some(service) = app.try_state::<ServiceCoffre>() else {
        return;
    };
    if let Err(message) = ouvrir(&service) {
        crate::carnet::consigner(service.dossier(), "coffre", &message);
    }
}

/// Ouvre le coffre dans le navigateur : à son adresse HTTPS quand le relais sert, sinon sur ce PC.
fn ouvrir(service: &ServiceCoffre) -> Result<(), String> {
    let parametres: Parametres = Reglages::charger(service.dossier()).de_l_appli();
    // Un fournisseur inconnu ne bloque pas : l'adresse de ce PC reste ouvrable.
    let fournisseur = Fournisseur::depuis_id(&parametres.fournisseur).unwrap_or(Fournisseur::DuckDns);
    let adresse = presence::adresse(&service.apercu().etat, fournisseur, &parametres.domaine)?;
    // L'Explorateur confie l'adresse au navigateur par défaut, sans passer par un interpréteur de commandes.
    std::process::Command::new("explorer")
        .arg(&adresse)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("le navigateur ne s'est pas ouvert : {e}"))
}

/// Un refus du service qui n'est pas une panne : l'ancienne version ou la reprise attendent l'utilisateur. L'état le
/// dit (`attente`) ; l'interface n'a pas à montrer une erreur.
const fn est_une_attente(erreur: &ErreurCoffre) -> bool {
    matches!(
        erreur,
        ErreurCoffre::AncienneVersion(_) | ErreurCoffre::RepriseAFaire
    )
}

/// L'état du coffre, tout de suite, même pendant qu'une opération longue tient le service.
#[tauri::command]
pub fn etat_du_coffre(service: State<'_, ServiceCoffre>) -> EtatPourLInterface {
    service.apercu()
}

/// Ferme une ancienne version d'Aria Vault encore lancée, **à la demande de l'utilisateur** : sur le signal que la
/// 0.8.x écoute, puis, si elle ne répond pas, de force. Vaultwarden s'arrête avec elle.
#[tauri::command]
pub async fn fermer_l_ancienne_version(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<String, String> {
    let Some(base) = dossier_de_l_ancienne() else {
        return Err("le dossier de l'ancienne version est introuvable".to_owned());
    };
    let tache = tache_du_coffre(
        &app,
        "Fermeture de l'ancienne version",
        "signal de fermeture, puis attente",
    );
    let resultat = tokio::task::spawn_blocking(move || {
        releve::relever(
            &base,
            VERSION,
            std::process::id(),
            &SystemeWindows::new(releve::SIGNAL_0_8),
            Delais::default(),
        )
    })
    .await
    .map_err(|e| format!("la fermeture s'est interrompue ({e})"))?;
    let message = resultat.message(VERSION);
    if let Some(ligne) = &message {
        crate::carnet::consigner(service.dossier(), "relève", ligne);
    }
    if !resultat.libre() {
        let raison = message.unwrap_or_default();
        tache.finir(Err(raison.clone()));
        return Err(raison);
    }
    // La place est faite : l'attente de l'ancienne version tombe, celle de la reprise reste s'il y en a une.
    {
        let mut coffre = service.coffre.lock().await;
        coffre.reevaluer_l_attente();
        service.terminer(&app, &coffre);
    }
    let bilan = message.unwrap_or_else(|| "aucune ancienne version n'est lancée".to_owned());
    tache.finir(Ok(bilan.clone()));
    Ok(bilan)
}

/// Reprend les données de la 0.8.x, **à la demande de l'utilisateur** : copie de sécurité, puis conversion (voir
/// `reprise`). Refusée tant qu'une ancienne version tourne : sa base serait copiée en plein travail. Rend le bilan, ou
/// rien si la reprise avait déjà eu lieu.
#[tauri::command]
pub async fn reprendre_les_donnees(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<Option<Bilan>, String> {
    if let Some(base) = dossier_de_l_ancienne() {
        let tourne = releve::detecter(
            &base,
            VERSION,
            std::process::id(),
            &SystemeWindows::new(releve::SIGNAL_0_8),
        );
        if let Some(instance) = tourne {
            return Err(format!(
                "une ancienne version d'Aria Vault ({}) tourne encore : ferme-la d'abord",
                instance.version
            ));
        }
    }
    let dossier = service.dossier().clone();
    let tache = tache_du_coffre(
        &app,
        "Reprise des données de la 0.8.x",
        "copie de sécurité, puis conversion",
    );
    tache.en_grand();
    let pour_la_reprise = dossier.clone();
    let resultat =
        tokio::task::spawn_blocking(move || reprise::reprendre(&pour_la_reprise, &DpapiAncien, &Dpapi))
            .await
            .map_err(|e| format!("la reprise s'est interrompue ({e})"))?;
    match resultat {
        Ok(bilan) => {
            tache.finir(Ok("reprise faite".to_owned()));
            // L'état change : plus d'attente de reprise.
            let mut coffre = service.coffre.lock().await;
            coffre.reevaluer_l_attente();
            service.terminer(&app, &coffre);
            Ok(bilan)
        }
        Err(erreur) => {
            let message = erreur.to_string();
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

/// Commence une tâche du coffre. Aucune ne sait s'arrêter en route : « Annuler » ne se montre pas. Celles que
/// l'utilisateur attend passent ensuite « en grand », par [`taches::Tache::en_grand`].
pub(super) fn tache_du_coffre(app: &AppHandle, libelle: &str, detail: &str) -> taches::Tache {
    let tache = taches::commencer(app, libelle);
    tache.sans_annulation();
    tache.avancer(None, detail);
    tache
}

/// Le prochain démarrage passe-t-il la base à un autre Vaultwarden ? À lire avant de démarrer : le démarrage le note.
pub(super) fn vaultwarden_change(dossier: &Dossier) -> bool {
    crate::vaultwarden::version().is_ok_and(|version| avant_moteur::change_de_moteur(dossier, &version))
}

/// La tâche d'un démarrage du coffre. En grand seulement quand Vaultwarden change : la copie puis la transformation
/// de la base s'attendent, un démarrage ordinaire non.
pub(super) fn tache_de_demarrage(app: &AppHandle, change: bool) -> taches::Tache {
    let detail = if change {
        "copie du coffre, puis premier démarrage du nouveau Vaultwarden"
    } else {
        "Vaultwarden, puis le relais HTTPS"
    };
    let tache = tache_du_coffre(app, "Démarrage du coffre", detail);
    if change {
        tache.en_grand();
    }
    tache
}

/// Démarre le coffre : Vaultwarden, puis le relais s'il y a un certificat valable. Une ancienne version à fermer ou
/// une reprise à faire ne sont pas des erreurs : l'état dit ce qui attend.
#[tauri::command]
pub async fn demarrer_le_coffre(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<EtatPourLInterface, String> {
    let domaine = service.domaine();
    if domaine.is_empty() {
        return Err("le domaine du coffre n'est pas réglé".to_owned());
    }
    let mut coffre = service.coffre.lock().await;
    service.commencer(&app, "Démarrage du coffre");
    let tache = tache_de_demarrage(&app, vaultwarden_change(service.dossier()));
    let resultat = coffre.demarrer(&domaine).await;
    service.terminer(&app, &coffre);
    match resultat {
        Ok(()) => {
            crate::carnet::consigner(service.dossier(), "coffre", "démarré");
            tache.finir(Ok("coffre démarré".to_owned()));
            Ok(service.apercu())
        }
        Err(erreur) if est_une_attente(&erreur) => {
            tache.finir(Ok(erreur.to_string()));
            Ok(service.apercu())
        }
        Err(erreur) => {
            let message = erreur.to_string();
            crate::carnet::consigner(service.dossier(), "coffre", &message);
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

/// Arrête le coffre : le relais, puis Vaultwarden.
#[tauri::command]
pub async fn arreter_le_coffre(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<EtatPourLInterface, String> {
    let mut coffre = service.coffre.lock().await;
    service.commencer(&app, "Arrêt du coffre");
    coffre.arreter().await;
    service.terminer(&app, &coffre);
    crate::carnet::consigner(service.dossier(), "coffre", "arrêté");
    Ok(service.apercu())
}

/// Applique les réglages que Vaultwarden ne lit qu'à son démarrage (push, e-mails, inscriptions, invitations) : il est
/// redémarré. S'il ne tourne pas, rien n'est fait : les réglages serviront à son prochain démarrage.
#[tauri::command]
pub async fn appliquer_les_reglages(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
) -> Result<EtatPourLInterface, String> {
    let domaine = service.domaine();
    if domaine.is_empty() {
        return Err("le domaine du coffre n'est pas réglé".to_owned());
    }
    let mut coffre = service.coffre.lock().await;
    if !matches!(coffre.etat().moteur, EtatMoteur::Actif { .. }) {
        return Ok(service.apercu());
    }
    service.commencer(&app, "Application des réglages");
    let tache = tache_du_coffre(&app, "Application des réglages", "Vaultwarden redémarre");
    coffre.arreter().await;
    let resultat = coffre.demarrer(&domaine).await;
    service.terminer(&app, &coffre);
    match resultat {
        Ok(()) => {
            crate::carnet::consigner(
                service.dossier(),
                "coffre",
                "redémarré pour appliquer les réglages",
            );
            tache.finir(Ok("réglages appliqués".to_owned()));
            Ok(service.apercu())
        }
        Err(erreur) if est_une_attente(&erreur) => {
            tache.finir(Ok(erreur.to_string()));
            Ok(service.apercu())
        }
        Err(erreur) => {
            let message = erreur.to_string();
            crate::carnet::consigner(service.dossier(), "coffre", &message);
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

/// Obtient un certificat pour le domaine du coffre, **à la demande de l'utilisateur**. `cgu_acceptees` dit s'il a
/// accepté l'accord d'abonné de Let's Encrypt : sans lui, aucun compte n'est créé. Le coffre démarre le relais ou
/// remplace son certificat à chaud.
#[tauri::command]
pub async fn obtenir_le_certificat(
    app: AppHandle,
    service: State<'_, ServiceCoffre>,
    cgu_acceptees: bool,
) -> Result<EtatPourLInterface, String> {
    let domaine = service.domaine();
    if domaine.is_empty() {
        return Err("le domaine du coffre n'est pas réglé".to_owned());
    }
    let mut coffre = service.coffre.lock().await;
    service.commencer(&app, "Obtention du certificat");
    let tache = tache_du_coffre(
        &app,
        "Obtention du certificat",
        "preuve DNS, puis certificat de Let's Encrypt",
    );
    tache.en_grand();
    accepter_l_accord_d_abonne(&mut coffre, cgu_acceptees);
    let resultat = coffre.obtenir_le_certificat(&domaine).await;
    // L'accord ne se garde pas d'une demande à l'autre : chaque demande le redit.
    accepter_l_accord_d_abonne(&mut coffre, false);
    service.terminer(&app, &coffre);
    match resultat {
        Ok(()) => {
            crate::carnet::consigner(service.dossier(), "certificat", "certificat obtenu");
            tache.finir(Ok("certificat obtenu".to_owned()));
            Ok(service.apercu())
        }
        Err(message) => {
            crate::carnet::consigner(
                service.dossier(),
                "certificat",
                &format!("non obtenu : {message}"),
            );
            tache.finir(Err(message.clone()));
            Err(message)
        }
    }
}

/// Le temps laissé au service pour s'arrêter à la fermeture de l'appli.
const DELAI_D_ARRET: Duration = Duration::from_secs(10);

/// À la fermeture de l'appli : le relais, puis Vaultwarden. Si une opération tient le service trop longtemps, on
/// n'attend pas : le job de l'exe arrête Vaultwarden avec elle.
pub fn arreter_a_la_sortie(app: &AppHandle) {
    let Some(service) = app.try_state::<ServiceCoffre>() else {
        return;
    };
    tauri::async_runtime::block_on(async {
        let _ = tokio::time::timeout(DELAI_D_ARRET, async {
            service.coffre.lock().await.arreter().await;
        })
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coffre::reel::heritage::reprise_a_faire;
    use crate::coffre::{Attente, EtatMoteur, EtatRelais};

    fn etat() -> EtatCoffre {
        EtatCoffre {
            attente: Some(Attente::Reprise),
            moteur: EtatMoteur::Arrete,
            relais: EtatRelais::Arrete,
            certificat: None,
            prochaine_tentative: None,
            certificat_message: None,
        }
    }

    #[test]
    fn l_etat_pour_l_interface_met_l_operation_a_cote_de_l_etat() {
        let json = serde_json::to_value(EtatPourLInterface {
            etat: etat(),
            operation: Some("Démarrage du coffre".to_owned()),
        })
        .unwrap();
        // L'état du coffre n'est pas imbriqué : les champs sont au même niveau que l'opération.
        assert_eq!(json["moteur"], serde_json::json!({ "etat": "arrete" }));
        assert_eq!(json["attente"], serde_json::json!({ "quoi": "reprise" }));
        assert_eq!(json["operation"], "Démarrage du coffre");
        let au_repos = serde_json::to_value(EtatPourLInterface {
            etat: etat(),
            operation: None,
        })
        .unwrap();
        assert_eq!(au_repos["operation"], serde_json::Value::Null);
    }

    #[test]
    fn une_attente_n_est_pas_une_erreur_a_montrer() {
        assert!(est_une_attente(&ErreurCoffre::AncienneVersion(
            "0.8.1".to_owned()
        )));
        assert!(est_une_attente(&ErreurCoffre::RepriseAFaire));
        assert!(!est_une_attente(&ErreurCoffre::Moteur("port pris".to_owned())));
    }

    #[test]
    fn le_nom_de_l_evenement_est_celui_que_l_interface_ecoutera() {
        assert_eq!(EVENEMENT, "coffre-etat");
    }

    #[test]
    fn la_reprise_est_a_faire_se_lit_dans_le_dossier() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        assert!(!reprise_a_faire(&dossier));
        std::fs::write(dossier.racine().join("config.json"), "{}").unwrap();
        assert!(reprise_a_faire(&dossier));
    }

    #[test]
    fn le_service_lit_le_domaine_des_reglages_et_le_rogne() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        let service = ServiceCoffre::new(dossier.clone());
        assert_eq!(service.domaine(), "", "pas réglé");
        let mut reglages = Reglages::default();
        let parametres = Parametres {
            domaine: "  vault.exemple.fr ".to_owned(),
            ..Parametres::default()
        };
        reglages.regler_l_appli(&parametres).unwrap();
        reglages.enregistrer(&dossier).unwrap();
        assert_eq!(service.domaine(), "vault.exemple.fr");
    }

    #[test]
    fn l_apercu_d_un_service_neuf_est_arrete_et_sans_operation() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        let apercu = ServiceCoffre::new(dossier).apercu();
        assert_eq!(apercu.etat.moteur, EtatMoteur::Arrete);
        assert_eq!(apercu.etat.relais, EtatRelais::Arrete);
        assert_eq!(apercu.operation, None);
    }
}
