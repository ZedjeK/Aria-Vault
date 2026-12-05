//! Le relais HTTPS du coffre : il reçoit les clients en TLS sur le port 443 et relaie vers Vaultwarden, qui n'écoute
//! que sur `127.0.0.1` (ports de `docs/PORTS.md` du modèle). Un proxy HTTP/1.1, pas un tunnel : c'est lui qui donne à
//! Vaultwarden l'IP réelle de chaque client (voir `proxy`), sans quoi tous les clients partageraient l'IP 127.0.0.1
//! et la limite d'essais de mot de passe ne distinguerait plus personne.
//!
//! - **TLS** (`tls`) : TLS 1.2 et 1.3, HTTP/1.1 seulement, certificat remplaçable à chaud au renouvellement.
//! - **Proxy** (`proxy`) : en-têtes nettoyés, `X-Real-IP` écrasé, WebSocket, 502 si Vaultwarden ne répond pas.
//! - **Limites** : au plus [`CONNEXIONS_MAX`] connexions à la fois (les suivantes sont fermées aussitôt), poignée de
//!   main TLS en 10 s, en-têtes en 15 s, pas de délai d'écriture (pièces jointes, WebSockets).
//! - **Arrêt propre** : le relais cesse d'accepter, laisse 5 s aux requêtes en cours, puis ferme tout, WebSockets
//!   compris.
//! - **Rien dans les journaux par requête** : ni adresse, ni chemin.
//!
//! Seul IPv4 est écouté (`0.0.0.0`). Aucun port 80, aucune redirection : le coffre ne se joint qu'en HTTPS.

// Seul reste inutilisé en production : l'adresse d'écoute choisie par Windows, que les tests relisent (ils écoutent sur un port
// libre). Le service connaît le port : le 443.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "les tests relisent l'adresse d'écoute que Windows a choisie"
    )
)]

mod proxy;
mod tls;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;

use crate::certificat::Certificat;
use crate::occupant::{occupant_du_port, par_qui};
use proxy::Contexte;
use tls::Resolveur;

/// Le port du relais (`docs/PORTS.md`).
pub const PORT: u16 = 443;

/// Au plus autant de connexions à la fois ; au-delà, la connexion est fermée sans réponse.
pub const CONNEXIONS_MAX: usize = 256;

/// Pourquoi le relais ne démarre pas, ou ne prend pas ce certificat.
#[derive(Debug, thiserror::Error)]
pub enum ErreurRelais {
    /// `par` finit la phrase : « par caddy (PID 1234) », ou « par un autre programme » quand Windows ne dit pas lequel.
    #[error("le port {port} est déjà utilisé {par}")]
    PortOccupe { port: u16, par: String },
    #[error("le relais n'a pas pu écouter sur {adresse} : {source}")]
    Ecoute {
        adresse: SocketAddr,
        #[source]
        source: io::Error,
    },
    #[error("certificat refusé : {0}")]
    Certificat(&'static str),
}

/// Les temps du relais.
#[derive(Debug, Clone, Copy)]
pub struct Delais {
    /// Pour que le client finisse la poignée de main TLS.
    pub poignee_de_main: Duration,
    /// Pour que le client envoie les en-têtes de sa requête : contre les connexions qui les distillent au compte-gouttes.
    pub en_tetes: Duration,
    /// Pour que les requêtes en cours finissent à l'arrêt.
    pub arret_propre: Duration,
}

impl Default for Delais {
    fn default() -> Self {
        Self {
            poignee_de_main: Duration::from_secs(10),
            en_tetes: Duration::from_secs(15),
            arret_propre: Duration::from_secs(5),
        }
    }
}

/// Ce qu'il faut pour démarrer le relais.
#[derive(Debug, Clone, Copy)]
pub struct Configuration {
    /// Où écouter : `0.0.0.0:443`, sauf pour les tests.
    pub ecoute: SocketAddr,
    /// Où est Vaultwarden : `127.0.0.1` et son port.
    pub amont: SocketAddr,
    pub delais: Delais,
    pub connexions_max: usize,
}

impl Configuration {
    /// L'écoute du coffre : `0.0.0.0:443` vers Vaultwarden sur `127.0.0.1:<port_amont>`.
    pub const fn pour_le_coffre(port_amont: u16) -> Self {
        Self {
            ecoute: SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::UNSPECIFIED), PORT),
            amont: SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), port_amont),
            delais: Delais {
                poignee_de_main: Duration::from_secs(10),
                en_tetes: Duration::from_secs(15),
                arret_propre: Duration::from_secs(5),
            },
            connexions_max: CONNEXIONS_MAX,
        }
    }
}

/// Le relais en marche.
pub struct Relais {
    adresse: SocketAddr,
    resolveur: Arc<Resolveur>,
    arret: watch::Sender<bool>,
    tache: tokio::task::JoinHandle<()>,
}

