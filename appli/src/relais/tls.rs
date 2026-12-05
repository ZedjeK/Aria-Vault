//! Le TLS du relais : `rustls` avec `ring`, TLS 1.2 et 1.3, HTTP/1.1 seulement.
//!
//! Le certificat est servi par un [`Resolveur`] qui se remplace à chaud : au renouvellement, les nouvelles connexions
//! prennent le nouveau certificat, celles qui sont ouvertes finissent avec l'ancien, sans redémarrer le relais.
//!
//! **HTTP/1.1 seulement** (décision du 2026-12-05) : la 0.8.x offrait aussi HTTP/2, dont le gain est faible sur un
//! réseau local et dont le multiplexage a eu des failles de déni de service ; le WebSocket des notifications de
//! Vaultwarden passe par HTTP/1.1. Un client qui n'offre que `h2` est refusé à la poignée de main.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use rustls::crypto::CryptoProvider;
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, version};

use super::ErreurRelais;
use crate::certificat::Certificat;
use crate::certificat::der::blocs_pem;

/// Le seul protocole d'application offert.
const ALPN: &[u8] = b"http/1.1";

/// Le fournisseur de crypto : `ring`, sans `aws-lc-rs` (décision du 2026-12-05). `rustls` le marque déprécié parce
/// qu'il n'offre pas le post-quantique ; les clients se replient sur un échange classique, qui fonctionne.
#[allow(deprecated, reason = "ring, sans post-quantique : décision du 2026-12-05")]
pub(super) fn fournisseur() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Le certificat servi, remplaçable.
pub struct Resolveur {
    courant: RwLock<Arc<CertifiedKey>>,
}

impl fmt::Debug for Resolveur {
    // Jamais le contenu : il tient la clé privée.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolveur").finish_non_exhaustive()
    }
}

impl Resolveur {
    /// Un résolveur qui sert ce certificat.
    ///
    /// # Errors
    /// Le certificat ou la clé ne se lisent pas, ou ne vont pas ensemble.
    pub fn new(certificat: &Certificat) -> Result<Self, ErreurRelais> {
        Ok(Self {
            courant: RwLock::new(certifier(certificat)?),
        })
    }

    /// Les nouvelles connexions prendront ce certificat. Si le nouveau ne se lit pas, l'ancien reste servi.
    ///
    /// # Errors
    /// Le certificat ou la clé ne se lisent pas, ou ne vont pas ensemble.
    pub fn remplacer(&self, certificat: &Certificat) -> Result<(), ErreurRelais> {
        let neuf = certifier(certificat)?;
        *self.courant.write().unwrap_or_else(PoisonError::into_inner) = neuf;
        Ok(())
    }
}

impl ResolvesServerCert for Resolveur {
    fn resolve(&self, _client: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        // Un seul certificat, pour tous les noms demandés : le coffre n'a qu'un domaine.
        Some(Arc::clone(
            &self.courant.read().unwrap_or_else(PoisonError::into_inner),
        ))
    }
}

/// La chaîne et la clé en PEM, lues et vérifiées : la clé doit aller avec le premier certificat.
fn certifier(certificat: &Certificat) -> Result<Arc<CertifiedKey>, ErreurRelais> {
    let chaine: Vec<CertificateDer<'static>> = blocs_pem(&certificat.chaine_pem)
        .into_iter()
        .filter(|b| b.etiquette == "CERTIFICATE")
        .map(|b| CertificateDer::from(b.der))
        .collect();
    if chaine.is_empty() {
        return Err(ErreurRelais::Certificat("aucun certificat dans la chaîne"));
    }
    let cle = blocs_pem(certificat.cle_pem())
        .into_iter()
        .find_map(|b| match b.etiquette.as_str() {
            "PRIVATE KEY" => Some(PrivateKeyDer::from(PrivatePkcs8KeyDer::from(b.der))),
            "EC PRIVATE KEY" => Some(PrivateKeyDer::from(PrivateSec1KeyDer::from(b.der))),
            "RSA PRIVATE KEY" => Some(PrivateKeyDer::from(PrivatePkcs1KeyDer::from(b.der))),
            _ => None,
        })
        .ok_or(ErreurRelais::Certificat("aucune clé privée"))?;
    CertifiedKey::from_der(chaine, cle, &fournisseur())
        .map(Arc::new)
        .map_err(|_| ErreurRelais::Certificat("la clé ne va pas avec le certificat ou n'est pas lisible"))
}

/// La configuration TLS du relais : TLS 1.3 et 1.2, aucun certificat de client, HTTP/1.1 seulement.
///
/// # Errors
/// Les versions de TLS demandées ne sont pas offertes par le fournisseur de crypto (ne doit pas arriver).
pub fn configuration(resolveur: Arc<Resolveur>) -> Result<Arc<ServerConfig>, ErreurRelais> {
    let mut config = ServerConfig::builder_with_provider(Arc::new(fournisseur()))
        .with_protocol_versions(&[&version::TLS13, &version::TLS12])
        .map_err(|_| ErreurRelais::Certificat("versions de TLS refusées par la crypto"))?
        .with_no_client_auth()
        .with_cert_resolver(resolveur);
    config.alpn_protocols = vec![ALPN.to_vec()];
    Ok(Arc::new(config))
}
