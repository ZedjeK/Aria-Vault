//! Quel programme occupe un port ? Quand le 443 du relais ou le 8000 de Vaultwarden est pris, « un autre programme »
//! n'aide personne : l'utilisateur veut savoir lequel (IIS, un VPN, un autre serveur…). Windows le dit par
//! `Get-NetTCPConnection` et `Get-Process`, que la 0.8.x interrogeait déjà de la même façon.
//!
//! Le nom que PowerShell rend est nettoyé et borné avant d'aller dans un message : un nom de processus est une donnée
//! de l'extérieur.

use std::time::Duration;

/// Le temps laissé à PowerShell pour répondre : son démarrage est lent, mais pas plus que cela.
#[cfg(windows)]
const DELAI: Duration = Duration::from_secs(10);
/// La plus longue réponse qu'on garde : un nom de processus et son numéro tiennent en bien moins.
const LONGUEUR_MAX: usize = 80;

/// Le programme qui écoute sur ce port TCP, écrit comme `caddy (PID 1234)` ; rien si Windows ne le dit pas, ou si
/// PowerShell n'a pas répondu à temps. **Bloque** (une seconde ou deux, dix au plus) : à lancer hors du fil de l'interface.
pub fn occupant_du_port(port: u16) -> Option<String> {
    nommer(&interroger(port)?)
}

/// « par caddy (PID 1234) », ou `sinon` quand l'occupant est inconnu : de quoi finir une phrase.
pub fn par_qui(occupant: Option<&str>, sinon: &str) -> String {
    occupant.map_or_else(|| sinon.to_owned(), |nom| format!("par {nom}"))
}

/// Le script PowerShell qui nomme l'occupant d'un port : rien d'autre que le numéro du port n'y entre.
#[cfg(any(windows, test))]
fn script(port: u16) -> String {
    format!(
        "$p = Get-NetTCPConnection -LocalPort {port} -State Listen -ErrorAction SilentlyContinue | \
         Select-Object -First 1 -ExpandProperty OwningProcess; \
         if ($p) {{ $proc = Get-Process -Id $p -ErrorAction SilentlyContinue; \
         if ($proc) {{ \"$($proc.ProcessName) (PID $p)\" }} }}"
    )
}

/// Ce que PowerShell a écrit, ramené à une ligne sûre : la première ligne non vide, sans caractère de contrôle, bornée.
fn nommer(sortie: &str) -> Option<String> {
    let ligne = sortie.lines().map(str::trim).find(|l| !l.is_empty())?;
    let propre: String = ligne
        .chars()
        .filter(|c| !c.is_control())
        .take(LONGUEUR_MAX)
        .collect();
    let propre = propre.trim();
    // Un nom vide (« (PID 4 ) ») ne dit rien de plus que « un autre programme ».
    if propre.is_empty() || propre.starts_with("(PID") {
        None
    } else {
        Some(propre.to_owned())
    }
}

#[cfg(not(windows))]
fn interroger(_port: u16) -> Option<String> {
    None
}

/// Lance PowerShell (par son chemin complet, pas par le `PATH`), sans fenêtre, et lit sa sortie dans le délai.
#[cfg(windows)]
fn interroger(port: u16) -> Option<String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;

    /// `CREATE_NO_WINDOW`.
    const SANS_FENETRE: u32 = 0x0800_0000;
    let racine = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let powershell = racine.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut enfant = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script(port)])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(SANS_FENETRE)
        .spawn()
        .ok()?;
    let mut sortie = enfant.stdout.take()?;
    let (envoi, reception) = mpsc::channel();
    std::thread::spawn(move || {
        let mut texte = String::new();
        // Une sortie illisible vaut une sortie vide : l'occupant reste inconnu.
        let _ = sortie.read_to_string(&mut texte);
        // Plus personne n'écoute si le délai est passé : la réponse tardive se perd, c'est voulu.
        let _ = envoi.send(texte);
    });
    let texte = reception.recv_timeout(DELAI).ok();
    // Dans tous les cas, l'enfant ne reste pas : s'il est déjà fini, `kill` ne fait rien d'utile.
    let _ = enfant.kill();
    let _ = enfant.wait();
    texte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_est_la_premiere_ligne_utile() {
        assert_eq!(
            nommer("caddy (PID 1234)\r\n").as_deref(),
            Some("caddy (PID 1234)")
        );
        assert_eq!(
            nommer("\r\n\r\n  w3wp (PID 88)  \r\nautre ligne").as_deref(),
            Some("w3wp (PID 88)")
        );
        assert_eq!(nommer("httpd (PID 7)").as_deref(), Some("httpd (PID 7)"));
    }

    #[test]
    fn rien_de_lisible_ne_donne_pas_de_nom() {
        for vide in ["", "\r\n", "   \n  ", "(PID 4)", " (PID 4)", "\u{7}\u{0}"] {
            assert_eq!(nommer(vide), None, "{vide:?}");
        }
    }

    #[test]
    fn un_nom_est_nettoye_et_borne_avant_d_aller_dans_un_message() {
        let nom = nommer("mal\u{7}ware\u{1b}[31m (PID 9)").unwrap();
        assert!(!nom.chars().any(char::is_control), "{nom:?}");
        let long = "x".repeat(500);
        assert_eq!(nommer(&long).unwrap().chars().count(), LONGUEUR_MAX);
    }

    #[test]
    fn la_phrase_dit_l_occupant_ou_repli() {
        assert_eq!(
            par_qui(Some("caddy (PID 12)"), "par un autre programme"),
            "par caddy (PID 12)"
        );
        assert_eq!(par_qui(None, "par un autre programme"), "par un autre programme");
    }

    #[test]
    fn le_script_ne_porte_que_le_numero_du_port() {
        let s = script(443);
        assert!(s.contains("-LocalPort 443 "), "{s}");
        assert!(s.contains("-State Listen"));
        // Rien d'extérieur n'entre dans le script : même un port limite reste un nombre.
        assert!(script(u16::MAX).contains("-LocalPort 65535 "));
        assert!(script(0).contains("-LocalPort 0 "));
    }

    /// Le vrai Windows nomme le programme qui écoute : ici, ce test lui-même. À lancer à la main
    /// (`cargo test -- --ignored occupant`) : il démarre PowerShell.
    #[test]
    #[ignore = "démarre PowerShell et nomme le processus de test"]
    fn windows_nomme_le_programme_qui_ecoute() {
        let ecouteur = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let occupant = occupant_du_port(port).expect("Windows nomme l'occupant");
        println!("OCCUPANT du port {port} : {occupant}");
        assert!(
            occupant.ends_with(&format!("(PID {})", std::process::id())),
            "{occupant}"
        );
        drop(ecouteur);
        assert_eq!(occupant_du_port(port), None, "un port libre n'a pas d'occupant");
    }
}
