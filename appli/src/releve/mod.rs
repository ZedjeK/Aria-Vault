//! La relève : la version sur le socle prend la place d'une 0.8.x encore lancée, sans passer par « Quitter ».
//!
//! La 0.8.x décrit qui elle est dans `%LOCALAPPDATA%\AriaVault\instance.json` (PID, date de création du processus,
//! version, exe) et écoute l'événement nommé `Local\AriaVault-fermeture`. Une version plus récente qui démarre
//! déclenche l'événement et attend que l'ancienne s'arrête proprement (Vaultwarden arrêté, sauvegarde finie). Si elle
//! ne répond pas dans le délai, elle est arrêtée de force ; Vaultwarden, rattaché à elle par un job « kill on
//! close », s'arrête avec elle.
//!
//! Cela doit précéder la reprise des données et le démarrage du moteur : l'ancienne version tient le port, et son
//! Vaultwarden tient la base.
//!
//! Garde-fous, parce qu'un PID se réutilise et qu'`instance.json` est un fichier : le processus n'est touché que si
//! sa date de création est celle qui est notée **et** si son exe s'appelle `Aria-Vault*.exe`. Une version identique
//! ou plus ancienne que la nôtre n'est jamais touchée.
//!
//! Les versions 0.3 (« Aria Vaultwarden »), qui ne connaissaient pas ce signal, ne sont plus relevées : elles datent
//! d'avant la reprise des données de la 0.8.x.
//!
//! Le nom du signal est un paramètre de la couche Windows, jamais une constante qu'un test pourrait ouvrir : celui de
//! la 0.8.x est écouté par l'appli de l'utilisateur, et le déclencher par erreur la fermerait.

#[cfg(windows)]
pub mod systeme_windows;

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// L'événement que la 0.8.x écoute.
pub const SIGNAL_0_8: &str = r"Local\AriaVault-fermeture";

/// Le fichier par lequel la 0.8.x se décrit, dans `%LOCALAPPDATA%\AriaVault`.
const FICHIER: &str = "instance.json";

/// Plus gros que cela, ce n'est pas un `instance.json` : on n'y touche pas.
const TAILLE_MAX: u64 = 64 << 10;

/// L'instance de la 0.8.x en cours d'exécution, telle qu'elle s'est décrite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub pid: u32,
    /// La date de création du processus, en nanosecondes depuis 1970 : elle protège de la réutilisation du PID.
    pub creation: i64,
    pub version: String,
    pub exe: String,
}

/// Ce que la relève demande au système.
pub trait Systeme {
    /// La date de création du processus, comme `Instance::creation` ; rien si le processus n'existe plus.
    fn creation_de(&self, pid: u32) -> Option<i64>;
    /// Le nom de fichier de l'exe du processus ; rien s'il n'a pas pu être lu.
    fn nom_exe_de(&self, pid: u32) -> Option<String>;
    /// Déclenche le signal de fermeture que l'ancienne version écoute.
    ///
    /// # Errors
    /// L'ancienne version n'écoute pas (bloquée, ou trop ancienne).
    fn demander_fermeture(&self) -> io::Result<()>;
    /// Vrai si le processus s'est arrêté dans le délai (ou n'existait déjà plus).
    fn attendre(&self, pid: u32, delai: Duration) -> bool;
    /// Arrête le processus et attend sa fin.
    ///
    /// # Errors
    /// Windows refuse, ou le processus ne s'arrête pas dans le délai.
    fn terminer(&self, pid: u32, delai: Duration) -> io::Result<()>;
}

/// Les temps laissés à l'ancienne version.
#[derive(Debug, Clone, Copy)]
pub struct Delais {
    /// Pour s'arrêter proprement : Vaultwarden peut mettre quelques secondes à s'arrêter.
    pub propre: Duration,
    /// Pour disparaître après l'arrêt forcé.
    pub force: Duration,
}

impl Default for Delais {
    fn default() -> Self {
        Self {
            propre: Duration::from_secs(20),
            force: Duration::from_secs(5),
        }
    }
}

/// Ce que la relève a fait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Releve {
    /// Aucune ancienne version à relever : rien n'était lancé, ou `instance.json` est périmé, ou la version lancée
    /// n'est pas plus ancienne que la nôtre.
    Rien,
    /// L'ancienne version s'est fermée d'elle-même, sur le signal.
    FermeeProprement { version: String },
    /// L'ancienne version ne répondait pas : elle a été arrêtée.
    Arretee { version: String },
    /// L'ancienne version est encore là, ou n'est pas ce qu'`instance.json` dit : rien ne doit démarrer.
    Impossible {
        version: String,
        pid: u32,
        raison: String,
    },
}