impl Relais {
    /// Écoute et sert. Rend la main dès que le port est pris ; le relais travaille en tâche de fond.
    ///
    /// # Errors
    /// Le certificat ne se lit pas ou ne va pas avec sa clé ; le port est déjà pris ou refusé par Windows.
    pub async fn demarrer(
        configuration: Configuration,
        certificat: &Certificat,
    ) -> Result<Self, ErreurRelais> {
        let resolveur = Arc::new(Resolveur::new(certificat)?);
        let acceptation = TlsAcceptor::from(tls::configuration(Arc::clone(&resolveur))?);
        let ecouteur = match TcpListener::bind(configuration.ecoute).await {
            Ok(ecouteur) => ecouteur,
            Err(source) if source.kind() == io::ErrorKind::AddrInUse => {
                let port = configuration.ecoute.port();
                // Windows nomme le programme (une seconde ou deux) : seulement quand le port est pris, et hors du fil
                // des tâches asynchrones.
                let occupant = tokio::task::spawn_blocking(move || occupant_du_port(port))
                    .await
                    .ok()
                    .flatten();
                return Err(ErreurRelais::PortOccupe {
                    port,
                    par: par_qui(occupant.as_deref(), "par un autre programme"),
                });
            }
            Err(source) => {
                return Err(ErreurRelais::Ecoute {
                    adresse: configuration.ecoute,
                    source,
                });
            }
        };
        let adresse = ecouteur.local_addr().map_err(|source| ErreurRelais::Ecoute {
            adresse: configuration.ecoute,
            source,
        })?;
        let (arret, observateur) = watch::channel(false);
        let contexte = Arc::new(Contexte {
            client: proxy::client_amont(),
            amont: configuration.amont,
            arret: observateur.clone(),
        });
        let tache = tokio::spawn(servir(
            ecouteur,
            acceptation,
            contexte,
            observateur,
            Arc::new(Semaphore::new(configuration.connexions_max)),
            configuration.delais,
        ));
        Ok(Self {
            adresse,
            resolveur,
            arret,
            tache,
        })
    }

    /// L'adresse d'écoute (utile quand le port a été choisi par Windows, dans les tests).
    pub const fn adresse(&self) -> SocketAddr {
        self.adresse
    }

    /// Les nouvelles connexions prendront ce certificat ; celles qui sont ouvertes gardent l'ancien. Si le nouveau
    /// est refusé, l'ancien reste servi.
    ///
    /// # Errors
    /// Le certificat ne se lit pas ou ne va pas avec sa clé.
    pub fn remplacer_le_certificat(&self, certificat: &Certificat) -> Result<(), ErreurRelais> {
        self.resolveur.remplacer(certificat)
    }

    /// Vrai tant que le relais sert (faux s'il s'est arrêté de lui-même).
    pub fn est_actif(&self) -> bool {
        !self.tache.is_finished()
    }

    /// Arrête le relais : plus de nouvelle connexion, le délai d'arrêt propre aux requêtes en cours, puis tout est
    /// fermé. Le port est libre au retour.
    pub async fn arreter(self) {
        // Si le récepteur est déjà parti, le relais est déjà arrêté.
        let _ = self.arret.send(true);
        // Une tâche qui a paniqué est de toute façon arrêtée.
        let _ = self.tache.await;
    }
}

/// La boucle d'acceptation, jusqu'à l'arrêt, puis l'arrêt propre des connexions.
async fn servir(
    ecouteur: TcpListener,
    acceptation: TlsAcceptor,
    contexte: Arc<Contexte>,
    mut arret: watch::Receiver<bool>,
    limite: Arc<Semaphore>,
    delais: Delais,
) {
    let mut connexions = JoinSet::new();
    loop {
        tokio::select! {
            () = proxy::arret_demande(&mut arret) => break,
            accepte = ecouteur.accept() => match accepte {
                Ok((flux, pair)) => {
                    // Plus de place : la connexion est fermée sans un mot, sans bloquer les autres.
                    let Ok(permis) = Arc::clone(&limite).try_acquire_owned() else { continue };
                    connexions.spawn(connexion(
                        flux,
                        pair,
                        acceptation.clone(),
                        Arc::clone(&contexte),
                        arret.clone(),
                        delais,
                        permis,
                    ));
                }
                // Trop de fichiers ouverts, ou une connexion coupée avant d'être prise : on réessaie sans boucler.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            },
        }
        // Les connexions finies libèrent leur place dans le JoinSet.
        while connexions.try_join_next().is_some() {}
    }
    // Plus de nouvelle connexion : le port est rendu.
    drop(ecouteur);
    let fin = tokio::time::timeout(delais.arret_propre, async {
        while connexions.join_next().await.is_some() {}
    })
    .await;
    if fin.is_err() {
        connexions.shutdown().await;
    }
}

/// Une connexion : poignée de main TLS, puis HTTP/1.1 jusqu'à ce qu'elle finisse ou que le relais s'arrête.
async fn connexion(
    flux: TcpStream,
    pair: SocketAddr,
    acceptation: TlsAcceptor,
    contexte: Arc<Contexte>,
    mut arret: watch::Receiver<bool>,
    delais: Delais,
    _permis: OwnedSemaphorePermit,
) {
    // Un réglage qui échoue ne change que la latence.
    let _ = flux.set_nodelay(true);
    let Ok(Ok(flux)) = tokio::time::timeout(delais.poignee_de_main, acceptation.accept(flux)).await else {
        return;
    };
    let service = service_fn(move |requete| proxy::relayer(requete, Arc::clone(&contexte), pair));
    let mut http = std::pin::pin!(
        http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(delais.en_tetes)
            .max_headers(100)
            .keep_alive(true)
            .serve_connection(TokioIo::new(flux), service)
            .with_upgrades()
    );
    tokio::select! {
        // La fin de la connexion, ou une erreur du client : rien à dire de plus.
        _ = http.as_mut() => {}
        () = proxy::arret_demande(&mut arret) => {
            http.as_mut().graceful_shutdown();
            let _ = http.await;
        }
    }
}

#[cfg(test)]
mod tests;
