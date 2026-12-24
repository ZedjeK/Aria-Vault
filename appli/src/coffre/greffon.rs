//! Le greffon qui accroche le service du coffre à l'appli : son état, son démarrage, sa surveillance, son arrêt.
//!
//! Un greffon Tauri plutôt que `Builder::setup` : le socle pose le sien, et un second `setup` remplacerait le
//! premier. Les greffons, eux, s'ajoutent.
//!
//! **Au lancement**, le greffon essaie de démarrer le coffre, sauf :
//! - avec `--sans-coffre` (développement de l'interface, essais : rien ne démarre, rien n'est copié, rien ne s'ouvre) ;
//! - pendant la **proposition d'installation** : l'exe installé sera relancé juste après, et deux instances se
//!   disputeraient le port. La règle est celle du socle (`installation::lancement`).
//!
//! Une ancienne version à fermer ou des données à reprendre ne sont pas des échecs : le démarrage s'arrête, l'état le
//! dit, et l'interface demande l'accord de l'utilisateur. **Rien n'est fermé ni copié sans lui.**
//!
//! **Ensuite**, toutes les 30 secondes, le greffon surveille : Vaultwarden tourne-t-il encore, le relais aussi, le
//! certificat est-il à renouveler (voir `Coffre::surveiller`) ; ce que le service dit est écrit au journal.

use std::time::Duration;

use aria_coeur::fenetre::Etat;
use aria_coeur::installation::{self, Lancement};
use aria_coeur::{Dossier, demarrage, identite};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, RunEvent, Wry};

use super::commandes::{ServiceCoffre, arreter_a_la_sortie, tache_de_demarrage, vaultwarden_change};
use super::ip::{ServiceIp, boucle as boucle_ip};
use super::sauvegardes::{boucle_quotidienne, reparer_au_lancement};
use super::{ErreurCoffre, EtatMoteur};

/// L'argument qui empêche le démarrage du coffre au lancement.
pub const ARGUMENT_SANS_COFFRE: &str = "--sans-coffre";

/// Le rythme de la surveillance.
const PAS_DE_SURVEILLANCE: Duration = Duration::from_secs(30);

/// L'appli est lancée pour proposer son installation : l'exe installé sera relancé juste après, le coffre ne doit pas
/// démarrer ici. Même règle que le socle.
fn proposition_d_installation(dossier: &Dossier, arguments: &[String]) -> bool {
    let silencieux = identite::en_fond() && demarrage::est_silencieux(arguments);
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let temporaire = std::env::temp_dir();
    matches!(
        installation::lancement(&exe, dossier, Some(&temporaire)),
        Lancement::AInstaller
    ) && !silencieux
}

/// Faut-il démarrer le coffre au lancement ?
fn doit_demarrer(sans_coffre: bool, proposition: bool) -> bool {
    !sans_coffre && !proposition
}

/// Le greffon du coffre. `arguments` : ceux de la ligne de commande, sans le nom de l'exe.
pub fn greffon(arguments: Vec<String>) -> TauriPlugin<Wry> {
    Builder::<Wry, ()>::new("coffre")
        .setup(move |app, _| {
            let dossier = app.state::<Etat>().dossier.clone();
            let demarrer = doit_demarrer(
                arguments.iter().any(|a| a == ARGUMENT_SANS_COFFRE),
                proposition_d_installation(&dossier, &arguments),
            );
            if demarrer {
                // Un remplacement du coffre interrompu (coupure, plantage) se termine ou s'annule avant tout le reste.
                reparer_au_lancement(&dossier);
            }
            app.manage(ServiceCoffre::new(dossier));
            app.manage(ServiceIp::new());
            if demarrer {
                let pour_la_boucle = app.clone();
                tauri::async_runtime::spawn(async move { boucle(pour_la_boucle).await });
                let pour_la_sauvegarde = app.clone();
                tauri::async_runtime::spawn(async move { boucle_quotidienne(pour_la_sauvegarde).await });
                let pour_l_ip = app.clone();
                tauri::async_runtime::spawn(async move { boucle_ip(pour_l_ip).await });
            }
            Ok(())
        })
        .on_event(|app, evenement| {
            if let RunEvent::Exit = evenement {
                arreter_a_la_sortie(app);
            }
        })
        .build()
}

/// Démarre le coffre, puis le surveille tant que l'appli tourne.
async fn boucle(app: AppHandle) {
    let service = app.state::<ServiceCoffre>();
    // L'icône et son menu disent l'état de départ, même quand rien ne démarre.
    service.diffuser(&app);
    demarrer_au_lancement(&app, &service).await;
    loop {
        tokio::time::sleep(PAS_DE_SURVEILLANCE).await;
        let domaine = service.domaine();
        // Sans domaine, il n'y a rien à surveiller ; avec un coffre arrêté, rien non plus.
        if domaine.is_empty() {
            continue;
        }
        let mut coffre = service.coffre.lock().await;
        if !matches!(coffre.etat().moteur, EtatMoteur::Actif { .. }) {
            continue;
        }
        let avant = coffre.etat().clone();
        for ligne in coffre.surveiller(&domaine).await {
            crate::carnet::consigner(service.dossier(), "coffre", &ligne);
        }
        // Seulement si quelque chose a changé : l'interface n'a pas à être réveillée toutes les 30 secondes.
        if *coffre.etat() != avant {
            service.terminer(&app, &coffre);
        }
    }
}

/// Le démarrage du lancement : sans domaine réglé, rien ; une attente (ancienne version, reprise) n'est pas un échec.
async fn demarrer_au_lancement(app: &AppHandle, service: &ServiceCoffre) {
    let domaine = service.domaine();
    if domaine.is_empty() {
        crate::carnet::consigner(
            service.dossier(),
            "coffre",
            "pas démarré : le domaine n'est pas réglé",
        );
        return;
    }
    let mut coffre = service.coffre.lock().await;
    service.commencer(app, "Démarrage du coffre");
    // La première ouverture d'un Vaultwarden neuf copie le coffre, puis transforme sa base : l'écran « en cours » le
    // montre. Un démarrage ordinaire n'ouvre aucune tâche.
    let tache = vaultwarden_change(service.dossier()).then(|| tache_de_demarrage(app, true));
    let issue = match coffre.demarrer(&domaine).await {
        Ok(()) => {
            crate::carnet::consigner(service.dossier(), "coffre", "démarré au lancement");
            Ok("coffre démarré".to_owned())
        }
        Err(erreur) => {
            crate::carnet::consigner(service.dossier(), "coffre", &format!("pas démarré : {erreur}"));
            match erreur {
                ErreurCoffre::AncienneVersion(_) | ErreurCoffre::RepriseAFaire => Ok(erreur.to_string()),
                _ => Err(erreur.to_string()),
            }
        }
    };
    service.terminer(app, &coffre);
    if let Some(tache) = tache {
        tache.finir(issue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_coffre_ne_demarre_ni_sans_coffre_ni_pendant_la_proposition_d_installation() {
        assert!(doit_demarrer(false, false));
        assert!(!doit_demarrer(true, false), "--sans-coffre");
        assert!(!doit_demarrer(false, true), "proposition d'installation");
        assert!(!doit_demarrer(true, true));
    }

    #[test]
    fn l_argument_est_celui_que_la_documentation_donne() {
        assert_eq!(ARGUMENT_SANS_COFFRE, "--sans-coffre");
    }

    #[test]
    fn la_surveillance_se_fait_toutes_les_trente_secondes() {
        assert_eq!(PAS_DE_SURVEILLANCE, Duration::from_secs(30));
    }
}
