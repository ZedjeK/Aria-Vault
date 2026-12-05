//! Empêcher Windows de se mettre en veille tout seul pendant que le coffre est servi.
//!
//! Sans cela, le PC dort et le téléphone ne trouve plus le coffre. L'écran peut toujours s'éteindre, et une mise en
//! veille demandée (menu Démarrer, capot fermé) reste possible : seul le délai d'inactivité est tenu en échec
//! (`ES_SYSTEM_REQUIRED`).
//!
//! L'état d'exécution que Windows tient est **propre à un fil** (`SetThreadExecutionState`) : il est posé par un fil
//! de l'appli qui ne fait rien d'autre, et qui le lâche quand on le lui demande, ou quand l'appli se termine.

use std::sync::Mutex;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

/// Le fil qui tient la veille en échec, et le moyen de le libérer.
struct Garde {
    liberer: mpsc::Sender<()>,
    fil: JoinHandle<()>,
}

/// Il y a au plus une garde. Un verrou empoisonné ne change rien : on reprend l'état tel quel.
static GARDE: Mutex<Option<Garde>> = Mutex::new(None);

/// Empêche (`true`) ou autorise de nouveau (`false`) la mise en veille. Répéter la même valeur ne fait rien.
///
/// # Errors
/// Windows a refusé de tenir la veille en échec.
pub fn regler(empecher: bool) -> Result<(), String> {
    let mut garde = GARDE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match (empecher, garde.is_some()) {
        (true, false) => {
            *garde = Some(garder()?);
        }
        (false, true) => {
            if let Some(ancienne) = garde.take() {
                ancienne.liberer();
            }
        }
        _ => {}
    }
    Ok(())
}

/// La mise en veille est-elle actuellement empêchée ? (Les tests seuls la lisent : l'appli n'en a pas besoin.)
#[cfg(test)]
fn actif() -> bool {
    GARDE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
}

impl Garde {
    fn liberer(self) {
        // Le fil attend ce message, ou la fermeture du canal : dans les deux cas il lâche la veille puis se termine.
        let _ = self.liberer.send(());
        // Un fil qui a paniqué n'a plus rien à lâcher : Windows a repris l'état avec lui.
        let _ = self.fil.join();
    }
}

fn garder() -> Result<Garde, String> {
    let (pret_emetteur, pret_recepteur) = mpsc::channel::<Result<(), String>>();
    let (liberer, a_liberer) = mpsc::channel::<()>();
    let fil = thread::Builder::new()
        .name("eveil".to_owned())
        .spawn(move || {
            let accepte = systeme::empecher_la_veille();
            // Personne n'attend plus la réponse : l'appelant est parti, il n'y a rien à lui dire.
            let _ = pret_emetteur.send(if accepte {
                Ok(())
            } else {
                Err("Windows a refusé d'empêcher la mise en veille".to_owned())
            });
            if accepte {
                // Une erreur de réception veut dire que la garde a disparu : même geste, on lâche.
                let _ = a_liberer.recv();
                systeme::autoriser_la_veille();
            }
        })
        .map_err(|e| format!("le fil qui garde le PC éveillé n'a pas pu démarrer : {e}"))?;
    match pret_recepteur.recv() {
        Ok(Ok(())) => Ok(Garde { liberer, fil }),
        Ok(Err(message)) => {
            let _ = fil.join();
            Err(message)
        }
        Err(_) => Err("le fil qui garde le PC éveillé s'est arrêté sans répondre".to_owned()),
    }
}

#[cfg(windows)]
mod systeme {
    use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};

    /// `true` si Windows a accepté.
    pub fn empecher_la_veille() -> bool {
        // SAFETY : l'appel ne prend que des drapeaux et agit sur le fil qui l'appelle ; aucun pointeur.
        #[allow(unsafe_code)]
        let avant = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        avant.0 != 0
    }

    pub fn autoriser_la_veille() {
        // SAFETY : comme ci-dessus ; `ES_CONTINUOUS` seul remet l'état du fil à zéro.
        #[allow(unsafe_code)]
        let _ = unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(not(windows))]
mod systeme {
    /// Ailleurs que sous Windows, il n'y a rien à tenir : la demande est acceptée sans effet.
    pub const fn empecher_la_veille() -> bool {
        true
    }

    pub const fn autoriser_la_veille() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    // Un seul test : la garde est un état global, des tests en parallèle se marcheraient dessus.
    #[test]
    fn la_veille_se_tient_et_se_lache_sans_se_repeter() {
        assert!(!actif());
        regler(true).unwrap();
        assert!(actif());
        regler(true).unwrap();
        assert!(actif(), "répéter la demande ne change rien");
        regler(false).unwrap();
        assert!(!actif());
        regler(false).unwrap();
        assert!(!actif(), "lâcher deux fois ne change rien");
        regler(true).unwrap();
        assert!(actif(), "on peut la reprendre après l'avoir lâchée");
        regler(false).unwrap();
        assert!(!actif());
    }
}
