//! La publication de l'adresse IP de ce PC chez le fournisseur DNS, pour l'interface : l'état, la vérification
//! maintenant, et la boucle qui vérifie toutes les 10 minutes (voir `ipdyn`).
//!
//! Une passe est du travail qui bloque (carte réseau, résolveurs, API du fournisseur) : elle tourne sur un fil à part, et
//! **l'interface ne la fait jamais attendre** : l'état qu'elle lit est un aperçu gardé à part, mis à jour à la fin de
//! chaque passe. Le réglage (« Publier l'IP de ce PC ») est `ip_auto`, activé d'office comme dans la 0.8.x.

use std::sync::Mutex;
use std::time::Duration;

use aria_coeur::fenetre::Etat as EtatDeLApplication;
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::reel::certificats::dns_de_l_utilisateur;
use crate::dns;
use crate::ipdyn::{Etat, INTERVALLE, Reseau, ReseauReel, Veilleur};
use crate::parametres::Parametres;

/// Le premier passage après le lancement : le temps que le réseau soit prêt.
const PREMIER_PASSAGE: Duration = Duration::from_secs(5);

/// Le veilleur et son aperçu, que les commandes et la boucle partagent.
pub struct ServiceIp {
    veilleur: Mutex<Veilleur<ReseauReel>>,
    /// L'état à la fin de la dernière passe : ce que l'interface lit, sans attendre une passe en cours.
    apercu: Mutex<Etat>,
}

impl ServiceIp {
    pub fn new() -> Self {
        Self {
            veilleur: Mutex::new(Veilleur::new(ReseauReel)),
            apercu: Mutex::new(Etat::default()),
        }
    }

    fn apercu(&self) -> Etat {
        self.apercu
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Default for ServiceIp {
    fn default() -> Self {
        Self::new()
    }
}

/// Ce que l'interface voit de l'IP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VueDeLIp {
    #[serde(flatten)]
    pub etat: Etat,
    /// Le domaine et les identifiants DNS sont réglés : une adresse peut être lue et publiée.
    pub configure: bool,
    /// Le domaine tel que les réglages le disent ; vide s'il n'est pas réglé.
    pub domaine: String,
}

/// Une passe : relève la carte, lit l'adresse publiée, publie si besoin. Bloque : à lancer sur un fil à part.
///
/// Rend le message d'une mise à jour faite, s'il y en a une.
///
/// # Errors
/// La lecture, la carte réseau ou la mise à jour a échoué.
pub fn passe(
    dossier: &Dossier,
    protection: &impl Protection,
    service: &ServiceIp,
) -> Result<Option<String>, String> {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let coffre = Coffre::du_dossier(dossier, protection);
    let domaine = parametres.domaine.trim().to_owned();
    // Pas de domaine, ou des identifiants qui manquent : seule la carte réseau est relevée.
    let client = if domaine.is_empty() {
        None
    } else {
        dns_de_l_utilisateur(&parametres, &coffre)
            .ok()
            .and_then(|(fournisseur, client)| {
                dns::normaliser_domaine(fournisseur, &domaine)
                    .ok()
                    .map(|_| client)
            })
    };
    let mut veilleur = service
        .veilleur
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let resultat = veilleur.verifier(client.as_deref(), &domaine, parametres.ip_auto);
    *service
        .apercu
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = veilleur.etat().clone();
    resultat
}

/// La vue de l'interface : l'aperçu, avec la carte réseau relevée à l'instant (rapide : rien n'est envoyé).
fn vue(dossier: &Dossier, mut etat: Etat) -> VueDeLIp {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    etat.actif = parametres.ip_auto;
    if let Ok(locale) = ReseauReel.locale() {
        etat.locale = Some(locale);
    }
    let domaine = parametres.domaine.trim().to_owned();
    let configure = !domaine.is_empty()
        && dns_de_l_utilisateur(&parametres, &Coffre::du_dossier(dossier, &Dpapi)).is_ok();
    VueDeLIp {
        etat,
        configure,
        domaine,
    }
}

/// Ce que l'interface affiche de l'adresse IP : celle de ce PC, celle du domaine, et où on en est.
#[tauri::command]
pub async fn lire_l_ip(
    etat: State<'_, EtatDeLApplication>,
    service: State<'_, ServiceIp>,
) -> Result<VueDeLIp, String> {
    let dossier = etat.dossier.clone();
    let apercu = service.apercu();
    // La carte se relève sur un fil à part : une route qui tarde ne doit pas figer la fenêtre.
    tokio::task::spawn_blocking(move || vue(&dossier, apercu))
        .await
        .map_err(|e| format!("la lecture s'est interrompue ({e})"))
}

/// Ce que dit une vérification demandée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultatDeLaVerification {
    pub vue: VueDeLIp,
    /// L'adresse a été publiée ou mise à jour : ce que le journal dit.
    pub message: Option<String>,
}

