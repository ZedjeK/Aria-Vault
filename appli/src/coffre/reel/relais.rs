//! Le relais HTTPS réel : `relais::Relais` sur le 443, devant Vaultwarden.

use crate::certificat::Certificat;
use crate::coffre::Relais as PorteRelais;
use crate::relais::{Configuration, Relais};

/// Le relais, démarré ou non.
pub struct RelaisReel {
    port_du_moteur: u16,
    relais: Option<Relais>,
}

impl RelaisReel {
    pub const fn new(port_du_moteur: u16) -> Self {
        Self {
            port_du_moteur,
            relais: None,
        }
    }
}

impl PorteRelais for RelaisReel {
    async fn demarrer(&mut self, certificat: &Certificat) -> Result<(), String> {
        // Déjà en marche : on ne l'ouvre pas deux fois (le port serait pris par soi-même).
        if self.est_actif() {
            return Ok(());
        }
        let relais = Relais::demarrer(Configuration::pour_le_coffre(self.port_du_moteur), certificat)
            .await
            .map_err(|e| e.to_string())?;
        self.relais = Some(relais);
        Ok(())
    }

    fn remplacer(&mut self, certificat: &Certificat) -> Result<(), String> {
        self.relais
            .as_ref()
            .ok_or_else(|| "le relais ne tourne pas".to_owned())?
            .remplacer_le_certificat(certificat)
            .map_err(|e| e.to_string())
    }

    async fn arreter(&mut self) {
        if let Some(relais) = self.relais.take() {
            relais.arreter().await;
        }
    }

    fn est_actif(&self) -> bool {
        self.relais.as_ref().is_some_and(Relais::est_actif)
    }
}