impl Releve {
    /// Vrai si la place est libre : le moteur peut démarrer, les données peuvent être reprises.
    pub const fn libre(&self) -> bool {
        !matches!(self, Self::Impossible { .. })
    }

    /// La ligne du journal ; rien si rien n'a été fait. `courante` est la version qui prend le relais.
    pub fn message(&self, courante: &str) -> Option<String> {
        match self {
            Self::Rien => None,
            Self::FermeeProprement { version } => Some(format!(
                "Version {version} fermée proprement : la {courante} prend le relais"
            )),
            Self::Arretee { version } => Some(format!(
                "Version {version} ne répondait pas : arrêtée pour laisser la place à la {courante}"
            )),
            Self::Impossible { version, pid, raison } => Some(format!(
                "Version {version} (PID {pid}) impossible à fermer : {raison}"
            )),
        }
    }
}

/// Lit `instance.json` dans `base`. Rien s'il manque, s'il est trop gros, illisible ou sans PID : une relève qui ne
/// sait pas qui est là ne touche à personne.
fn lire(base: &Path) -> Option<Instance> {
    let chemin = base.join(FICHIER);
    if fs::metadata(&chemin).ok()?.len() > TAILLE_MAX {
        return None;
    }
    let instance: Instance = serde_json::from_str(&fs::read_to_string(chemin).ok()?).ok()?;
    (instance.pid != 0).then_some(instance)
}

/// Lit une version `1.2.3` (ou `v1.2.3`).
fn lire_version(texte: &str) -> Option<[u64; 3]> {
    let texte = texte.trim();
    let mut parties = texte.strip_prefix('v').unwrap_or(texte).split('.');
    let version = [
        parties.next()?.parse().ok()?,
        parties.next()?.parse().ok()?,
        parties.next()?.parse().ok()?,
    ];
    parties.next().is_none().then_some(version)
}

/// `a` est strictement plus récente que `b`. Une version qui n'est pas numérotée (`dev`) n'est jamais plus récente,
/// et toute version numérotée l'emporte sur elle.
pub fn plus_recente(a: &str, b: &str) -> bool {
    match (lire_version(a), lire_version(b)) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(a), Some(b)) => a > b,
    }
}

/// Le nom d'un exe d'Aria Vault : `Aria-Vault.exe`, ou une version nommée `Aria-Vault-0.8.1.exe`. Les noms d'un
/// autre programme ne passent pas.
fn est_un_exe_d_aria_vault(nom: &str) -> bool {
    let bas = nom.to_ascii_lowercase();
    bas.starts_with("aria-vault") && bas.ends_with(".exe")
}

/// L'ancienne version encore lancée, **sans rien fermer** : celle que `base\instance.json` décrit, si elle est plus
/// ancienne que `version`, n'est pas ce processus (`pid_courant`) et tourne toujours.
///
/// Un PID peut avoir été repris par un autre processus depuis : la date de création le dirait, et un
/// `instance.json` périmé (plantage, redémarrage du PC) ne décrit alors plus personne.
pub fn detecter(base: &Path, version: &str, pid_courant: u32, systeme: &impl Systeme) -> Option<Instance> {
    let instance = lire(base)?;
    if instance.pid == pid_courant || !plus_recente(version, &instance.version) {
        return None;
    }
    (systeme.creation_de(instance.pid) == Some(instance.creation)).then_some(instance)
}

