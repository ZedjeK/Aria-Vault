//! Le certificat HTTPS du coffre : Let's Encrypt par DNS-01, rangé avec sa clé, renouvelé avant la fin.
//!
//! - **Émettre** ([`emettre`]) : l'autorité donne la valeur du défi, le fournisseur DNS pose le TXT
//!   `_acme-challenge`, l'autorité valide, le TXT est retiré. **Le TXT est retiré dans tous les cas** une fois posé :
//!   si la validation échoue, ou si le certificat est reçu. Un retrait qui échoue est dit (il reste un TXT à
//!   supprimer à la main), jamais tu.
//! - **Ranger** ([`stockage`]) : la chaîne et la clé privée dans un seul secret DPAPI, `tls-certificat`, écrit d'un
//!   coup : une coupure en plein enregistrement ne laisse jamais une chaîne qui ne va pas avec sa clé.
//! - **Renouveler** : à 30 jours de la fin, ou si le domaine a changé, ou si rien ne se lit. La règle est celle du
//!   service du coffre (`coffre::InfoCertificat`), qui renouvelle ; `stockage::AVANT_FIN` en donne la durée.
//! - **Une tentative par appel.** Let's Encrypt limite les validations ratées (5 par heure et par nom) : refaire en
//!   boucle une émission qui échoue la ferait refuser pour une heure. C'est à l'appelant de réessayer plus tard.
//!
//! L'appelant ne doit pas abandonner [`emettre`] en route (laisser tomber la future) entre la pose et le retrait du
//! TXT : le retrait ne se fait pas à l'abandon. Le service du certificat l'attend toujours jusqu'au bout.
//!
//! Le client ACME est `instant-acme` avec `ring` (module `acme`) ; il n'est essayé qu'avec un domaine et un
//! fournisseur réels, sur l'environnement de test de Let's Encrypt.

pub mod acme;
pub mod der;
pub mod stockage;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::dns::{Dns, ErreurDns, Pose};

/// Un certificat reçu : la chaîne (feuille puis intermédiaires) et la clé privée, en PEM.
#[derive(Clone, PartialEq, Eq)]
pub struct Certificat {
    pub chaine_pem: String,
    cle_pem: String,
}

impl Certificat {
    pub const fn nouveau(chaine_pem: String, cle_pem: String) -> Self {
        Self { chaine_pem, cle_pem }
    }

    /// La clé privée, en PEM : à donner à rustls, jamais à un journal ni à un message.
    pub fn cle_pem(&self) -> &str {
        &self.cle_pem
    }
}

impl fmt::Debug for Certificat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Certificat")
            .field("chaine_pem", &format_args!("{} octets", self.chaine_pem.len()))
            .field("cle_pem", &"<secrète>")
            .finish()
    }
}

