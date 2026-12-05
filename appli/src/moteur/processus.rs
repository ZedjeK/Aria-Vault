//! Vaultwarden, lancé comme processus enfant de l'exe.
//!
//! - Sans console : un exe sans fenêtre ne doit pas en ouvrir une pour Vaultwarden. Sa sortie et ses erreurs vont dans
//!   un fichier.
//! - Rattaché à l'exe : sous Windows, l'enfant entre dans un « job » que Windows ferme avec l'exe, et qui tue alors ses
//!   processus. Si l'exe se ferme ou plante, Vaultwarden s'arrête aussi, et ne garde ni le port ni la base du coffre.
//! - Rien d'hérité : l'enfant ne reçoit que l'environnement construit par `environnement`.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::Erreur;
use crate::occupant::{occupant_du_port, par_qui};

/// Ce qu'il faut pour lancer Vaultwarden.
pub struct Lancement<'a> {
    /// `vaultwarden.exe`.
    pub exe: &'a Path,
    /// Le dossier où il travaille (aucun `.env` n'y est lu : toute la configuration passe par l'environnement).
    pub dossier: &'a Path,
    /// Son environnement, tout son environnement : rien d'autre n'est hérité.
    pub environnement: &'a [(OsString, OsString)],
    /// Le fichier où vont sa sortie et ses erreurs.
    pub console: &'a Path,
}

/// Le processus de Vaultwarden.
pub struct Enfant {
    processus: Child,
    console: PathBuf,
    rattache: bool,
}

impl Enfant {
    /// Lance Vaultwarden. Il n'est pas attendu : voir [`attendre`].
    ///
    /// # Errors
    /// Le fichier de console ne peut pas être écrit, ou Windows refuse de lancer l'exe.
    pub fn lancer(lancement: &Lancement<'_>) -> Result<Self, Erreur> {
        let console = File::create(lancement.console)
            .map_err(|e| Erreur::fichier("création de", lancement.console, e))?;
        let erreurs = console
            .try_clone()
            .map_err(|e| Erreur::fichier("ouverture de", lancement.console, e))?;
        let mut commande = Command::new(lancement.exe);
        commande
            .current_dir(lancement.dossier)
            .env_clear()
            .envs(lancement.environnement.iter().map(|(nom, valeur)| (nom, valeur)))
            .stdin(Stdio::null())
            .stdout(Stdio::from(console))
            .stderr(Stdio::from(erreurs));
        sans_fenetre(&mut commande);
        let processus = commande
            .spawn()
            .map_err(|e| Erreur::Lancement(format!("{} : {e}", lancement.exe.display())))?;
        let rattache = rattacher(&processus).is_ok();
        Ok(Self {
            processus,
            console: lancement.console.to_owned(),
            rattache,
        })
    }

    /// Vrai si Windows a rattaché le processus à l'exe : sinon, il survivrait à un plantage de l'exe.
    pub fn rattache(&self) -> bool {
        self.rattache
    }

    pub fn pid(&self) -> u32 {
        self.processus.id()
    }

    /// Vrai si le processus s'est arrêté.
    pub fn est_arrete(&mut self) -> bool {
        matches!(self.processus.try_wait(), Ok(Some(_)))
    }

    /// Arrête le processus et attend sa fin. Sans effet s'il est déjà arrêté.
    pub fn arreter(&mut self) {
        // Un processus déjà terminé refuse d'être tué, et c'est sans conséquence : on attend sa fin dans tous les cas.
        let _ = self.processus.kill();
        let _ = self.processus.wait();
    }

    /// La dernière ligne non vide de sa console (la raison probable d'un arrêt), de 300 caractères au plus.
    pub fn derniere_ligne(&self) -> String {
        derniere_ligne(&self.console)
    }

    #[cfg(test)]
    pub fn console(&self) -> &Path {
        &self.console
    }
}

impl Drop for Enfant {
    fn drop(&mut self) {
        self.arreter();
    }
}

