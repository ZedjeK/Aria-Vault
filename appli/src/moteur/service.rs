//! Le service du moteur : démarrer et arrêter Vaultwarden, dans l'ordre qui garde le coffre sûr.
//!
//! Démarrer : le port local est libre → le moteur est sorti de l'exe et vérifié → `/admin` est refermé dans
//! `config.json` → l'environnement est construit → Vaultwarden est lancé, rattaché à l'exe → il répond. À la moindre
//! étape en échec, rien ne tourne : un Vaultwarden qui ne répond pas est arrêté avant de rendre l'erreur.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use super::environnement::{self, Options};
use super::extraction::{self, Archives};
use super::processus::{self, Enfant, Lancement};
use super::{Erreur, admin};

/// Le rythme auquel on regarde si Vaultwarden répond.
const PAS: Duration = Duration::from_millis(500);

/// Ce qu'il faut pour démarrer Vaultwarden.
pub struct Demande<'a> {
    /// Le dossier où le moteur est sorti (`cache\moteur`) ; Vaultwarden y travaille.
    pub moteur: &'a Path,
    /// Le dossier du coffre (`DATA_FOLDER`).
    pub donnees: &'a Path,
    pub options: &'a Options,
    /// Ce que l'exe embarque.
    pub archives: &'a Archives<'a>,
    /// Le temps laissé à Vaultwarden pour répondre.
    pub delai: Duration,
}

/// Ce qui a démarré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demarre {
    pub pid: u32,
    /// Windows a rattaché Vaultwarden à l'exe : s'il ne l'est pas, il survivrait à un plantage de l'exe.
    pub rattache: bool,
}

/// Vaultwarden, démarré ou non.
pub struct Service {
    enfant: Mutex<Option<Enfant>>,
}

impl Service {
    pub const fn new() -> Self {
        Self {
            enfant: Mutex::new(None),
        }
    }

    /// Démarre Vaultwarden et attend qu'il réponde. `rendre_compte` reçoit chaque étape, en une ligne, pour le journal.
    ///
    /// # Errors
    /// Vaultwarden tourne déjà, le port est pris, le moteur ne sort pas ou n'est pas celui qui est attendu, `config.json`
    /// ne peut pas être vérifié, un réglage est refusé, Windows refuse le lancement, ou Vaultwarden s'arrête ou ne
    /// répond pas. Dans tous les cas, rien ne tourne à la fin.
    pub fn demarrer(
        &self,
        demande: &Demande<'_>,
        rendre_compte: &mut dyn FnMut(&str),
    ) -> Result<Demarre, Erreur> {
        let mut enfant = self
            .enfant
            .lock()
            .map_err(|_| Erreur::Lancement("le verrou du moteur est cassé".to_owned()))?;
        if let Some(actuel) = enfant.as_mut() {
            if !actuel.est_arrete() {
                return Err(Erreur::DejaLance);
            }
            // Arrêté tout seul depuis : on repart de zéro.
            *enfant = None;
        }
        let port = demande.options.port;
        processus::port_libre(port)?;
        fs::create_dir_all(demande.donnees)
            .map_err(|e| Erreur::fichier("création de", demande.donnees, e))?;

        let extrait = extraction::extraire(demande.moteur, demande.archives)?;
        let empreinte = extrait.sha256_exe.get(..16).unwrap_or(&extrait.sha256_exe);
        rendre_compte(&format!(
            "vaultwarden.exe sorti et vérifié (SHA-256 {empreinte}…)"
        ));
        match &extrait.version_interface {
            Some(version) => rendre_compte(&format!("Interface web {version} sortie")),
            None => rendre_compte("Interface web sortie"),
        }

        // `data\config.json` est écrit par le panneau /admin et prime sur l'environnement : un jeton d'un coffre
        // importé rouvrirait /admin à travers le HTTPS. Retiré à chaque lancement ; sans quoi, pas de démarrage.
        let retirees = admin::fermer(demande.donnees)?;
        if !retirees.is_empty() {
            rendre_compte(&admin::message(&retirees));
        }
        if demande.donnees.join("config.json").is_file() {
            rendre_compte("Attention : data\\config.json existe, ses réglages priment sur ceux d'Aria");
        }

        let environnement = environnement::construire(
            demande.donnees,
            &extrait.interface,
            demande.options,
            std::env::vars_os(),
        )?;
        let console = demande.donnees.join("vaultwarden-console.log");
        let mut lance = Enfant::lancer(&Lancement {
            exe: &extrait.exe,
            dossier: demande.moteur,
            environnement: &environnement,
            console: &console,
        })?;
        if !lance.rattache() {
            rendre_compte(
                "Attention : Vaultwarden n'a pas pu être rattaché à l'exe, il survivrait à un plantage de l'exe",
            );
        }
        if let Err(erreur) = processus::attendre(&mut lance, port, demande.delai, PAS) {
            lance.arreter();
            return Err(erreur);
        }
        let demarre = Demarre {
            pid: lance.pid(),
            rattache: lance.rattache(),
        };
        rendre_compte(&format!(
            "Vaultwarden prêt sur 127.0.0.1:{port} (PID {})",
            demarre.pid
        ));
        *enfant = Some(lance);
        Ok(demarre)
    }

