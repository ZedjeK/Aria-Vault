//! La relève sous Windows : un événement nommé sert de signal entre instances, et les processus sont identifiés par
//! leur PID **et** leur date de création (un PID peut être repris par un autre programme).
//!
//! Le nom du signal est celui qu'on donne à `SystemeWindows::new`. Les tests en prennent un nom unique : celui de la
//! 0.8.x est écouté par l'appli de l'utilisateur, et le déclencher la fermerait.

use std::io;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    EVENT_MODIFY_STATE, GetProcessTimes, OpenEventW, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    SetEvent, TerminateProcess, WaitForSingleObject,
};
use windows::core::{Owned, PCWSTR, PWSTR};

use super::Systeme;

/// Le début du temps de Windows (1601) avant celui d'Unix (1970), en intervalles de 100 ns.
const DE_1601_A_1970: u64 = 116_444_736_000_000_000;

/// La relève avec les vrais processus et le vrai signal de Windows.
pub struct SystemeWindows {
    signal: String,
}

impl SystemeWindows {
    /// `signal` : le nom de l'événement que l'ancienne version écoute (`Local\AriaVault-fermeture` pour la 0.8.x).
    pub fn new(signal: impl Into<String>) -> Self {
        Self {
            signal: signal.into(),
        }
    }
}