fn derniere_ligne(console: &Path) -> String {
    // Les dernières lignes suffisent : on ne lit jamais plus de 16 Ko de la fin.
    let Ok(mut fichier) = File::open(console) else {
        return String::new();
    };
    let Ok(taille) = fichier.metadata().map(|m| m.len()) else {
        return String::new();
    };
    let mut fin = Vec::new();
    if io::Seek::seek(
        &mut fichier,
        io::SeekFrom::Start(taille.saturating_sub(16 * 1024)),
    )
    .is_err()
        || fichier.read_to_end(&mut fin).is_err()
    {
        return String::new();
    }
    String::from_utf8_lossy(&fin)
        .lines()
        .rev()
        .map(str::trim)
        .find(|ligne| !ligne.is_empty())
        .map(|ligne| ligne.chars().take(300).collect())
        .unwrap_or_default()
}

/// Vérifie qu'aucun programme n'écoute déjà `127.0.0.1:<port>`.
///
/// # Errors
/// [`Erreur::PortOccupe`] si le port est pris, ou interdit à l'écoute.
pub fn port_libre(port: u16) -> Result<(), Erreur> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map(drop)
        .map_err(|_| Erreur::PortOccupe {
            port,
            // Windows nomme le programme (une seconde ou deux) : seulement quand le port est pris.
            par: par_qui(
                occupant_du_port(port).as_deref(),
                "par un autre programme, ou une autre instance de Vaultwarden",
            ),
        })
}

/// Vrai si Vaultwarden répond `200` à `GET /alive` sur `127.0.0.1:<port>`.
pub fn repond(port: u16) -> bool {
    let adresse = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut flux) = TcpStream::connect_timeout(&adresse, Duration::from_secs(2)) else {
        return false;
    };
    let delai = Some(Duration::from_secs(2));
    if flux.set_read_timeout(delai).is_err() || flux.set_write_timeout(delai).is_err() {
        return false;
    }
    let requete = format!("GET /alive HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if flux.write_all(requete.as_bytes()).is_err() {
        return false;
    }
    let mut debut = [0_u8; 12];
    flux.read_exact(&mut debut).is_ok() && (&debut == b"HTTP/1.1 200" || &debut == b"HTTP/1.0 200")
}

/// Attend que Vaultwarden réponde, en regardant toutes les `pas` s'il s'est arrêté. La première ouverture d'un gros
/// coffre peut migrer sa base : le délai est long.
///
/// # Errors
/// Vaultwarden s'est arrêté pendant l'attente (la dernière ligne de sa console dit pourquoi), ou n'a pas répondu à
/// temps. Dans les deux cas, le processus n'est pas arrêté ici : c'est à l'appelant.
pub fn attendre(enfant: &mut Enfant, port: u16, delai: Duration, pas: Duration) -> Result<(), Erreur> {
    let fin = Instant::now() + delai;
    loop {
        if enfant.est_arrete() {
            return Err(Erreur::ArreteAuDemarrage(enfant.derniere_ligne()));
        }
        // Une réponse ne compte que si le processus tourne encore : le port a pu être pris par un autre programme.
        if repond(port) && !enfant.est_arrete() {
            return Ok(());
        }
        if Instant::now() >= fin {
            return Err(Erreur::PasDeReponse {
                secondes: delai.as_secs(),
                console: enfant.console.clone(),
            });
        }
        thread::sleep(pas);
    }
}

/// Un port libre choisi par Windows sur `127.0.0.1` (pour les essais).
///
/// # Errors
/// Windows ne donne aucun port.
pub fn port_au_hasard() -> Result<u16, Erreur> {
    let ecouteur =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| Erreur::Lancement(e.to_string()))?;
    let port = ecouteur
        .local_addr()
        .map_err(|e| Erreur::Lancement(e.to_string()))?
        .port();
    Ok(port)
}

