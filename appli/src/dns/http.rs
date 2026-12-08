//! Le client HTTP des fournisseurs DNS, réduit à ce dont ils ont besoin : une requête, une réponse en texte.
//!
//! Deux raisons de passer par un trait : les fournisseurs se testent sans réseau, et **aucune erreur ne cite l'URL**.
//! DuckDNS reçoit son jeton dans l'adresse de la requête ; une erreur qui la recopie le met dans un journal (la
//! 0.8.x l'a fait). Ici, une erreur ne dit que sa catégorie.
//!
//! L'implémentation réelle est le client HTTPS du socle (`aria_coeur::http`) : SChannel et proxy de Windows, comme
//! les mises à jour.

use std::time::Duration;

use aria_coeur::http::{self as socle, ureq};

/// Le temps total laissé à une requête.
const DELAI: Duration = Duration::from_secs(30);
/// Le temps laissé pour se connecter.
const DELAI_CONNEXION: Duration = Duration::from_secs(10);
/// Une réponse plus grosse n'est pas celle d'une API de DNS.
const TAILLE_MAX: u64 = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Methode {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Methode {
    /// Le nom de la méthode HTTP, en majuscules : celui que la signature d'OVHcloud recopie.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// Une requête. `corps` est du JSON, envoyé tel quel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requete {
    pub methode: Methode,
    pub url: String,
    pub entetes: Vec<(String, String)>,
    pub corps: Option<String>,
}

/// Une réponse, quel que soit son statut : un refus du fournisseur (401, 404, 429…) est une réponse, pas une erreur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reponse {
    pub statut: u16,
    pub corps: String,
}

/// Pourquoi une requête n'a pas de réponse. Jamais l'URL, jamais un en-tête.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErreurHttp {
    #[error("connexion impossible")]
    Connexion,
    #[error("délai dépassé")]
    Delai,
    #[error("réponse illisible")]
    Reponse,
}

pub trait Http: Send + Sync {
    /// Envoie la requête et rend la réponse.
    ///
    /// # Errors
    /// Pas de connexion, délai dépassé, ou réponse qui ne se lit pas : sans détail, pour ne rien citer de la requête.
    fn envoyer(&self, requete: &Requete) -> Result<Reponse, ErreurHttp>;
}

/// `ureq`, avec le TLS de Windows et son proxy.
pub struct Ureq {
    agent: ureq::Agent,
}

impl Ureq {
    pub fn new() -> Self {
        // La configuration du socle : HTTPS seulement, TLS et certificats de Windows, proxy de Windows. Construire un
        // client ici, sans ce choix du TLS, faisait paniquer la 0.9.0 à sa première requête.
        Self::depuis(socle::configuration())
    }

    fn depuis(configuration: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>) -> Self {
        let agent = configuration
            .timeout_global(Some(DELAI))
            .timeout_connect(Some(DELAI_CONNEXION))
            // Un 4xx ou un 5xx est la réponse du fournisseur : on la lit.
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent }
    }

    /// Les tests parlent en HTTP à un faux serveur local : tout le reste est la configuration livrée.
    #[cfg(test)]
    fn pour_un_serveur_local() -> Self {
        Self::depuis(socle::configuration().https_only(false))
    }
}

impl Default for Ureq {
    fn default() -> Self {
        Self::new()
    }
}

/// Une erreur de `ureq`, ramenée à sa catégorie : son texte peut citer l'URL.
fn categorie(erreur: &ureq::Error) -> ErreurHttp {
    match erreur {
        ureq::Error::Timeout(_) => ErreurHttp::Delai,
        _ => ErreurHttp::Connexion,
    }
}

