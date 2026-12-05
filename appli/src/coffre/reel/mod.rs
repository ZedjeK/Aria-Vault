//! Les pièces réelles du service du coffre : ce que `Coffre` pilote en production, sous Windows.
//!
//! - `heritage` : une ancienne version encore lancée, des données à reprendre (détecter, sans rien faire) ;
//! - `moteur` : Vaultwarden ;
//! - `certificats` : le fournisseur DNS, Let's Encrypt, le rangement des certificats ;
//! - `relais` : le relais HTTPS sur le 443 ;
//! - `options` : les options de Vaultwarden, tirées des réglages et des secrets.

pub mod certificats;
pub mod heritage;
mod moteur;
pub mod options;
mod relais;

use std::time::{SystemTime, UNIX_EPOCH};

use aria_coeur::Dossier;
use aria_coeur::secrets::Dpapi;

use super::Coffre;
use certificats::CertificatsReels;
use heritage::HeritageReel;
use moteur::MoteurReel;
use options::PORT_DU_MOTEUR;
use relais::RelaisReel;

/// Le service du coffre, avec les vraies pièces.
pub type CoffreReel = Coffre<HeritageReel, MoteurReel, CertificatsReels<Dpapi>, RelaisReel>;

/// Les secondes depuis 1970 : l'heure du service.
fn maintenant() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

/// Le service du coffre pour ce dossier de données ; `version` est celle de l'appli (seule une version plus ancienne
/// est une « ancienne version »).
pub fn coffre_reel(dossier: Dossier, version: &str) -> CoffreReel {
    Coffre::new(
        HeritageReel::new(dossier.clone(), version),
        MoteurReel::new(dossier.clone()),
        CertificatsReels::new(dossier, Dpapi),
        RelaisReel::new(PORT_DU_MOTEUR),
        Box::new(maintenant),
    )
}

/// Les certificats du service, pour poser l'accord d'abonné avant d'en demander un.
pub fn accepter_l_accord_d_abonne(coffre: &mut CoffreReel, accepte: bool) {
    coffre.certificats_mut().cgu_acceptees = accepte;
}
