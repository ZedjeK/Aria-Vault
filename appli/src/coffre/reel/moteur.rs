//! Vaultwarden réel : `moteur::service::Service`, démarré dans le dossier de données de l'appli.
//!
//! Le moteur est sorti de l'exe et vérifié dans `cache\moteur`, son coffre est `data\`, et ses options viennent des
//! réglages et des secrets (`options`). Démarrer attend que Vaultwarden réponde : c'est du travail qui bloque, donc
//! sur un fil à part.

use std::sync::Arc;
use std::time::Duration;

use aria_coeur::Dossier;
use aria_coeur::journal;
use aria_coeur::secrets::Dpapi;

use super::options::options_du_moteur;
use crate::coffre::{InfoMoteur, Moteur};
use crate::moteur::service::{Demande, Service};
use crate::vaultwarden;

/// Le temps laissé à Vaultwarden pour répondre : la première ouverture d'un gros coffre migre sa base.
const DELAI: Duration = Duration::from_secs(120);

pub struct MoteurReel {
    dossier: Dossier,
    service: Arc<Service>,
}

impl MoteurReel {
    pub fn new(dossier: Dossier) -> Self {
        Self {
            dossier,
            service: Arc::new(Service::new()),
        }
    }
}

impl Moteur for MoteurReel {
    async fn demarrer(&mut self) -> Result<InfoMoteur, String> {
        let dossier = self.dossier.clone();
        let service = Arc::clone(&self.service);
        tokio::task::spawn_blocking(move || {
            let resultat = options_du_moteur(&dossier, &Dpapi)?;
            for avertissement in &resultat.avertissements {
                journal::consigner(&dossier, "moteur", avertissement);
            }
            let archives = vaultwarden::archives().map_err(|e| e.to_string())?;
            let moteur = dossier.cache().join("moteur");
            let donnees = dossier.racine().join("data");
            let demarre = service
                .demarrer(
                    &Demande {
                        moteur: &moteur,
                        donnees: &donnees,
                        options: &resultat.options,
                        archives: &archives,
                        delai: DELAI,
                    },
                    &mut |ligne| journal::consigner(&dossier, "moteur", ligne),
                )
                .map_err(|e| e.to_string())?;
            Ok(InfoMoteur {
                pid: demarre.pid,
                port: resultat.options.port,
            })
        })
        .await
        .map_err(|e| format!("la tâche du moteur s'est interrompue ({e})"))?
    }

    async fn arreter(&mut self) {
        let service = Arc::clone(&self.service);
        // Le moteur s'arrête par `TerminateProcess` : rapide, mais sur un fil à part comme le reste.
        let _ = tokio::task::spawn_blocking(move || service.arreter()).await;
    }

    fn est_actif(&mut self) -> bool {
        self.service.est_actif()
    }
}
