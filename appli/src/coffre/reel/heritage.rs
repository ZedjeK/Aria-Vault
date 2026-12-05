//! Ce qui reste de la 0.8.x : une ancienne version encore lancée, des données à reprendre.
//!
//! Détecter ne ferme rien et ne copie rien : fermer l'ancienne version et reprendre les données sont des gestes
//! que l'utilisateur accepte (commandes `fermer_l_ancienne_version` et `reprendre_les_donnees`).

use std::path::PathBuf;

use aria_coeur::Dossier;
use aria_coeur::reprise;

use crate::coffre::Heritage;
use crate::releve::systeme_windows::SystemeWindows;
use crate::releve::{self, Systeme};

/// Le dossier où la 0.8.x décrit son instance : `%LOCALAPPDATA%\AriaVault`. Rien s'il n'y a pas de
/// `LOCALAPPDATA` (hors Windows, ou environnement vidé).
pub fn dossier_de_l_ancienne() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("AriaVault"))
}

/// Les données de la 0.8.x attendent d'être reprises : un `config.json` à la racine du dossier de données, et la
/// reprise pas encore faite (pas de témoin).
pub fn reprise_a_faire(dossier: &Dossier) -> bool {
    dossier.racine().join("config.json").is_file() && reprise::bilan(dossier).is_none()
}

/// L'héritage tel que le service le voit.
pub struct HeritageReel<S: Systeme = SystemeWindows> {
    dossier: Dossier,
    /// `%LOCALAPPDATA%\AriaVault`, ou rien.
    ancienne: Option<PathBuf>,
    /// La version de cette appli : seule une version plus ancienne est une « ancienne version ».
    version: String,
    systeme: S,
}

impl HeritageReel {
    /// L'héritage réel : le signal de la 0.8.x et le dossier de son instance.
    pub fn new(dossier: Dossier, version: &str) -> Self {
        Self {
            dossier,
            ancienne: dossier_de_l_ancienne(),
            version: version.to_owned(),
            systeme: SystemeWindows::new(releve::SIGNAL_0_8),
        }
    }
}

impl<S: Systeme> HeritageReel<S> {
    /// Pour les tests : un dossier d'instance et un système imités. Jamais le vrai signal de la 0.8.x.
    #[cfg(test)]
    fn avec(dossier: Dossier, ancienne: Option<PathBuf>, version: &str, systeme: S) -> Self {
        Self {
            dossier,
            ancienne,
            version: version.to_owned(),
            systeme,
        }
    }
}

impl<S: Systeme> Heritage for HeritageReel<S> {
    fn ancienne_version_lancee(&mut self) -> Option<String> {
        let base = self.ancienne.as_deref()?;
        releve::detecter(base, &self.version, std::process::id(), &self.systeme).map(|i| i.version)
    }

    fn reprise_a_faire(&self) -> bool {
        reprise_a_faire(&self.dossier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::releve::Instance;
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::time::Duration;

    /// Un système où le PID 4242 est une 0.8.1 vivante (date de création 1 000).
    struct Vivante;

    impl Systeme for Vivante {
        fn creation_de(&self, pid: u32) -> Option<i64> {
            (pid == 4242).then_some(1_000)
        }
        fn nom_exe_de(&self, _pid: u32) -> Option<String> {
            Some("Aria-Vault.exe".to_owned())
        }
        fn demander_fermeture(&self) -> io::Result<()> {
            panic!("détecter ne ferme rien")
        }
        fn attendre(&self, _pid: u32, _delai: Duration) -> bool {
            panic!("détecter n'attend rien")
        }
        fn terminer(&self, _pid: u32, _delai: Duration) -> io::Result<()> {
            panic!("détecter n'arrête rien")
        }
    }

    fn instance_dans(base: &Path, version: &str) {
        let instance = Instance {
            pid: 4242,
            creation: 1_000,
            version: version.to_owned(),
            exe: "Aria-Vault.exe".to_owned(),
        };
        fs::write(
            base.join("instance.json"),
            serde_json::to_string(&instance).unwrap(),
        )
        .unwrap();
    }

    fn dossier_de_donnees() -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        (temp, dossier)
    }

    #[test]
    fn une_ancienne_version_vivante_est_vue_sans_rien_fermer() {
        let (_d, dossier) = dossier_de_donnees();
        let instance = tempfile::tempdir().unwrap();
        instance_dans(instance.path(), "0.8.1");
        let mut heritage = HeritageReel::avec(dossier, Some(instance.path().to_owned()), "0.9.0", Vivante);
        assert_eq!(heritage.ancienne_version_lancee().as_deref(), Some("0.8.1"));
    }

    #[test]
    fn rien_n_est_vu_sans_dossier_d_instance_ou_sans_fichier() {
        let (_d, dossier) = dossier_de_donnees();
        let mut sans_dossier = HeritageReel::avec(dossier.clone(), None, "0.9.0", Vivante);
        assert_eq!(sans_dossier.ancienne_version_lancee(), None);
        let vide = tempfile::tempdir().unwrap();
        let mut sans_fichier = HeritageReel::avec(dossier, Some(vide.path().to_owned()), "0.9.0", Vivante);
        assert_eq!(sans_fichier.ancienne_version_lancee(), None);
    }

    #[test]
    fn une_version_aussi_recente_n_est_pas_une_ancienne_version() {
        let (_d, dossier) = dossier_de_donnees();
        let instance = tempfile::tempdir().unwrap();
        instance_dans(instance.path(), "0.9.0");
        let mut heritage = HeritageReel::avec(dossier, Some(instance.path().to_owned()), "0.9.0", Vivante);
        assert_eq!(heritage.ancienne_version_lancee(), None);
    }

    #[test]
    fn la_reprise_est_a_faire_tant_que_config_json_est_la_sans_temoin() {
        let (_d, dossier) = dossier_de_donnees();
        assert!(!reprise_a_faire(&dossier), "rien à reprendre sans config.json");
        fs::write(dossier.racine().join("config.json"), "{}").unwrap();
        assert!(reprise_a_faire(&dossier));
        // Le témoin écrit par la reprise : elle est faite, même si config.json reste (il n'est jamais modifié).
        fs::write(
            dossier.sauvegardes().join(reprise::TEMOIN),
            r#"{"ancien":"","copie":"","repris":[],"nonRepris":[]}"#,
        )
        .unwrap();
        assert!(!reprise_a_faire(&dossier));
    }

    #[test]
    fn le_service_voit_la_reprise_par_l_heritage() {
        let (_d, dossier) = dossier_de_donnees();
        let heritage = HeritageReel::avec(dossier.clone(), None, "0.9.0", Vivante);
        assert!(!Heritage::reprise_a_faire(&heritage));
        fs::write(dossier.racine().join("config.json"), "{}").unwrap();
        assert!(Heritage::reprise_a_faire(&heritage));
    }
}