/// Un texte pour Windows : UTF-16 terminé par un zéro.
fn large(texte: &str) -> Vec<u16> {
    texte.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Ouvre un processus avec ces droits, refermé tout seul. `ERROR_INVALID_PARAMETER` veut dire qu'il n'existe plus.
#[allow(unsafe_code)]
fn ouvrir(droits: PROCESS_ACCESS_RIGHTS, pid: u32) -> windows::core::Result<Owned<HANDLE>> {
    // SAFETY : `OpenProcess` rend un handle neuf, qui appartient à l'appelant ; `Owned` le referme à sa chute, une
    // seule fois.
    unsafe { OpenProcess(droits, false, pid).map(|h| Owned::new(h)) }
}

fn n_existe_plus(erreur: &windows::core::Error) -> bool {
    erreur.code() == ERROR_INVALID_PARAMETER.to_hresult()
}

/// Attend le handle ; vrai s'il est signalé (le processus est terminé) dans le délai.
#[allow(unsafe_code)]
fn attendre_handle(handle: &Owned<HANDLE>, delai: Duration) -> bool {
    let millisecondes = u32::try_from(delai.as_millis()).unwrap_or(u32::MAX);
    // SAFETY : le handle est valide tant que `handle` vit, et il a le droit SYNCHRONIZE.
    unsafe { WaitForSingleObject(**handle, millisecondes) == WAIT_OBJECT_0 }
}

impl Systeme for SystemeWindows {
    #[allow(unsafe_code)]
    fn creation_de(&self, pid: u32) -> Option<i64> {
        let processus = ouvrir(PROCESS_QUERY_LIMITED_INFORMATION, pid).ok()?;
        let (mut creation, mut sortie, mut noyau, mut utilisateur) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY : le handle est valide tant que `processus` vit ; les quatre sorties sont des FILETIME locaux.
        unsafe {
            GetProcessTimes(
                *processus,
                &raw mut creation,
                &raw mut sortie,
                &raw mut noyau,
                &raw mut utilisateur,
            )
        }
        .ok()?;
        let intervalles = (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);
        // Comme la 0.8.x l'a noté : des nanosecondes depuis 1970.
        let depuis_1970 = i64::try_from(intervalles.checked_sub(DE_1601_A_1970)?).ok()?;
        depuis_1970.checked_mul(100)
    }

    #[allow(unsafe_code)]
    fn nom_exe_de(&self, pid: u32) -> Option<String> {
        let processus = ouvrir(PROCESS_QUERY_LIMITED_INFORMATION, pid).ok()?;
        let mut tampon = vec![0_u16; 32_768];
        let mut taille = u32::try_from(tampon.len()).ok()?;
        // SAFETY : le handle est valide tant que `processus` vit ; `tampon` a `taille` éléments et vit pendant
        // l'appel, qui y écrit au plus `taille` caractères et rend leur nombre dans `taille`.
        unsafe {
            QueryFullProcessImageNameW(
                *processus,
                PROCESS_NAME_WIN32,
                PWSTR(tampon.as_mut_ptr()),
                &raw mut taille,
            )
        }
        .ok()?;
        let chemin = String::from_utf16_lossy(tampon.get(..usize::try_from(taille).ok()?)?);
        Path::new(&chemin)
            .file_name()
            .map(|nom| nom.to_string_lossy().into_owned())
    }

    #[allow(unsafe_code)]
    fn demander_fermeture(&self) -> io::Result<()> {
        let nom = large(&self.signal);
        // SAFETY : `nom` est terminé par un zéro et vit pendant l'appel ; le handle rendu appartient à l'appelant,
        // `Owned` le referme.
        let evenement = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(nom.as_ptr())) }
            .map(|h| unsafe { Owned::new(h) })
            .map_err(io::Error::from)?;
        // SAFETY : le handle est valide tant que `evenement` vit, et il a le droit EVENT_MODIFY_STATE.
        unsafe { SetEvent(*evenement) }.map_err(io::Error::from)
    }

    fn attendre(&self, pid: u32, delai: Duration) -> bool {
        match ouvrir(PROCESS_SYNCHRONIZE, pid) {
            Ok(processus) => attendre_handle(&processus, delai),
            // Plus de processus : il est bien terminé. Toute autre erreur (droits) : on ne peut pas dire qu'il l'est.
            Err(e) => n_existe_plus(&e),
        }
    }

    #[allow(unsafe_code)]
    fn terminer(&self, pid: u32, delai: Duration) -> io::Result<()> {
        let processus = match ouvrir(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, pid) {
            Ok(processus) => processus,
            Err(e) if n_existe_plus(&e) => return Ok(()),
            Err(e) => return Err(io::Error::from(e)),
        };
        // SAFETY : le handle est valide tant que `processus` vit, et il a le droit PROCESS_TERMINATE.
        unsafe { TerminateProcess(*processus, 1) }.map_err(io::Error::from)?;
        if attendre_handle(&processus, delai) {
            Ok(())
        } else {
            Err(io::Error::other("le processus ne s'est pas terminé à temps"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Delais, Instance, Releve, relever};
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::Instant;
    use windows::Win32::System::Threading::CreateEventW;

    /// Un faux ancien Aria Vault : le binaire de test relancé sur ce seul test (`--ignored`, jamais joué par
    /// `cargo test`), qui se comporte selon `FAUX_MODE` et écrit `FAUX_PRET` quand il est prêt.
    ///
    /// - `ecoute` : crée l'événement `FAUX_SIGNAL`, l'attend, et s'arrête de lui-même (code 0) quand il est
    ///   déclenché, comme la 0.8.x ;
    /// - `sourd` : crée l'événement mais n'y réagit jamais, dort (une ancienne version bloquée).
    #[test]
    #[ignore = "faux ancien : lancé par les tests de la relève, pas seul"]
    #[allow(unsafe_code)]
    fn faux_ancien() {
        let mode = std::env::var("FAUX_MODE").unwrap_or_default();
        let pret = std::env::var("FAUX_PRET").unwrap_or_default();
        match mode.as_str() {
            "ecoute" => {
                let nom = large(&std::env::var("FAUX_SIGNAL").unwrap());
                // SAFETY : `nom` est terminé par un zéro et vit pendant l'appel ; événement à réinitialisation
                // automatique, comme celui de la 0.8.x.
                let evenement = unsafe { CreateEventW(None, false, false, PCWSTR(nom.as_ptr())) }.unwrap();
                fs::write(&pret, "prêt").unwrap();
                // SAFETY : le handle vient d'être créé et vit jusqu'à la fin du processus.
                let signale = unsafe { WaitForSingleObject(evenement, 60_000) } == WAIT_OBJECT_0;
                std::process::exit(if signale { 0 } else { 9 });
            }
            "sourd" => {
                let nom = large(&std::env::var("FAUX_SIGNAL").unwrap());
                // SAFETY : comme pour `ecoute`. L'événement existe, donc le signal passe, mais personne ne
                // l'attend : une ancienne version bloquée.
                let _evenement = unsafe { CreateEventW(None, false, false, PCWSTR(nom.as_ptr())) }.unwrap();
                fs::write(&pret, "prêt").unwrap();
                thread::sleep(Duration::from_secs(120));
            }
            _ => {}
        }
    }

    /// Un faux ancien lancé : tué et nettoyé à la chute, quoi qu'il arrive au test.
    struct Faux {
        processus: Child,
        copie: Option<PathBuf>,
    }

    impl Drop for Faux {
        fn drop(&mut self) {
            // Ménage d'un processus de test : s'il est déjà arrêté, tant mieux.
            let _ = self.processus.kill();
            let _ = self.processus.wait();
            if let Some(copie) = &self.copie {
                let _ = fs::remove_file(copie);
            }
        }
    }

    /// Lance le faux ancien. `sous_le_nom` : copie du binaire de test sous ce nom, à côté de lui (ses DLL y sont),
    /// pour que son exe s'appelle comme celui d'Aria Vault ; sinon le binaire de test tel quel.
    fn lancer(mode: &str, signal: &str, sous_le_nom: Option<&str>, dossier: &Path) -> Faux {
        let exe = std::env::current_exe().unwrap();
        let (a_lancer, copie) = match sous_le_nom {
            Some(nom) => {
                let copie = exe.with_file_name(nom);
                fs::copy(&exe, &copie).unwrap();
                (copie.clone(), Some(copie))
            }
            None => (exe, None),
        };
        let pret = dossier.join("pret.txt");
        let processus = Command::new(a_lancer)
            .args([
                "--exact",
                "releve::systeme_windows::tests::faux_ancien",
                "--ignored",
                "--nocapture",
            ])
            .env("FAUX_MODE", mode)
            .env("FAUX_SIGNAL", signal)
            .env("FAUX_PRET", &pret)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let faux = Faux { processus, copie };
        let fin = Instant::now() + Duration::from_secs(30);
        while !pret.is_file() {
            assert!(Instant::now() < fin, "le faux ancien n'est pas prêt");
            thread::sleep(Duration::from_millis(20));
        }
        faux
    }

    /// Un nom de signal à part pour chaque test : jamais celui de la 0.8.x, que l'appli de l'utilisateur écoute.
    fn signal_unique(test: &str) -> String {
        format!(r"Local\AriaVault-essai-{}-{test}", std::process::id())
    }

    fn base_pour(faux: &Faux, systeme: &SystemeWindows, creation_decalee: i64) -> tempfile::TempDir {
        let base = tempfile::tempdir().unwrap();
        let instance = Instance {
            pid: faux.processus.id(),
            creation: systeme.creation_de(faux.processus.id()).unwrap() + creation_decalee,
            version: "0.8.1".to_owned(),
            exe: "Aria-Vault.exe".to_owned(),
        };
        fs::write(
            base.path().join("instance.json"),
            serde_json::to_string(&instance).unwrap(),
        )
        .unwrap();
        base
    }

    fn delais(propre_ms: u64) -> Delais {
        Delais {
            propre: Duration::from_millis(propre_ms),
            force: Duration::from_secs(10),
        }
    }

    #[test]
    fn la_date_de_creation_est_stable_et_celle_de_maintenant() {
        let systeme = SystemeWindows::new(signal_unique("creation"));
        let moi = std::process::id();
        let premiere = systeme.creation_de(moi).unwrap();
        assert_eq!(systeme.creation_de(moi), Some(premiere));
        let maintenant = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let creation = u128::try_from(premiere).unwrap();
        assert!(creation < maintenant, "créé dans le futur ?");
        assert!(
            maintenant - creation < 24 * 3_600 * 1_000_000_000,
            "le test tourne depuis plus d'un jour ?"
        );
    }

    #[test]
    fn un_pid_qui_n_existe_pas_n_a_ni_date_ni_nom() {
        let systeme = SystemeWindows::new(signal_unique("absent"));
        // Un PID est un multiple de 4 : celui-ci n'est à personne.
        assert_eq!(systeme.creation_de(4_294_967_291), None);
        assert_eq!(systeme.nom_exe_de(4_294_967_291), None);
        assert!(
            systeme.attendre(4_294_967_291, Duration::from_millis(10)),
            "un processus absent est terminé"
        );
        assert!(systeme.terminer(4_294_967_291, Duration::from_millis(10)).is_ok());
    }

    #[test]
    fn le_nom_de_l_exe_est_celui_du_processus() {
        let systeme = SystemeWindows::new(signal_unique("nom"));
        let attendu = std::env::current_exe()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(systeme.nom_exe_de(std::process::id()), Some(attendu));
    }

    #[test]
    fn sans_ecouteur_le_signal_est_refuse() {
        let systeme = SystemeWindows::new(signal_unique("personne"));
        assert!(systeme.demander_fermeture().is_err());
    }

    #[test]
    fn un_ancien_qui_ecoute_se_ferme_proprement_sur_le_signal() {
        let signal = signal_unique("propre");
        let dossier = tempfile::tempdir().unwrap();
        let mut faux = lancer(
            "ecoute",
            &signal,
            Some(&format!("aria-vault-faux-{}-propre.exe", std::process::id())),
            dossier.path(),
        );
        let systeme = SystemeWindows::new(&signal);
        let base = base_pour(&faux, &systeme, 0);
        let resultat = relever(base.path(), "0.9.0", std::process::id(), &systeme, delais(20_000));
        assert_eq!(
            resultat,
            Releve::FermeeProprement {
                version: "0.8.1".to_owned()
            }
        );
        let code = faux.processus.wait().unwrap().code();
        assert_eq!(code, Some(0), "il s'est fermé lui-même, sans être tué");
    }

    #[test]
    fn un_ancien_sourd_est_arrete_apres_le_delai() {
        let signal = signal_unique("sourd");
        let dossier = tempfile::tempdir().unwrap();
        let mut faux = lancer(
            "sourd",
            &signal,
            Some(&format!("aria-vault-faux-{}-sourd.exe", std::process::id())),
            dossier.path(),
        );
        let systeme = SystemeWindows::new(&signal);
        let base = base_pour(&faux, &systeme, 0);
        let debut = Instant::now();
        let resultat = relever(base.path(), "0.9.0", std::process::id(), &systeme, delais(400));
        assert_eq!(
            resultat,
            Releve::Arretee {
                version: "0.8.1".to_owned()
            }
        );
        assert!(
            debut.elapsed() >= Duration::from_millis(400),
            "le délai propre a été laissé"
        );
        assert_eq!(faux.processus.wait().unwrap().code(), Some(1), "arrêté de force");
        assert!(resultat.libre());
    }

    #[test]
    fn un_processus_qui_n_est_pas_aria_vault_n_est_pas_touche() {
        let signal = signal_unique("autre");
        let dossier = tempfile::tempdir().unwrap();
        // Le binaire de test, sous son nom d'origine (`aria_appli-<empreinte>.exe`) : pas un exe d'Aria Vault.
        let mut faux = lancer("sourd", &signal, None, dossier.path());
        let systeme = SystemeWindows::new(&signal);
        let base = base_pour(&faux, &systeme, 0);
        let resultat = relever(base.path(), "0.9.0", std::process::id(), &systeme, delais(100));
        assert!(matches!(resultat, Releve::Impossible { .. }), "{resultat:?}");
        assert!(!resultat.libre());
        assert!(
            faux.processus.try_wait().unwrap().is_none(),
            "le processus tourne toujours"
        );
    }

    #[test]
    fn un_instance_json_perime_ne_touche_pas_le_processus() {
        let signal = signal_unique("perime");
        let dossier = tempfile::tempdir().unwrap();
        let mut faux = lancer(
            "sourd",
            &signal,
            Some(&format!("aria-vault-faux-{}-perime.exe", std::process::id())),
            dossier.path(),
        );
        let systeme = SystemeWindows::new(&signal);
        // Une autre date de création : le PID a été repris par ce processus depuis.
        let base = base_pour(&faux, &systeme, 1_000);
        let resultat = relever(base.path(), "0.9.0", std::process::id(), &systeme, delais(100));
        assert_eq!(resultat, Releve::Rien);
        assert!(
            faux.processus.try_wait().unwrap().is_none(),
            "le processus tourne toujours"
        );
    }
}