impl Http for Ureq {
    fn envoyer(&self, requete: &Requete) -> Result<Reponse, ErreurHttp> {
        let mut construction = ureq::http::Request::builder()
            .method(requete.methode.nom())
            .uri(requete.url.as_str());
        for (nom, valeur) in &requete.entetes {
            construction = construction.header(nom.as_str(), valeur.as_str());
        }
        let reponse = match &requete.corps {
            Some(corps) => {
                let envoi = construction
                    .body(corps.clone())
                    .map_err(|_| ErreurHttp::Connexion)?;
                self.agent.run(envoi)
            }
            None => {
                let envoi = construction.body(()).map_err(|_| ErreurHttp::Connexion)?;
                self.agent.run(envoi)
            }
        }
        .map_err(|e| categorie(&e))?;
        let statut = reponse.status().as_u16();
        let corps = reponse
            .into_body()
            .with_config()
            .limit(TAILLE_MAX)
            .read_to_string()
            .map_err(|_| ErreurHttp::Reponse)?;
        Ok(Reponse { statut, corps })
    }
}

/// Un faux client pour les tests des fournisseurs : des réponses prévues d'avance, et la mémoire des requêtes.
#[cfg(test)]
pub mod faux {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::{ErreurHttp, Http, Reponse, Requete};

    pub struct Faux {
        reponses: Mutex<VecDeque<Result<Reponse, ErreurHttp>>>,
        vues: Mutex<Vec<Requete>>,
    }

    impl Faux {
        pub fn new(reponses: Vec<Result<Reponse, ErreurHttp>>) -> Self {
            Self {
                reponses: Mutex::new(reponses.into()),
                vues: Mutex::new(Vec::new()),
            }
        }

        /// Les requêtes reçues, dans l'ordre.
        pub fn requetes(&self) -> Vec<Requete> {
            self.vues.lock().unwrap().clone()
        }
    }

    /// Une réponse 200 avec ce corps.
    pub fn ok(corps: &str) -> Result<Reponse, ErreurHttp> {
        statut(200, corps)
    }

    pub fn statut(statut: u16, corps: &str) -> Result<Reponse, ErreurHttp> {
        Ok(Reponse {
            statut,
            corps: corps.to_owned(),
        })
    }

    impl Http for Faux {
        fn envoyer(&self, requete: &Requete) -> Result<Reponse, ErreurHttp> {
            self.vues.lock().unwrap().push(requete.clone());
            self.reponses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Err(ErreurHttp::Connexion))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener};
    use std::thread;