/// Vérifie l'adresse maintenant (lecture, et publication si elle est activée et nécessaire).
///
/// # Errors
/// Le message de ce qui a échoué : carte réseau, lecture de l'adresse publiée, mise à jour chez le fournisseur.
#[tauri::command]
pub async fn verifier_l_ip_maintenant(app: AppHandle) -> Result<ResultatDeLaVerification, String> {
    let Some(dossier) = app.try_state::<EtatDeLApplication>().map(|e| e.dossier.clone()) else {
        return Err("l'application n'est pas prête".to_owned());
    };
    let pour_la_passe = (app.clone(), dossier.clone());
    let resultat = tokio::task::spawn_blocking(move || {
        let service = pour_la_passe.0.state::<ServiceIp>();
        passe(&pour_la_passe.1, &Dpapi, &service)
    })
    .await
    .map_err(|e| format!("la vérification s'est interrompue ({e})"))?;
    match &resultat {
        Ok(Some(message)) => crate::carnet::consigner(&dossier, "ip", message),
        Ok(None) => {}
        Err(erreur) => crate::carnet::consigner(&dossier, "ip", &format!("IP publiée : {erreur}")),
    }
    let apercu = app.state::<ServiceIp>().apercu();
    let pour_la_vue = dossier.clone();
    let vue = tokio::task::spawn_blocking(move || vue(&pour_la_vue, apercu))
        .await
        .map_err(|e| format!("la lecture s'est interrompue ({e})"))?;
    resultat.map(|message| ResultatDeLaVerification { vue, message })
}

/// La boucle : une passe cinq secondes après le lancement, puis toutes les 10 minutes. Une même erreur n'est notée qu'une
/// fois au journal, pas toutes les 10 minutes.
pub async fn boucle(app: AppHandle) {
    tokio::time::sleep(PREMIER_PASSAGE).await;
    let mut derniere_erreur = String::new();
    loop {
        let Some(dossier) = app.try_state::<EtatDeLApplication>().map(|e| e.dossier.clone()) else {
            return;
        };
        let pour_la_passe = app.clone();
        let resultat = tokio::task::spawn_blocking(move || {
            let service = pour_la_passe.state::<ServiceIp>();
            passe(&dossier, &Dpapi, &service)
        })
        .await;
        if let Some(dossier) = app.try_state::<EtatDeLApplication>().map(|e| e.dossier.clone()) {
            match resultat {
                Ok(Ok(Some(message))) => {
                    crate::carnet::consigner(&dossier, "ip", &message);
                    derniere_erreur.clear();
                }
                Ok(Ok(None)) => derniere_erreur.clear(),
                Ok(Err(erreur)) if erreur != derniere_erreur => {
                    crate::carnet::consigner(&dossier, "ip", &format!("IP publiée : {erreur}"));
                    derniere_erreur = erreur;
                }
                // La même erreur que la fois d'avant, ou un fil de passe interrompu : rien de plus à dire.
                Ok(Err(_)) | Err(_) => {}
            }
        }
        tokio::time::sleep(INTERVALLE).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coffre::reglages::{SaisieDuDomaine, ranger_le_domaine};

    fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        (temp, dossier)
    }

    #[test]
    fn la_publication_est_activee_d_office_comme_dans_la_0_8() {
        let (_temp, dossier) = dossier_jetable();
        let v = vue(&dossier, Etat::default());
        assert!(v.etat.actif);
        assert!(!v.configure);
        assert_eq!(v.domaine, "");
    }

    #[test]
    fn sans_domaine_ou_sans_identifiants_rien_n_est_configure_et_aucune_adresse_n_est_publiee() {
        let (_temp, dossier) = dossier_jetable();
        let service = ServiceIp::new();
        // Pas de domaine : seule la carte est relevée (réseau permettant), rien n'est lu ni publié.
        assert_eq!(passe(&dossier, &Dpapi, &service), Ok(None));
        let apercu = service.apercu();
        assert_eq!(
            (apercu.publiee, apercu.verifie, apercu.modifie),
            (None, None, None)
        );
        // Un domaine, mais pas d'identifiants DNS : même chose.
        ranger_le_domaine(
            &dossier,
            &SaisieDuDomaine {
                domaine: "exemple.duckdns.org".to_owned(),
                fournisseur: "duckdns".to_owned(),
                email: String::new(),
                certificat_de_test: false,
            },
        )
        .unwrap();
        assert_eq!(passe(&dossier, &Dpapi, &service), Ok(None));
        let v = vue(&dossier, service.apercu());
        assert!(!v.configure, "le domaine seul ne suffit pas");
        assert_eq!(v.domaine, "exemple.duckdns.org");
        assert_eq!(service.apercu().publiee, None);
    }

    #[test]
    fn la_vue_se_serialise_a_plat_comme_l_interface_la_lit() {
        let (_temp, dossier) = dossier_jetable();
        let json = serde_json::to_value(vue(&dossier, Etat::default())).unwrap();
        for cle in [
            "actif",
            "locale",
            "publiee",
            "verifie",
            "modifie",
            "erreur",
            "avertissement",
            "configure",
            "domaine",
        ] {
            assert!(json.get(cle).is_some(), "{cle} manque : {json}");
        }
    }
}