/// Pourquoi un certificat n'a pas été obtenu ou rangé. Jamais de secret ni de clé dedans.
#[derive(Debug, thiserror::Error)]
pub enum ErreurCertificat {
    #[error("l'accord d'abonné de Let's Encrypt n'a pas été accepté : aucun compte n'est créé")]
    CguRefusees,
    #[error("Let's Encrypt : {0}")]
    Acme(String),
    #[error(transparent)]
    Dns(#[from] ErreurDns),
    #[error("la tâche du fournisseur DNS s'est interrompue ({0})")]
    Tache(String),
    #[error("certificat illisible : {0}")]
    Illisible(&'static str),
    #[error(transparent)]
    Socle(#[from] aria_coeur::Erreur),
    /// La validation a échoué **et** le TXT n'a pas pu être retiré.
    #[error("{cause} ; de plus, {residu}")]
    AvecResidu { cause: String, residu: String },
}

/// Ce que l'autorité de certification fait d'un défi DNS-01, dans l'ordre : donner la valeur à publier, puis valider
/// une fois qu'elle l'est et rendre le certificat.
pub trait Autorite {
    /// Ouvre la commande et rend la valeur du TXT `_acme-challenge` à publier.
    async fn valeur_du_defi(&mut self) -> Result<String, ErreurCertificat>;

    /// Dit à l'autorité que le TXT est publié, attend sa vérification, finalise la commande et rend le certificat.
    async fn valider(&mut self) -> Result<Certificat, ErreurCertificat>;
}

/// Les réglages d'une émission.
#[derive(Debug, Clone, Copy)]
pub struct Politique {
    /// L'attente entre la pose du TXT et la demande de vérification : le temps que les serveurs DNS du fournisseur
    /// le servent.
    pub propagation: Duration,
}

impl Default for Politique {
    fn default() -> Self {
        Self {
            propagation: Duration::from_secs(30),
        }
    }
}

/// Un certificat obtenu, et ce qui reste à dire à l'utilisateur.
#[derive(Debug)]
pub struct Emission {
    pub certificat: Certificat,
    /// Par exemple : le TXT n'a pas pu être retiré.
    pub avertissements: Vec<String>,
}

/// Une opération du fournisseur DNS, qui bloque : elle passe par un fil à part pour ne pas figer le runtime.
async fn en_fil<T: Send + 'static>(
    travail: impl FnOnce() -> Result<T, ErreurDns> + Send + 'static,
) -> Result<T, ErreurCertificat> {
    tokio::task::spawn_blocking(travail)
        .await
        .map_err(|e| ErreurCertificat::Tache(e.to_string()))?
        .map_err(ErreurCertificat::from)
}

/// Obtient un certificat pour `domaine`. Voir le module : le TXT posé est retiré dans tous les cas.
///
/// # Errors
/// La valeur du défi ne vient pas, le fournisseur DNS refuse de poser le TXT (rien n'est alors à retirer), ou la
/// validation échoue (le TXT est retiré quand même).
pub async fn emettre(
    autorite: &mut impl Autorite,
    dns: &Arc<dyn Dns>,
    domaine: &str,
    politique: &Politique,
) -> Result<Emission, ErreurCertificat> {
    let valeur = autorite.valeur_du_defi().await?;
    let pose: Pose = {
        let (dns, domaine) = (Arc::clone(dns), domaine.to_owned());
        en_fil(move || dns.poser_txt(&domaine, &valeur)).await?
    };
    tokio::time::sleep(politique.propagation).await;
    let resultat = autorite.valider().await;
    let retrait = {
        let (dns, pose) = (Arc::clone(dns), pose);
        en_fil(move || dns.retirer_txt(&pose)).await
    };
    match (resultat, retrait) {
        (Ok(certificat), Ok(())) => Ok(Emission {
            certificat,
            avertissements: Vec::new(),
        }),
        (Ok(certificat), Err(e)) => Ok(Emission {
            certificat,
            avertissements: vec![residu(&e)],
        }),
        (Err(cause), Ok(())) => Err(cause),
        (Err(cause), Err(e)) => Err(ErreurCertificat::AvecResidu {
            cause: cause.to_string(),
            residu: residu(&e),
        }),
    }
}

fn residu(erreur: &ErreurCertificat) -> String {
    format!(
        "l'enregistrement TXT _acme-challenge n'a pas pu être retiré ({erreur}) : à supprimer chez le fournisseur DNS"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::time::Instant;

    /// Une autorité imitée : ce qu'elle répond, et ce qu'on lui a demandé.
    struct Fausse {
        valeur: Result<String, ()>,
        verdict: Result<(), ()>,
        appels: Arc<Mutex<Vec<String>>>,
    }

    impl Fausse {
        fn qui_reussit(appels: &Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                valeur: Ok("valeur-du-defi".to_owned()),
                verdict: Ok(()),
                appels: Arc::clone(appels),
            }
        }
    }

    impl Autorite for Fausse {
        async fn valeur_du_defi(&mut self) -> Result<String, ErreurCertificat> {
            self.appels.lock().unwrap().push("autorite:valeur".to_owned());
            self.valeur
                .clone()
                .map_err(|()| ErreurCertificat::Acme("commande refusée".to_owned()))
        }
        async fn valider(&mut self) -> Result<Certificat, ErreurCertificat> {
            self.appels.lock().unwrap().push("autorite:valider".to_owned());
            self.verdict
                .map(|()| Certificat::nouveau("CHAINE".to_owned(), "CLE-SECRETE".to_owned()))
                .map_err(|()| ErreurCertificat::Acme("le défi n'a pas été validé".to_owned()))
        }
    }

    /// Un fournisseur DNS imité.
    struct FauxDns {
        poser_ok: bool,
        retirer_ok: bool,
        appels: Arc<Mutex<Vec<String>>>,
    }

    impl Dns for FauxDns {
        fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns> {
            self.appels
                .lock()
                .unwrap()
                .push(format!("dns:poser {domaine} {valeur}"));
            if self.poser_ok {
                Ok(Pose {
                    zone: "zone".to_owned(),
                    id: "enreg".to_owned(),
                })
            } else {
                Err(ErreurDns::Refus {
                    fournisseur: "Faux",
                    statut: 403,
                    detail: String::new(),
                })
            }
        }
        fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns> {
            self.appels
                .lock()
                .unwrap()
                .push(format!("dns:retirer {}/{}", pose.zone, pose.id));
            if self.retirer_ok {
                Ok(())
            } else {
                Err(ErreurDns::Refus {
                    fournisseur: "Faux",
                    statut: 500,
                    detail: String::new(),
                })
            }
        }
        // Le certificat ne touche jamais à l'enregistrement A du domaine : ce faux le refuse s'il y est poussé.
        fn lire_a(&self, _domaine: &str) -> Result<Option<std::net::Ipv4Addr>, ErreurDns> {
            Err(ErreurDns::Reponse {
                fournisseur: "Faux",
                quoi: "le certificat ne lit pas l'adresse",
            })
        }
        fn publier_a(&self, _domaine: &str, _ip: std::net::Ipv4Addr) -> Result<(), ErreurDns> {
            Err(ErreurDns::Reponse {
                fournisseur: "Faux",
                quoi: "le certificat ne publie pas l'adresse",
            })
        }
    }

    fn dns(poser_ok: bool, retirer_ok: bool, appels: &Arc<Mutex<Vec<String>>>) -> Arc<dyn Dns> {
        Arc::new(FauxDns {
            poser_ok,
            retirer_ok,
            appels: Arc::clone(appels),
        })
    }

    fn appels() -> Arc<Mutex<Vec<String>>> {
        Arc::new(Mutex::new(Vec::new()))
    }

    fn politique_courte() -> Politique {
        Politique {
            propagation: Duration::from_secs(45),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn le_txt_est_pose_attendu_valide_puis_retire() {
        let journal = appels();
        let debut = Instant::now();
        let emission = emettre(
            &mut Fausse::qui_reussit(&journal),
            &dns(true, true, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap();
        assert_eq!(emission.certificat.chaine_pem, "CHAINE");
        assert!(emission.avertissements.is_empty());
        assert_eq!(
            *journal.lock().unwrap(),
            [
                "autorite:valeur",
                "dns:poser vault.exemple.fr valeur-du-defi",
                "autorite:valider",
                "dns:retirer zone/enreg"
            ]
        );
        assert!(
            debut.elapsed() >= Duration::from_secs(45),
            "la propagation a été attendue"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn si_la_validation_echoue_le_txt_est_retire_quand_meme() {
        let journal = appels();
        let mut autorite = Fausse {
            verdict: Err(()),
            ..Fausse::qui_reussit(&journal)
        };
        let erreur = emettre(
            &mut autorite,
            &dns(true, true, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap_err();
        assert!(matches!(erreur, ErreurCertificat::Acme(_)), "{erreur}");
        assert_eq!(
            journal.lock().unwrap().last().map(String::as_str),
            Some("dns:retirer zone/enreg")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn si_le_dns_refuse_de_poser_rien_n_est_valide_ni_retire() {
        let journal = appels();
        let erreur = emettre(
            &mut Fausse::qui_reussit(&journal),
            &dns(false, true, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap_err();
        assert!(matches!(erreur, ErreurCertificat::Dns(_)), "{erreur}");
        assert_eq!(
            journal.lock().unwrap().len(),
            2,
            "valeur du défi, tentative de pose, rien d'autre"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sans_valeur_du_defi_le_dns_n_est_pas_appele() {
        let journal = appels();
        let mut autorite = Fausse {
            valeur: Err(()),
            ..Fausse::qui_reussit(&journal)
        };
        let erreur = emettre(
            &mut autorite,
            &dns(true, true, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap_err();
        assert!(matches!(erreur, ErreurCertificat::Acme(_)));
        assert_eq!(*journal.lock().unwrap(), ["autorite:valeur"]);
    }

    #[tokio::test(start_paused = true)]
    async fn un_retrait_rate_apres_un_certificat_obtenu_est_dit() {
        let journal = appels();
        let emission = emettre(
            &mut Fausse::qui_reussit(&journal),
            &dns(true, false, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap();
        assert_eq!(
            emission.certificat.chaine_pem, "CHAINE",
            "le certificat est rendu malgré tout"
        );
        assert_eq!(emission.avertissements.len(), 1);
        assert!(
            emission.avertissements[0].contains("_acme-challenge")
                && emission.avertissements[0].contains("à supprimer")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn une_validation_et_un_retrait_rates_sont_dits_ensemble() {
        let journal = appels();
        let mut autorite = Fausse {
            verdict: Err(()),
            ..Fausse::qui_reussit(&journal)
        };
        let erreur = emettre(
            &mut autorite,
            &dns(true, false, &journal),
            "vault.exemple.fr",
            &politique_courte(),
        )
        .await
        .unwrap_err();
        assert!(matches!(erreur, ErreurCertificat::AvecResidu { .. }), "{erreur}");
        let texte = erreur.to_string();
        assert!(
            texte.contains("n'a pas été validé") && texte.contains("à supprimer"),
            "{texte}"
        );
    }

    #[test]
    fn le_debug_d_un_certificat_ne_montre_pas_la_cle() {
        let certificat = Certificat::nouveau("CHAINE".to_owned(), "CLE-TRES-SECRETE".to_owned());
        let texte = format!("{certificat:?}");
        // Message fixe : si le `Debug` laissait voir la clé, l'échec ne doit pas la recopier dans le journal des tests.
        assert!(
            !texte.contains("TRES-SECRETE"),
            "le Debug d'un certificat laisse voir la clé privée"
        );
        assert!(
            texte.contains("<secrète>"),
            "le Debug d'un certificat ne dit pas que la clé est secrète"
        );
        assert_eq!(certificat.cle_pem(), "CLE-TRES-SECRETE");
    }

    #[test]
    fn la_propagation_par_defaut_laisse_le_temps_aux_serveurs() {
        assert_eq!(Politique::default().propagation, Duration::from_secs(30));
    }

    #[test]
    fn les_erreurs_ne_disent_que_ce_qu_il_faut() {
        assert_eq!(
            ErreurCertificat::CguRefusees.to_string(),
            "l'accord d'abonné de Let's Encrypt n'a pas été accepté : aucun compte n'est créé"
        );
        assert_eq!(
            ErreurCertificat::Acme("trop de demandes".to_owned()).to_string(),
            "Let's Encrypt : trop de demandes"
        );
    }
}