/// Relève une ancienne version encore lancée, si `base\instance.json` en décrit une plus ancienne que `version`.
/// `pid_courant` est celui de ce processus : on ne se relève jamais soi-même.
pub fn relever(
    base: &Path,
    version: &str,
    pid_courant: u32,
    systeme: &impl Systeme,
    delais: Delais,
) -> Releve {
    let Some(instance) = detecter(base, version, pid_courant, systeme) else {
        return Releve::Rien;
    };
    let impossible = |raison: String| Releve::Impossible {
        version: instance.version.clone(),
        pid: instance.pid,
        raison,
    };
    // Même date de création : on ne tue que ce qui est bien Aria Vault, quoi que dise le fichier.
    match systeme.nom_exe_de(instance.pid) {
        Some(nom) if est_un_exe_d_aria_vault(&nom) => {}
        Some(_) => return impossible("ce processus n'est pas Aria Vault : il n'est pas touché".to_owned()),
        None => return impossible("l'exe de ce processus ne se lit pas : il n'est pas touché".to_owned()),
    }
    if systeme.demander_fermeture().is_ok() && systeme.attendre(instance.pid, delais.propre) {
        return Releve::FermeeProprement {
            version: instance.version,
        };
    }
    match systeme.terminer(instance.pid, delais.force) {
        Ok(()) => Releve::Arretee {
            version: instance.version,
        },
        Err(e) => impossible(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Un système imité : ce qu'il répond, et ce qu'on lui a demandé.
    struct Faux {
        creation: Option<i64>,
        nom_exe: Option<&'static str>,
        signal_ok: bool,
        se_ferme_seul: bool,
        terminer_ok: bool,
        appels: RefCell<Vec<&'static str>>,
    }

    impl Faux {
        /// Une 0.8.1 qui tourne, qui écoute le signal et se ferme proprement.
        fn docile() -> Self {
            Self {
                creation: Some(1_000),
                nom_exe: Some("Aria-Vault.exe"),
                signal_ok: true,
                se_ferme_seul: true,
                terminer_ok: true,
                appels: RefCell::new(Vec::new()),
            }
        }

        fn appels(&self) -> Vec<&'static str> {
            self.appels.borrow().clone()
        }
    }

    impl Systeme for Faux {
        fn creation_de(&self, _pid: u32) -> Option<i64> {
            self.appels.borrow_mut().push("creation");
            self.creation
        }
        fn nom_exe_de(&self, _pid: u32) -> Option<String> {
            self.appels.borrow_mut().push("nom");
            self.nom_exe.map(str::to_owned)
        }
        fn demander_fermeture(&self) -> io::Result<()> {
            self.appels.borrow_mut().push("signal");
            if self.signal_ok {
                Ok(())
            } else {
                Err(io::Error::other("personne n'écoute"))
            }
        }
        fn attendre(&self, _pid: u32, _delai: Duration) -> bool {
            self.appels.borrow_mut().push("attendre");
            self.se_ferme_seul
        }
        fn terminer(&self, _pid: u32, _delai: Duration) -> io::Result<()> {
            self.appels.borrow_mut().push("terminer");
            if self.terminer_ok {
                Ok(())
            } else {
                Err(io::Error::other("accès refusé"))
            }
        }
    }

    fn base_avec(instance: &Instance) -> tempfile::TempDir {
        let dossier = tempfile::tempdir().unwrap();
        fs::write(
            dossier.path().join(FICHIER),
            serde_json::to_string_pretty(instance).unwrap(),
        )
        .unwrap();
        dossier
    }

    fn ancienne() -> Instance {
        Instance {
            pid: 4242,
            creation: 1_000,
            version: "0.8.1".to_owned(),
            exe: r"C:\Aria\Aria-Vault.exe".to_owned(),
        }
    }

    fn relever_avec(base: &Path, systeme: &Faux) -> Releve {
        relever(base, "0.9.0", 77, systeme, Delais::default())
    }

    #[test]
    fn une_ancienne_version_docile_se_ferme_proprement() {
        let base = base_avec(&ancienne());
        let faux = Faux::docile();
        let resultat = relever_avec(base.path(), &faux);
        assert_eq!(
            resultat,
            Releve::FermeeProprement {
                version: "0.8.1".to_owned()
            }
        );
        assert_eq!(faux.appels(), ["creation", "nom", "signal", "attendre"]);
        assert!(resultat.libre());
        assert_eq!(
            resultat.message("0.9.0").unwrap(),
            "Version 0.8.1 fermée proprement : la 0.9.0 prend le relais"
        );
    }

    #[test]
    fn une_ancienne_version_qui_ne_repond_pas_est_arretee() {
        let base = base_avec(&ancienne());
        let faux = Faux {
            se_ferme_seul: false,
            ..Faux::docile()
        };
        let resultat = relever_avec(base.path(), &faux);
        assert_eq!(
            resultat,
            Releve::Arretee {
                version: "0.8.1".to_owned()
            }
        );
        assert_eq!(
            faux.appels(),
            ["creation", "nom", "signal", "attendre", "terminer"]
        );
        assert!(resultat.libre());
        assert!(resultat.message("0.9.0").unwrap().contains("ne répondait pas"));
    }

    #[test]
    fn sans_ecouteur_on_arrete_sans_attendre_le_delai_propre() {
        let base = base_avec(&ancienne());
        let faux = Faux {
            signal_ok: false,
            ..Faux::docile()
        };
        let resultat = relever_avec(base.path(), &faux);
        assert!(matches!(resultat, Releve::Arretee { .. }));
        assert_eq!(faux.appels(), ["creation", "nom", "signal", "terminer"]);
    }

    #[test]
    fn un_arret_refuse_laisse_la_place_occupee() {
        let base = base_avec(&ancienne());
        let faux = Faux {
            se_ferme_seul: false,
            terminer_ok: false,
            ..Faux::docile()
        };
        let resultat = relever_avec(base.path(), &faux);
        assert_eq!(
            resultat,
            Releve::Impossible {
                version: "0.8.1".to_owned(),
                pid: 4242,
                raison: "accès refusé".to_owned()
            }
        );
        assert!(!resultat.libre(), "rien ne doit démarrer sur une place occupée");
        assert_eq!(
            resultat.message("0.9.0").unwrap(),
            "Version 0.8.1 (PID 4242) impossible à fermer : accès refusé"
        );
    }

    #[test]
    fn sans_instance_json_rien_n_est_fait() {
        let base = tempfile::tempdir().unwrap();
        let faux = Faux::docile();
        assert_eq!(relever_avec(base.path(), &faux), Releve::Rien);
        assert!(faux.appels().is_empty());
        assert!(Releve::Rien.message("0.9.0").is_none());
    }

    #[test]
    fn un_instance_json_illisible_ou_sans_pid_ne_fait_toucher_personne() {
        for contenu in [
            "pas du json",
            "[]",
            r#"{"pid": 0, "creation": 1000, "version": "0.8.1", "exe": "x"}"#,
            r#"{"pid": "quatre", "creation": 1000, "version": "0.8.1", "exe": "x"}"#,
        ] {
            let base = tempfile::tempdir().unwrap();
            fs::write(base.path().join(FICHIER), contenu).unwrap();
            let faux = Faux::docile();
            assert_eq!(relever_avec(base.path(), &faux), Releve::Rien, "{contenu}");
            assert!(faux.appels().is_empty(), "{contenu}");
        }
    }

    #[test]
    fn un_instance_json_trop_gros_n_est_pas_lu() {
        let base = tempfile::tempdir().unwrap();
        let mut contenu = serde_json::to_string(&ancienne()).unwrap();
        contenu.push_str(&" ".repeat(usize::try_from(TAILLE_MAX).unwrap()));
        fs::write(base.path().join(FICHIER), contenu).unwrap();
        let faux = Faux::docile();
        assert_eq!(relever_avec(base.path(), &faux), Releve::Rien);
        assert!(faux.appels().is_empty());
    }

    #[test]
    fn on_ne_se_releve_pas_soi_meme() {
        let base = base_avec(&Instance {
            pid: 77,
            ..ancienne()
        });
        let faux = Faux::docile();
        assert_eq!(relever_avec(base.path(), &faux), Releve::Rien);
        assert!(faux.appels().is_empty());
    }

    #[test]
    fn une_version_identique_ou_plus_recente_n_est_jamais_touchee() {
        for version in ["0.9.0", "0.9.1", "1.0.0"] {
            let base = base_avec(&Instance {
                version: version.to_owned(),
                ..ancienne()
            });
            let faux = Faux::docile();
            assert_eq!(relever_avec(base.path(), &faux), Releve::Rien, "{version}");
            assert!(faux.appels().is_empty(), "{version}");
        }
    }

    #[test]
    fn une_version_non_numerotee_est_plus_ancienne_que_la_notre() {
        // Comme dans la 0.8.x : toute version numérotée l'emporte sur `dev`.
        let base = base_avec(&Instance {
            version: "dev".to_owned(),
            ..ancienne()
        });
        let resultat = relever_avec(base.path(), &Faux::docile());
        assert!(
            matches!(resultat, Releve::FermeeProprement { .. }),
            "{resultat:?}"
        );
    }

    #[test]
    fn detecter_voit_l_ancienne_version_sans_rien_fermer() {
        let base = base_avec(&ancienne());
        let faux = Faux::docile();
        let vue = detecter(base.path(), "0.9.0", 77, &faux).unwrap();
        assert_eq!((vue.pid, vue.version.as_str()), (4242, "0.8.1"));
        assert_eq!(faux.appels(), ["creation"], "ni signal, ni attente, ni arrêt");
    }

    #[test]
    fn detecter_ne_voit_rien_la_ou_relever_ne_ferait_rien() {
        // Pas de fichier, soi-même, version identique ou plus récente, fichier périmé, processus disparu.
        let sans_fichier = tempfile::tempdir().unwrap();
        assert!(detecter(sans_fichier.path(), "0.9.0", 77, &Faux::docile()).is_none());
        let base = base_avec(&ancienne());
        assert!(
            detecter(base.path(), "0.9.0", 4242, &Faux::docile()).is_none(),
            "soi-même"
        );
        assert!(
            detecter(base.path(), "0.8.1", 77, &Faux::docile()).is_none(),
            "version identique"
        );
        assert!(
            detecter(base.path(), "0.8.0", 77, &Faux::docile()).is_none(),
            "version plus ancienne"
        );
        let perime = Faux {
            creation: Some(2_000),
            ..Faux::docile()
        };
        assert!(
            detecter(base.path(), "0.9.0", 77, &perime).is_none(),
            "autre date de création"
        );
        let disparu = Faux {
            creation: None,
            ..Faux::docile()
        };
        assert!(
            detecter(base.path(), "0.9.0", 77, &disparu).is_none(),
            "processus disparu"
        );
    }

    #[test]
    fn relever_et_detecter_s_accordent() {
        let base = base_avec(&ancienne());
        assert!(detecter(base.path(), "0.9.0", 77, &Faux::docile()).is_some());
        assert!(matches!(
            relever_avec(base.path(), &Faux::docile()),
            Releve::FermeeProprement { .. }
        ));
        assert!(detecter(base.path(), "0.8.1", 77, &Faux::docile()).is_none());
        assert_eq!(
            relever(base.path(), "0.8.1", 77, &Faux::docile(), Delais::default()),
            Releve::Rien
        );
    }

    #[test]
    fn un_instance_json_perime_ne_touche_personne() {
        // Le PID existe, mais il a une autre date de création : un autre processus l'a repris.
        let base = base_avec(&ancienne());
        let faux = Faux {
            creation: Some(2_000),
            ..Faux::docile()
        };
        assert_eq!(relever_avec(base.path(), &faux), Releve::Rien);
        assert_eq!(faux.appels(), ["creation"]);
        // Ou le processus n'existe plus.
        let faux = Faux {
            creation: None,
            ..Faux::docile()
        };
        assert_eq!(relever_avec(base.path(), &faux), Releve::Rien);
    }

    #[test]
    fn un_processus_qui_n_est_pas_aria_vault_n_est_jamais_touche() {
        let base = base_avec(&ancienne());
        for nom in [
            Some("explorer.exe"),
            Some("Aria-Vault.dll"),
            Some("Mon-Aria-Vault.exe"),
            None,
        ] {
            let faux = Faux {
                nom_exe: nom,
                ..Faux::docile()
            };
            let resultat = relever_avec(base.path(), &faux);
            assert!(matches!(resultat, Releve::Impossible { .. }), "{nom:?}");
            assert!(!resultat.libre());
            assert_eq!(faux.appels(), ["creation", "nom"], "{nom:?} : ni signal ni arrêt");
        }
    }

    #[test]
    fn les_noms_d_exe_d_aria_vault() {
        for nom in [
            "Aria-Vault.exe",
            "aria-vault.EXE",
            "Aria-Vault-0.8.1.exe",
            "Aria-Vaultwarden-0.3.exe",
        ] {
            assert!(est_un_exe_d_aria_vault(nom), "{nom}");
        }
        for nom in [
            "vaultwarden.exe",
            "Aria-Studio.exe",
            "Aria-Vault",
            "Aria-Vault.exe.bak",
        ] {
            assert!(!est_un_exe_d_aria_vault(nom), "{nom}");
        }
    }

    #[test]
    fn le_signal_de_la_0_8_est_celui_que_la_0_8_ecoute() {
        // Le nom exact : le changer d'une lettre, c'est ne plus fermer la 0.8.x (et ne jamais le lire ailleurs).
        assert_eq!(SIGNAL_0_8, r"Local\AriaVault-fermeture");
    }

    #[test]
    fn la_comparaison_des_versions() {
        assert!(plus_recente("0.9.0", "0.8.1"));
        assert!(plus_recente("0.4.10", "0.4.9"));
        assert!(plus_recente("v1.0.0", "0.99.99"));
        assert!(!plus_recente("0.8.1", "0.8.1"));
        assert!(!plus_recente("0.8.0", "0.8.1"));
        // Non numérotée : jamais plus récente ; toute version numérotée l'emporte sur elle.
        assert!(!plus_recente("dev", "0.8.1"));
        assert!(!plus_recente("dev", "dev"));
        assert!(plus_recente("0.8.1", "dev"));
        assert!(!plus_recente("0.8", "0.7.0"));
        assert!(!plus_recente("0.8.1.2", "0.7.0"));
        assert!(!plus_recente("0.8.x", "0.7.0"));
    }
}