    /// Arrête Vaultwarden s'il tourne. Rend vrai s'il tournait.
    pub fn arreter(&self) -> bool {
        // Un verrou cassé n'a rien à protéger : on prend ce qu'il garde.
        let mut enfant = self
            .enfant
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match enfant.take() {
            Some(mut actuel) => {
                let tournait = !actuel.est_arrete();
                actuel.arreter();
                tournait
            }
            None => false,
        }
    }

    /// Vrai si Vaultwarden tourne.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "lu par la PR des pages, qui montre l'état du coffre")
    )]
    pub fn est_actif(&self) -> bool {
        let mut enfant = self
            .enfant
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        enfant.as_mut().is_some_and(|actuel| !actuel.est_arrete())
    }
}

impl Default for Service {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    fn options(port: u16) -> Options {
        Options {
            domaine: "vault.exemple.org".to_owned(),
            port,
            inscriptions: false,
            invitations: false,
            push: None,
            smtp: None,
        }
    }

    fn sans_archives() -> Archives<'static> {
        Archives {
            moteur_gz: &[],
            sha256_exe: String::new(),
            interface_tgz: &[],
            sha256_interface: String::new(),
        }
    }

    #[test]
    fn un_service_neuf_ne_tourne_pas() {
        let service = Service::new();
        assert!(!service.est_actif());
        assert!(!service.arreter());
    }

    #[test]
    fn un_port_pris_empeche_le_demarrage_avant_toute_ecriture() {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let dossier = tempfile::tempdir().unwrap();
        let moteur = dossier.path().join("moteur");
        let donnees = dossier.path().join("data");
        let archives = sans_archives();
        let options = options(port);
        let mut compte = Vec::new();
        let resultat = Service::new().demarrer(
            &Demande {
                moteur: &moteur,
                donnees: &donnees,
                options: &options,
                archives: &archives,
                delai: Duration::from_secs(1),
            },
            &mut |ligne| compte.push(ligne.to_owned()),
        );
        assert!(matches!(resultat, Err(Erreur::PortOccupe(p)) if p == port));
        assert!(compte.is_empty());
        assert!(!moteur.exists(), "rien n'est sorti");
        assert!(!donnees.exists(), "aucun dossier de coffre n'est créé");
    }

    #[test]
    fn des_archives_fausses_empechent_le_demarrage_et_rien_ne_tourne() {
        let dossier = tempfile::tempdir().unwrap();
        let moteur = dossier.path().join("moteur");
        let donnees = dossier.path().join("data");
        let archives = sans_archives();
        let options = options(processus::port_au_hasard().unwrap());
        let service = Service::new();
        let resultat = service.demarrer(
            &Demande {
                moteur: &moteur,
                donnees: &donnees,
                options: &options,
                archives: &archives,
                delai: Duration::from_secs(1),
            },
            &mut |_| {},
        );
        assert!(resultat.is_err());
        assert!(!service.est_actif());
        assert!(!moteur.join("vaultwarden.exe").exists());
    }
}