    /// Un serveur qui lit une requête, la garde, répond `reponse` et s'arrête.
    fn serveur_unique(reponse: &'static str) -> (u16, thread::JoinHandle<String>) {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let fil = thread::spawn(move || {
            let (mut flux, _) = ecouteur.accept().unwrap();
            let mut recu = Vec::new();
            let mut tampon = [0_u8; 1024];
            loop {
                let n = flux.read(&mut tampon).unwrap();
                recu.extend_from_slice(&tampon[..n]);
                let texte = String::from_utf8_lossy(&recu).into_owned();
                if let Some((entete, corps)) = texte.split_once("\r\n\r\n") {
                    let attendu = entete
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().to_owned())
                        })
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    if corps.len() >= attendu {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            flux.write_all(reponse.as_bytes()).unwrap();
            String::from_utf8_lossy(&recu).into_owned()
        });
        (port, fil)
    }

    fn requete(port: u16, methode: Methode, corps: Option<&str>) -> Requete {
        Requete {
            methode,
            url: format!("http://127.0.0.1:{port}/api/essai?jeton=SECRET-DANS-L-URL"),
            entetes: vec![("Authorization".to_owned(), "Bearer SECRET-EN-ENTETE".to_owned())],
            corps: corps.map(str::to_owned),
        }
    }

    #[test]
    fn une_requete_avec_corps_part_telle_quelle_et_la_reponse_revient() {
        let (port, fil) =
            serveur_unique("HTTP/1.1 201 Created\r\nContent-Length: 5\r\nConnection: close\r\n\r\nvoila");
        let reponse = Ureq::pour_un_serveur_local()
            .envoyer(&requete(port, Methode::Patch, Some(r#"[{"a":1}]"#)))
            .unwrap();
        assert_eq!(
            reponse,
            Reponse {
                statut: 201,
                corps: "voila".to_owned()
            }
        );
        let recu = fil.join().unwrap();
        assert!(
            recu.starts_with("PATCH /api/essai?jeton=SECRET-DANS-L-URL HTTP/1.1"),
            "{recu}"
        );
        assert!(
            recu.to_ascii_lowercase()
                .contains("authorization: bearer secret-en-entete"),
            "{recu}"
        );
        assert!(recu.ends_with(r#"[{"a":1}]"#), "{recu}");
    }

    #[test]
    fn le_client_livre_refuse_le_http_en_clair() {
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let requete = Requete {
            methode: Methode::Get,
            url: format!("http://127.0.0.1:{port}/"),
            entetes: Vec::new(),
            corps: None,
        };
        assert!(Ureq::new().envoyer(&requete).is_err());
        // Rien n'est même parti vers le serveur.
        ecouteur.set_nonblocking(true).unwrap();
        assert!(ecouteur.accept().is_err());
    }

    #[test]
    fn une_requete_https_donne_une_erreur_et_ne_fait_pas_paniquer_l_appli() {
        // `ureq` n'a que `native-tls` dans l'exe : sans fournisseur choisi, il cherche `rustls` et panique (la 0.9.0
        // s'arrêtait ainsi à la première demande de certificat). Ici, un serveur qui accepte puis ferme, sans TLS.
        let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = ecouteur.local_addr().unwrap().port();
        let fil = thread::spawn(move || drop(ecouteur.accept()));
        let requete = Requete {
            methode: Methode::Get,
            url: format!("https://127.0.0.1:{port}/"),
            entetes: Vec::new(),
            corps: None,
        };
        let erreur = Ureq::new().envoyer(&requete).unwrap_err();
        assert_eq!(erreur, ErreurHttp::Connexion);
        fil.join().unwrap();
    }

    #[test]
    fn une_requete_sans_corps_part_sans_corps() {
        let (port, fil) =
            serveur_unique("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK");
        let reponse = Ureq::pour_un_serveur_local()
            .envoyer(&requete(port, Methode::Delete, None))
            .unwrap();
        assert_eq!(reponse.corps, "OK");
        assert!(fil.join().unwrap().starts_with("DELETE /api/essai"));
    }

    #[test]
    fn un_refus_du_fournisseur_est_une_reponse_pas_une_erreur() {
        let (port, fil) =
            serveur_unique("HTTP/1.1 403 Forbidden\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope");
        let reponse = Ureq::pour_un_serveur_local()
            .envoyer(&requete(port, Methode::Get, None))
            .unwrap();
        fil.join().unwrap();
        assert_eq!((reponse.statut, reponse.corps.as_str()), (403, "nope"));
    }

    #[test]
    fn une_connexion_refusee_ne_cite_ni_l_url_ni_l_entete() {
        // Un port qui vient d'être libéré : rien n'y écoute.
        let port = {
            let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            ecouteur.local_addr().unwrap().port()
        };
        let erreur = Ureq::pour_un_serveur_local()
            .envoyer(&requete(port, Methode::Get, None))
            .unwrap_err();
        assert_eq!(erreur, ErreurHttp::Connexion);
        let texte = format!("{erreur} {erreur:?}");
        assert!(
            !texte.contains("SECRET") && !texte.contains("127.0.0.1"),
            "{texte}"
        );
    }

    #[test]
    fn une_adresse_invalide_ne_cite_pas_l_adresse() {
        let mauvaise = Requete {
            methode: Methode::Get,
            url: "pas une adresse SECRET-DANS-L-URL".to_owned(),
            entetes: Vec::new(),
            corps: None,
        };
        let erreur = Ureq::new().envoyer(&mauvaise).unwrap_err();
        assert!(!format!("{erreur} {erreur:?}").contains("SECRET"));
    }

    #[test]
    fn les_noms_de_methodes() {
        assert_eq!(
            [
                Methode::Get,
                Methode::Post,
                Methode::Put,
                Methode::Patch,
                Methode::Delete
            ]
            .map(Methode::nom),
            ["GET", "POST", "PUT", "PATCH", "DELETE"]
        );
    }
}