#[cfg(windows)]
fn sans_fenetre(commande: &mut Command) {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NO_WINDOW` : pas de console pour le processus.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    commande.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn sans_fenetre(_commande: &mut Command) {}

/// Rattache le processus au job de l'exe.
#[cfg(windows)]
fn rattacher(processus: &Child) -> io::Result<()> {
    rattacher_a(job_de_l_exe()?, processus)
}

/// Rattache le processus au job `job` (un handle rendu par `creer_job`).
#[cfg(windows)]
fn rattacher_a(job: isize, processus: &Child) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;

    // SAFETY : `job` est le handle d'un job encore ouvert, rendu par `creer_job` ; le handle du processus appartient
    // à `processus`, qui vit pendant tout l'appel ; Windows n'en garde aucun.
    #[allow(unsafe_code)]
    unsafe { AssignProcessToJobObject(HANDLE(job as *mut c_void), HANDLE(processus.as_raw_handle())) }
        .map_err(io::Error::from)
}

#[cfg(not(windows))]
fn rattacher(_processus: &Child) -> io::Result<()> {
    Ok(())
}

/// Le job de l'exe, créé au premier lancement : `KILL_ON_JOB_CLOSE` fait tuer ses processus quand le dernier handle se
/// ferme, c'est-à-dire quand l'exe se termine, même brutalement. Le handle n'est jamais fermé à la main : c'est
/// voulu, c'est lui qui garde Vaultwarden rattaché. Un entier plutôt qu'un `HANDLE`, qui ne se partage pas entre
/// fils.
#[cfg(windows)]
fn job_de_l_exe() -> io::Result<isize> {
    use std::sync::OnceLock;
    static JOB: OnceLock<Result<isize, String>> = OnceLock::new();
    JOB.get_or_init(creer_job).clone().map_err(io::Error::other)
}

#[cfg(windows)]
fn creer_job() -> Result<isize, String> {
    use std::mem::size_of;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::JobObjects::{
        CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows::core::PCWSTR;

    let mut limites = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY : le job est créé sans nom ni attributs ; `limites` est une structure entière de la taille annoncée, qui
    // vit pendant l'appel ; si le réglage échoue, le handle est refermé ici et n'est pas gardé.
    #[allow(unsafe_code)]
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).map_err(|e| e.to_string())?;
        if let Err(e) = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limites).cast(),
            u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).map_err(|e| e.to_string())?,
        ) {
            let _ = CloseHandle(job);
            return Err(e.to_string());
        }
        Ok(job.0 as isize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::TcpListener;

    /// Un faux Vaultwarden, pour les tests de processus : le binaire de test lui-même, relancé sur ce seul test
    /// (`--ignored`, jamais joué par `cargo test`), qui se comporte selon `FAUX_MODE`.
    ///
    /// - `serveur` : répond `200` à tout sur `127.0.0.1:ROCKET_PORT`, jusqu'à ce qu'on le tue ;
    /// - `sortie` : écrit une ligne d'erreur et s'arrête avec le code 3 ;
    /// - `silencieux` : ne répond à rien, dort ;
    /// - `environnement` : écrit les noms de ses variables d'environnement, puis s'arrête.
    #[test]
    #[ignore = "faux Vaultwarden : lancé par les tests de processus, pas seul"]
    fn faux_vaultwarden() {
        match std::env::var("FAUX_MODE").as_deref() {
            Ok("serveur") => {
                let port: u16 = std::env::var("ROCKET_PORT").unwrap().parse().unwrap();
                let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
                for flux in ecouteur.incoming().flatten() {
                    let mut flux = flux;
                    let mut tampon = [0_u8; 512];
                    let _ = flux.read(&mut tampon);
                    let _ =
                        flux.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
            Ok("sortie") => {
                eprintln!("[ERROR] base de données illisible");
                std::process::exit(3);
            }
            Ok("silencieux") => thread::sleep(Duration::from_secs(120)),
            Ok("environnement") => {
                for (nom, _) in std::env::vars_os() {
                    println!("VAR {}", nom.to_string_lossy());
                }
            }
            _ => {}
        }
    }

    /// Le faux Vaultwarden : le binaire de test relancé sur le seul test `faux_vaultwarden`, selon `mode`, avec
    /// seulement les variables que Windows exige et celles de `extra`.
    fn lancer_faux_avec_arguments(mode: &str, port: u16, dossier: &Path, extra: &[(&str, &str)]) -> Enfant {
        let (processus, console) = lancer_faux_libre(mode, port, dossier, extra);
        let rattache = rattacher(&processus).is_ok();
        Enfant {
            processus,
            console,
            rattache,
        }
    }

    /// Le faux Vaultwarden, lancé sans aucun job.
    fn lancer_faux_libre(mode: &str, port: u16, dossier: &Path, extra: &[(&str, &str)]) -> (Child, PathBuf) {
        let exe = std::env::current_exe().unwrap();
        let console = dossier.join("console.log");
        let mut commande = Command::new(&exe);
        commande
            .args([
                "--exact",
                "moteur::processus::tests::faux_vaultwarden",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(dossier)
            .env_clear()
            .stdin(Stdio::null());
        for nom in ["SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "PATH", "TEMP", "TMP"] {
            if let Some(valeur) = std::env::var_os(nom) {
                commande.env(nom, valeur);
            }
        }
        commande
            .env("FAUX_MODE", mode)
            .env("ROCKET_PORT", port.to_string());
        for (nom, valeur) in extra {
            commande.env(nom, valeur);
        }
        let sortie = File::create(&console).unwrap();
        commande
            .stdout(Stdio::from(sortie.try_clone().unwrap()))
            .stderr(Stdio::from(sortie));
        sans_fenetre(&mut commande);
        (commande.spawn().unwrap(), console)
    }

    #[test]
    fn un_serveur_qui_repond_200_est_vivant() {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let fil = thread::spawn(move || {
            if let Ok((mut flux, _)) = ecouteur.accept() {
                let mut tampon = [0_u8; 512];
                let _ = flux.read(&mut tampon);
                let _ = flux.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
            }
        });
        assert!(repond(port));
        fil.join().unwrap();
    }

    #[test]
    fn une_autre_reponse_ou_aucune_n_est_pas_vivante() {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let fil = thread::spawn(move || {
            if let Ok((mut flux, _)) = ecouteur.accept() {
                let mut tampon = [0_u8; 512];
                let _ = flux.read(&mut tampon);
                let _ = flux.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n");
            }
        });
        assert!(!repond(port));
        fil.join().unwrap();
        // Plus personne n'écoute.
        assert!(!repond(port));
    }

    #[test]
    fn un_port_pris_est_refuse_et_un_port_libre_passe() {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        assert!(matches!(port_libre(port), Err(Erreur::PortOccupe { port: p, .. }) if p == port));
        drop(ecouteur);
        assert!(port_libre(port).is_ok());
    }

    #[test]
    fn la_derniere_ligne_non_vide_est_celle_de_la_console() {
        let dossier = tempfile::tempdir().unwrap();
        let console = dossier.path().join("console.log");
        assert_eq!(derniere_ligne(&console), "");
        fs::write(
            &console,
            "début\n[ERROR] première\n\n  [ERROR] la dernière  \n\n\n",
        )
        .unwrap();
        assert_eq!(derniere_ligne(&console), "[ERROR] la dernière");
        fs::write(&console, "x".repeat(1000)).unwrap();
        assert_eq!(derniere_ligne(&console).chars().count(), 300);
        // Un gros fichier : seule la fin compte.
        let mut gros = "ancienne ligne\n".repeat(10_000);
        gros.push_str("la fin\n");
        fs::write(&console, gros).unwrap();
        assert_eq!(derniere_ligne(&console), "la fin");
    }

    #[test]
    fn un_exe_introuvable_donne_une_erreur_de_lancement() {
        let dossier = tempfile::tempdir().unwrap();
        let console = dossier.path().join("console.log");
        let resultat = Enfant::lancer(&Lancement {
            exe: &dossier.path().join("absent.exe"),
            dossier: dossier.path(),
            environnement: &[],
            console: &console,
        });
        assert!(matches!(resultat, Err(Erreur::Lancement(_))));
    }

    #[test]
    fn un_faux_vaultwarden_demarre_repond_puis_s_arrete() {
        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        let mut enfant = lancer_faux_avec_arguments("serveur", port, dossier.path(), &[]);
        attendre(
            &mut enfant,
            port,
            Duration::from_secs(30),
            Duration::from_millis(100),
        )
        .unwrap();
        assert!(enfant.pid() > 0);
        assert!(!enfant.est_arrete());
        assert!(repond(port));
        enfant.arreter();
        assert!(enfant.est_arrete());
        assert!(!repond(port), "le port est libéré à l'arrêt");
        assert!(port_libre(port).is_ok());
    }

    #[test]
    fn un_vaultwarden_qui_s_arrete_au_demarrage_dit_pourquoi() {
        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        let mut enfant = lancer_faux_avec_arguments("sortie", port, dossier.path(), &[]);
        let Err(Erreur::ArreteAuDemarrage(raison)) = attendre(
            &mut enfant,
            port,
            Duration::from_secs(30),
            Duration::from_millis(100),
        ) else {
            panic!("l'arrêt aurait dû être vu");
        };
        assert!(raison.contains("base de données illisible"), "{raison}");
    }

    #[test]
    fn un_vaultwarden_muet_est_declare_sans_reponse_puis_arrete() {
        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        let mut enfant = lancer_faux_avec_arguments("silencieux", port, dossier.path(), &[]);
        let Err(Erreur::PasDeReponse { secondes, console }) = attendre(
            &mut enfant,
            port,
            Duration::from_secs(1),
            Duration::from_millis(100),
        ) else {
            panic!("l'absence de réponse aurait dû être vue");
        };
        assert_eq!(secondes, 1);
        assert_eq!(console, dossier.path().join("console.log"));
        assert!(
            !enfant.est_arrete(),
            "le processus n'est arrêté que par l'appelant"
        );
        enfant.arreter();
        assert!(enfant.est_arrete());
    }

    #[test]
    fn l_enfant_ne_recoit_que_l_environnement_donne() {
        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        // Cargo pose CARGO_PKG_NAME dans l'environnement du test : le faux ne doit pas le recevoir.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let mut enfant =
            lancer_faux_avec_arguments("environnement", port, dossier.path(), &[("DONNEE_DONNEE", "1")]);
        let fin = Instant::now() + Duration::from_secs(30);
        while !enfant.est_arrete() && Instant::now() < fin {
            thread::sleep(Duration::from_millis(50));
        }
        let console = fs::read_to_string(enfant.console()).unwrap();
        assert!(console.contains("VAR FAUX_MODE"), "{console}");
        assert!(console.contains("VAR DONNEE_DONNEE"), "{console}");
        assert!(!console.contains("VAR CARGO_PKG_NAME"), "{console}");
    }

    #[cfg(windows)]
    #[test]
    fn l_enfant_est_rattache_au_job_de_l_exe() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::IsProcessInJob;

        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        let mut enfant = lancer_faux_avec_arguments("silencieux", port, dossier.path(), &[]);
        assert!(enfant.rattache(), "le rattachement au job a échoué");
        let job = job_de_l_exe().unwrap();
        let mut dedans = windows::core::BOOL(0);
        // SAFETY : les deux handles sont valides pendant l'appel (celui du processus appartient à `enfant`, celui du
        // job n'est jamais fermé) ; `dedans` est une sortie locale valide.
        #[allow(unsafe_code)]
        unsafe {
            IsProcessInJob(
                HANDLE(enfant.processus.as_raw_handle()),
                Some(HANDLE(job as *mut std::ffi::c_void)),
                &raw mut dedans,
            )
            .unwrap();
        }
        enfant.arreter();
        assert!(dedans.as_bool(), "le processus n'est pas dans le job de l'exe");
    }

    #[cfg(windows)]
    #[test]
    fn la_fermeture_du_job_tue_l_enfant() {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};

        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        // Un job à part, créé comme celui de l'exe : le fermer fait ce que fait la fin de l'exe, même brutale.
        let job = creer_job().unwrap();
        let (mut processus, _console) = lancer_faux_libre("silencieux", port, dossier.path(), &[]);
        rattacher_a(job, &processus).unwrap();
        assert!(
            processus.try_wait().unwrap().is_none(),
            "le faux doit tourner avant la fermeture du job"
        );
        // SAFETY : `job` vient de `creer_job` et n'a pas été fermé ; il n'est plus utilisé après.
        #[allow(unsafe_code)]
        unsafe {
            CloseHandle(HANDLE(job as *mut std::ffi::c_void)).unwrap();
        }
        let fin = Instant::now() + Duration::from_secs(30);
        let mut arrete = false;
        while Instant::now() < fin {
            if processus.try_wait().unwrap().is_some() {
                arrete = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !arrete {
            let _ = processus.kill();
            let _ = processus.wait();
        }
        assert!(arrete, "fermer le job aurait dû tuer l'enfant");
    }

    #[test]
    fn un_enfant_lache_est_arrete_et_libere_son_port() {
        let dossier = tempfile::tempdir().unwrap();
        let port = port_au_hasard().unwrap();
        let mut enfant = lancer_faux_avec_arguments("serveur", port, dossier.path(), &[]);
        attendre(
            &mut enfant,
            port,
            Duration::from_secs(30),
            Duration::from_millis(100),
        )
        .unwrap();
        drop(enfant);
        assert!(!repond(port), "le processus lâché doit être arrêté");
        assert!(port_libre(port).is_ok());
    }
}
