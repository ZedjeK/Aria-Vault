//! Relayer une requête HTTP/1.1 vers Vaultwarden.
//!
//! Ce que la 0.8.x faisait, et que ce proxy garde :
//! - **l'IP du client** va à Vaultwarden dans `X-Real-IP`, **écrasée** : une valeur envoyée par le client ne peut pas
//!   tromper la limite d'essais de mot de passe. `X-Forwarded-For`, `-Host` et `-Proto` sont posés de même, et
//!   `Forwarded` est retiré ;
//! - le `Host` demandé est conservé ;
//! - la réponse est transmise au fil de l'eau (pièces jointes, flux), sans attendre qu'elle soit complète ;
//! - un amont qui ne répond pas donne un 502 « Vaultwarden ne répond pas ».
//!
//! Et ce que fait un proxy qui n'est pas un tunnel : les en-têtes « de saut » (`Connection`, `Keep-Alive`,
//! `Transfer-Encoding`, `Proxy-*`…, et ceux que `Connection` désigne) ne traversent pas ; `CONNECT` est refusé.
//! Seule exception : une demande d'upgrade WebSocket (`Connection: upgrade` et `Upgrade: websocket`), que Vaultwarden
//! sert sur le même port pour ses notifications ; après le `101`, les octets passent dans les deux sens jusqu'à ce
//! que l'un des deux ferme, ou que le relais s'arrête.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{self, HeaderMap, HeaderName, HeaderValue};
use hyper::{Method, Request, Response, StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::sync::watch;

/// Le temps laissé pour joindre Vaultwarden : il est sur la même machine.
const DELAI_AMONT: Duration = Duration::from_secs(5);

/// Le corps d'une réponse : celui de Vaultwarden tel quel, ou un petit texte du relais.
pub type Corps = BoxBody<Bytes, hyper::Error>;

/// Le client vers Vaultwarden (HTTP/1.1, connexions gardées un moment).
pub type ClientAmont = Client<HttpConnector, Incoming>;

pub fn client_amont() -> ClientAmont {
    let mut connecteur = HttpConnector::new();
    connecteur.set_connect_timeout(Some(DELAI_AMONT));
    connecteur.set_nodelay(true);
    Client::builder(TokioExecutor::new())
        .pool_idle_timeout(Duration::from_secs(30))
        .build(connecteur)
}

/// Ce que chaque requête consulte.
pub struct Contexte {
    pub client: ClientAmont,
    pub amont: SocketAddr,
    /// Passe à vrai quand le relais s'arrête : les WebSockets ouverts se ferment alors.
    pub arret: watch::Receiver<bool>,
}

/// Rend la main quand l'arrêt est demandé, ou que celui qui le demande a disparu. Le garde de lecture que
/// `wait_for` rend est lâché ici, avant tout autre point d'attente : il ne peut pas traverser un `await`, et les
/// tâches du relais doivent pouvoir changer de fil.
pub async fn arret_demande(arret: &mut watch::Receiver<bool>) {
    let _ = arret.wait_for(|a| *a).await;
}

/// Les en-têtes qui ne valent que pour une connexion, jamais pour la suivante (RFC 9110, 7.6.1).
const DE_SAUT: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Les en-têtes d'IP et d'hôte d'origine que seul le relais a le droit de poser.
const D_ORIGINE: [&str; 6] = [
    "x-real-ip",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-forwarded-port",
    "forwarded",
];

/// Vrai si `Connection` contient ce mot (insensible à la casse), dans n'importe quelle de ses occurrences.
fn connexion_contient(en_tetes: &HeaderMap, mot: &str) -> bool {
    en_tetes
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|m| m.trim().eq_ignore_ascii_case(mot))
}

/// Une demande d'upgrade WebSocket : `Connection: upgrade` et `Upgrade: websocket`.
fn demande_websocket(en_tetes: &HeaderMap) -> bool {
    connexion_contient(en_tetes, "upgrade")
        && en_tetes
            .get(header::UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("websocket"))
}

/// Retire les en-têtes de saut, y compris ceux que `Connection` désigne.
fn retirer_les_en_tetes_de_saut(en_tetes: &mut HeaderMap) {
    let designes: Vec<HeaderName> = en_tetes
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|m| HeaderName::from_bytes(m.trim().as_bytes()).ok())
        .collect();
    for nom in designes {
        en_tetes.remove(nom);
    }
    for nom in DE_SAUT {
        en_tetes.remove(nom);
    }
}

/// La requête telle que Vaultwarden la reçoit : adresse du serveur, en-têtes nettoyés, IP du client posée.
fn preparer_la_requete(
    mut requete: Request<Incoming>,
    pair: IpAddr,
    amont: SocketAddr,
    websocket: bool,
) -> Request<Incoming> {
    let chemin = requete
        .uri()
        .path_and_query()
        .map_or("/", |pq| pq.as_str())
        .to_owned();
    // Une adresse que `Uri` refuse ne peut pas venir d'un chemin déjà accepté ; à défaut, la racine.
    *requete.uri_mut() = format!("http://{amont}{chemin}")
        .parse::<Uri>()
        .unwrap_or_else(|_| Uri::from_static("/"));
    let hote = requete.headers().get(header::HOST).cloned();
    let en_tetes = requete.headers_mut();
    retirer_les_en_tetes_de_saut(en_tetes);
    for nom in D_ORIGINE {
        en_tetes.remove(nom);
    }
    // Un IPv4 reçu sur une socket IPv6 (`::ffff:a.b.c.d`) est écrit comme IPv4 : Vaultwarden le compare à des plages.
    let ip = pair.to_canonical().to_string();
    if let Ok(valeur) = HeaderValue::from_str(&ip) {
        en_tetes.insert("x-real-ip", valeur.clone());
        en_tetes.insert("x-forwarded-for", valeur);
    }
    en_tetes.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    if let Some(hote) = hote {
        en_tetes.insert("x-forwarded-host", hote);
    }
    if websocket {
        en_tetes.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        en_tetes.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    }
    requete
}

/// Une réponse du relais lui-même (refus, 502).
fn texte(statut: StatusCode, message: &'static str) -> Response<Corps> {
    let mut reponse = Response::new(
        Full::new(Bytes::from_static(message.as_bytes()))
            .map_err(|e| match e {})
            .boxed(),
    );
    *reponse.status_mut() = statut;
    reponse.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    reponse
}

/// Relaie une requête vers Vaultwarden et rend sa réponse.
pub async fn relayer(
    mut requete: Request<Incoming>,
    contexte: Arc<Contexte>,
    pair: SocketAddr,
) -> Result<Response<Corps>, Infallible> {
    if requete.method() == Method::CONNECT {
        return Ok(texte(StatusCode::METHOD_NOT_ALLOWED, "CONNECT n'est pas relayé"));
    }
    let websocket = demande_websocket(requete.headers());
    // Le côté client de l'upgrade se prend avant que la requête soit consommée.
    let cote_client = websocket.then(|| hyper::upgrade::on(&mut requete));
    let sortante = preparer_la_requete(requete, pair.ip(), contexte.amont, websocket);
    let mut reponse = match contexte.client.request(sortante).await {
        Ok(reponse) => reponse,
        Err(_) => return Ok(texte(StatusCode::BAD_GATEWAY, "Vaultwarden ne répond pas")),
    };
    if websocket && reponse.status() == StatusCode::SWITCHING_PROTOCOLS {
        let cote_amont = hyper::upgrade::on(&mut reponse);
        if let Some(cote_client) = cote_client {
            let mut arret = contexte.arret.clone();
            tokio::spawn(async move {
                let (Ok(client), Ok(amont)) = (cote_client.await, cote_amont.await) else {
                    return;
                };
                let (mut client, mut amont) = (TokioIo::new(client), TokioIo::new(amont));
                tokio::select! {
                    // La fin d'un côté ou une erreur de lecture : la connexion est finie, rien à dire de plus.
                    _ = tokio::io::copy_bidirectional(&mut client, &mut amont) => {}
                    () = arret_demande(&mut arret) => {}
                }
            });
        }
        // Le 101 garde `Connection: upgrade`, `Upgrade: websocket` et `Sec-WebSocket-Accept` : il en a besoin.
        let (parties, corps) = reponse.into_parts();
        return Ok(Response::from_parts(parties, corps.boxed()));
    }
    let (mut parties, corps) = reponse.into_parts();
    retirer_les_en_tetes_de_saut(&mut parties.headers);
    Ok(Response::from_parts(parties, corps.boxed()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_tetes(paires: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (nom, valeur) in paires {
            h.append(
                HeaderName::from_bytes(nom.as_bytes()).unwrap(),
                HeaderValue::from_bytes(valeur.as_bytes()).unwrap(),
            );
        }
        h
    }

    #[test]
    fn le_websocket_se_reconnait_a_ses_deux_en_tetes() {
        assert!(demande_websocket(&en_tetes(&[
            ("connection", "Upgrade"),
            ("upgrade", "websocket")
        ])));
        assert!(demande_websocket(&en_tetes(&[
            ("connection", "keep-alive, Upgrade"),
            ("upgrade", "WebSocket")
        ])));
        assert!(demande_websocket(&en_tetes(&[
            ("connection", "keep-alive"),
            ("connection", "upgrade"),
            ("upgrade", "websocket")
        ])));
        assert!(
            !demande_websocket(&en_tetes(&[("upgrade", "websocket")])),
            "sans Connection: upgrade"
        );
        assert!(
            !demande_websocket(&en_tetes(&[("connection", "upgrade")])),
            "sans Upgrade"
        );
        assert!(
            !demande_websocket(&en_tetes(&[("connection", "upgrade"), ("upgrade", "h2c")])),
            "un autre protocole"
        );
        assert!(!demande_websocket(&HeaderMap::new()));
    }

    #[test]
    fn les_en_tetes_de_saut_et_ceux_que_connection_designe_sont_retires() {
        let mut h = en_tetes(&[
            ("connection", "close, x-secret-de-saut"),
            ("x-secret-de-saut", "1"),
            ("keep-alive", "timeout=5"),
            ("proxy-authorization", "Basic abc"),
            ("transfer-encoding", "chunked"),
            ("te", "trailers"),
            ("upgrade", "h2c"),
            ("accept", "text/html"),
            ("authorization", "Bearer garde-moi"),
            ("content-length", "12"),
        ]);
        retirer_les_en_tetes_de_saut(&mut h);
        let mut restants: Vec<&str> = h.keys().map(HeaderName::as_str).collect();
        restants.sort_unstable();
        assert_eq!(restants, ["accept", "authorization", "content-length"]);
    }

    #[test]
    fn un_nom_invalide_dans_connection_ne_fait_rien_planter() {
        let mut h = en_tetes(&[("connection", "close, , pas valide, é"), ("accept", "x")]);
        retirer_les_en_tetes_de_saut(&mut h);
        assert!(h.contains_key("accept") && !h.contains_key("connection"));
    }
}
