//! Les tests du relais : un faux Vaultwarden local, de vrais certificats (rcgen), un vrai client TLS (rustls). Tout
//! est sur `127.0.0.1`, sur des ports choisis par Windows : aucun réseau, aucun port fixe, aucun vrai coffre.

use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Body, Frame};
use hyper::header::{CONNECTION, CONTENT_TYPE, HeaderValue, UPGRADE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion, version};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::*;

const NOM: &str = "vault.exemple.fr";

// ---------------------------------------------------------------------------------------------------------------
// Certificats
// ---------------------------------------------------------------------------------------------------------------

struct Cert {
    certificat: Certificat,
    der: CertificateDer<'static>,
}

/// Un certificat auto-signé pour `vault.exemple.fr`, avec sa clé.
fn cert() -> Cert {
    let cle = KeyPair::generate().unwrap();
    let signe = CertificateParams::new(vec![NOM.to_owned()])
        .unwrap()
        .self_signed(&cle)
        .unwrap();
    Cert {
        certificat: Certificat::nouveau(signe.pem(), cle.serialize_pem()),
        der: signe.der().clone(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Faux Vaultwarden
// ---------------------------------------------------------------------------------------------------------------

/// Un corps qui rend ce qu'on lui envoie par un canal : pour une réponse découpée en morceaux, au rythme du test.
struct Morceaux(mpsc::Receiver<Bytes>);

impl Body for Morceaux {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(cx)
            .map(|m| m.map(|octets| Ok(Frame::data(octets))))
    }
}

type CorpsFaux = BoxBody<Bytes, Infallible>;

fn plein(statut: StatusCode, corps: impl Into<Bytes>) -> Response<CorpsFaux> {
    let mut reponse = Response::new(Full::new(corps.into()).boxed());
    *reponse.status_mut() = statut;
    reponse
}

/// Ce que le faux Vaultwarden fait de chaque chemin.
async fn faux_vaultwarden(
    requete: Request<hyper::body::Incoming>,
    apres_le_premier_morceau: Arc<Notify>,
) -> Result<Response<CorpsFaux>, Infallible> {
    let chemin = requete.uri().path().to_owned();
    match chemin.as_str() {
        // Ce que Vaultwarden a reçu : la méthode, l'adresse, les en-têtes triés, la taille du corps.
        "/echo" => {
            let mut lignes = vec![format!("{} {}", requete.method(), requete.uri())];
            let mut en_tetes: Vec<String> = requete
                .headers()
                .iter()
                .map(|(nom, valeur)| format!("{}: {}", nom, valeur.to_str().unwrap_or("?")))
                .collect();
            en_tetes.sort();
            lignes.extend(en_tetes);
            let corps = requete
                .into_body()
                .collect()
                .await
                .map(|c| c.to_bytes().len())
                .unwrap_or(0);
            lignes.push(format!("corps: {corps} octets"));
            Ok(plein(StatusCode::OK, lignes.join("\n")))
        }
        // Un WebSocket qui renvoie tout ce qu'il reçoit.
        "/ws" => {
            let mut requete = requete;
            let cote_serveur = hyper::upgrade::on(&mut requete);
            tokio::spawn(async move {
                let Ok(upgrade) = cote_serveur.await else { return };
                let mut flux = TokioIo::new(upgrade);
                let mut tampon = [0_u8; 256];
                while let Ok(n) = flux.read(&mut tampon).await {
                    if n == 0 || flux.write_all(&tampon[..n]).await.is_err() {
                        break;
                    }
                }
            });
            let mut reponse = plein(StatusCode::SWITCHING_PROTOCOLS, Bytes::new());
            reponse
                .headers_mut()
                .insert(CONNECTION, HeaderValue::from_static("upgrade"));
            reponse
                .headers_mut()
                .insert(UPGRADE, HeaderValue::from_static("websocket"));
            reponse
                .headers_mut()
                .insert("sec-websocket-accept", HeaderValue::from_static("accepte"));
            Ok(reponse)
        }
        // Deux morceaux, le second seulement quand le test a lu le premier.
        "/flux" => {
            let (envoi, reception) = mpsc::channel::<Bytes>(4);
            envoi.send(Bytes::from_static(b"un")).await.ok();
            tokio::spawn(async move {
                apres_le_premier_morceau.notified().await;
                envoi.send(Bytes::from_static(b"deux")).await.ok();
            });
            let mut reponse = Response::new(Morceaux(reception).boxed());
            reponse
                .headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            Ok(reponse)
        }
        "/gros" => Ok(plein(StatusCode::OK, vec![b'x'; 1 << 20])),
        // Une réponse qui porte des en-têtes de saut, que le relais doit retirer.
        "/saut" => {
            let mut reponse = plein(StatusCode::OK, "ok");
            reponse
                .headers_mut()
                .insert("keep-alive", HeaderValue::from_static("timeout=5"));
            reponse
                .headers_mut()
                .insert("x-garde", HeaderValue::from_static("oui"));
            Ok(reponse)
        }
        _ => Ok(plein(StatusCode::NOT_FOUND, "pas ici")),
    }
}

/// Lance le faux Vaultwarden sur un port libre de `127.0.0.1`.
async fn lancer_faux() -> (SocketAddr, Arc<Notify>) {
    let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let adresse = ecouteur.local_addr().unwrap();
    let notification = Arc::new(Notify::new());
    let pour_les_connexions = Arc::clone(&notification);
    tokio::spawn(async move {
        while let Ok((flux, _)) = ecouteur.accept().await {
            let notification = Arc::clone(&pour_les_connexions);
            tokio::spawn(async move {
                let service = service_fn(move |requete| faux_vaultwarden(requete, Arc::clone(&notification)));
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(flux), service)
                    .with_upgrades()
                    .await;
            });
        }
    });
    (adresse, notification)
}

/// Une adresse sur laquelle personne n'écoute : un port pris puis rendu.
async fn adresse_morte() -> SocketAddr {
    let ecouteur = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    ecouteur.local_addr().unwrap()
}

// ---------------------------------------------------------------------------------------------------------------
// Relais de test et client TLS
// ---------------------------------------------------------------------------------------------------------------

fn configuration(amont: SocketAddr) -> Configuration {
    Configuration {
        ecoute: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        amont,
        delais: Delais {
            poignee_de_main: Duration::from_secs(5),
            en_tetes: Duration::from_millis(400),
            arret_propre: Duration::from_millis(500),
        },
        connexions_max: CONNEXIONS_MAX,
    }
}

/// Le faux Vaultwarden, le relais devant lui, et le certificat que le relais sert.
async fn relais_complet() -> (Relais, Cert, Arc<Notify>) {
    let (amont, notification) = lancer_faux().await;
    let cert = cert();
    let relais = Relais::demarrer(configuration(amont), &cert.certificat)
        .await
        .unwrap();
    (relais, cert, notification)
}

/// Un client TLS qui ne fait confiance qu'à `der`, avec ces versions et ces protocoles d'application.
fn connecteur(
    der: &CertificateDer<'static>,
    versions: &[&'static SupportedProtocolVersion],
    alpn: &[&[u8]],
) -> TlsConnector {
    let mut racines = RootCertStore::empty();
    racines.add(der.clone()).unwrap();
    let mut config = ClientConfig::builder_with_provider(Arc::new(tls::fournisseur()))
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(racines)
        .with_no_client_auth();
    config.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    TlsConnector::from(Arc::new(config))
}

fn connecteur_simple(der: &CertificateDer<'static>) -> TlsConnector {
    connecteur(der, &[&version::TLS13, &version::TLS12], &[b"http/1.1"])
}

async fn connecter(relais: SocketAddr, connecteur: &TlsConnector) -> io::Result<TlsStream<TcpStream>> {
    let flux = TcpStream::connect(relais).await?;
    connecteur.connect(ServerName::try_from(NOM).unwrap(), flux).await
}

/// Une réponse lue en entier.
struct Reponse {
    statut: u16,
    en_tetes: Vec<(String, String)>,
    corps: Vec<u8>,
}

impl Reponse {
    fn en_tete(&self, nom: &str) -> Option<&str> {
        self.en_tetes
            .iter()
            .find(|(n, _)| n == nom)
            .map(|(_, v)| v.as_str())
    }

    fn texte(&self) -> String {
        String::from_utf8_lossy(&self.corps).into_owned()
    }
}

/// Écrit **et vide**. `tokio-rustls` garde en mémoire les derniers enregistrements TLS tant qu'on ne vide pas : sans
/// `flush`, un client qui écrit puis se met à lire peut attendre une réponse à une requête dont la fin n'est jamais
/// partie (un test bloqué une fois sur six avec un corps de 1 Mio l'a montré).
async fn ecrire(flux: &mut TlsStream<TcpStream>, octets: &[u8]) {
    flux.write_all(octets).await.unwrap();
    flux.flush().await.unwrap();
}

/// Lit jusqu'à la fin de la connexion (les requêtes de test portent `Connection: close`) : une fermeture sans
/// `close_notify` n'est pas une erreur ici.
async fn tout_lire(flux: &mut TlsStream<TcpStream>) -> Vec<u8> {
    let mut recu = Vec::new();
    let mut tampon = [0_u8; 16 * 1024];
    loop {
        match flux.read(&mut tampon).await {
            Ok(0) | Err(_) => return recu,
            Ok(n) => recu.extend_from_slice(&tampon[..n]),
        }
    }
}

fn analyser(octets: &[u8]) -> Reponse {
    let texte_complet = octets;
    let separation = texte_complet
        .windows(4)
        .position(|f| f == b"\r\n\r\n")
        .expect("réponse sans fin d'en-têtes");
    let (tete, corps) = (&texte_complet[..separation], &texte_complet[separation + 4..]);
    let tete = String::from_utf8_lossy(tete).into_owned();
    let mut lignes = tete.lines();
    let statut = lignes
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .expect("ligne de statut");
    let en_tetes = lignes
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Reponse {
        statut,
        en_tetes,
        corps: corps.to_vec(),
    }
}

/// Une requête, sa réponse entière ; la connexion se ferme ensuite.
async fn demander(relais: SocketAddr, cert: &Cert, requete: &str) -> Reponse {
    let mut flux = connecter(relais, &connecteur_simple(&cert.der)).await.unwrap();
    ecrire(&mut flux, requete.as_bytes()).await;
    analyser(&tout_lire(&mut flux).await)
}

/// Une requête GET ordinaire, avec ces en-têtes de plus.
fn get(chemin: &str, en_plus: &str) -> String {
    format!("GET {chemin} HTTP/1.1\r\nHost: {NOM}\r\nConnection: close\r\n{en_plus}\r\n")
}

// ---------------------------------------------------------------------------------------------------------------
// Les tests
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn une_requete_traverse_le_relais_et_vaultwarden_voit_l_ip_et_l_hote() {
    let (relais, cert, _) = relais_complet().await;
    let reponse = demander(
        relais.adresse(),
        &cert,
        &get("/echo?a=1&b=2", "Accept: text/html\r\n"),
    )
    .await;
    assert_eq!(reponse.statut, 200);
    let vu = reponse.texte();
    assert!(
        vu.starts_with("GET /echo?a=1&b=2"),
        "le chemin et la requête arrivent tels quels : {vu}"
    );
    assert!(vu.contains("/echo?a=1&b=2"),);
    assert!(vu.contains("x-real-ip: 127.0.0.1"), "{vu}");
    assert!(vu.contains("x-forwarded-for: 127.0.0.1"), "{vu}");
    assert!(vu.contains("x-forwarded-proto: https"), "{vu}");
    assert!(vu.contains(&format!("x-forwarded-host: {NOM}")), "{vu}");
    assert!(
        vu.contains(&format!("host: {NOM}")),
        "le Host demandé est conservé : {vu}"
    );
    assert!(
        vu.contains("accept: text/html"),
        "les autres en-têtes passent : {vu}"
    );
    relais.arreter().await;
}

#[tokio::test]
async fn l_ip_envoyee_par_le_client_ne_trompe_pas_vaultwarden() {
    let (relais, cert, _) = relais_complet().await;
    let en_plus = "X-Real-IP: 203.0.113.9\r\nX-Forwarded-For: 198.51.100.7, 203.0.113.9\r\nForwarded: for=203.0.113.9\r\n\
                   X-Forwarded-Host: evil.example\r\nX-Forwarded-Proto: http\r\nX-Forwarded-Port: 80\r\n";
    let vu = demander(relais.adresse(), &cert, &get("/echo", en_plus))
        .await
        .texte();
    assert!(vu.contains("x-real-ip: 127.0.0.1"), "{vu}");
    assert!(vu.contains("x-forwarded-for: 127.0.0.1"), "{vu}");
    assert!(vu.contains("x-forwarded-proto: https"), "{vu}");
    assert!(vu.contains(&format!("x-forwarded-host: {NOM}")), "{vu}");
    for interdit in [
        "203.0.113.9",
        "198.51.100.7",
        "evil.example",
        "forwarded: for",
        "x-forwarded-port",
    ] {
        assert!(!vu.contains(interdit), "{interdit} a traversé : {vu}");
    }
    assert_eq!(vu.matches("x-real-ip").count(), 1, "une seule valeur : {vu}");
    relais.arreter().await;
}

#[tokio::test]
async fn les_en_tetes_de_saut_ne_traversent_pas_dans_aucun_sens() {
    let (relais, cert, _) = relais_complet().await;
    let en_plus = "Keep-Alive: timeout=9\r\nProxy-Authorization: Basic c2VjcmV0\r\nTE: trailers\r\nX-Saut-Designe: 1\r\n\
                   Connection: close, x-saut-designe\r\nX-Garde: oui\r\n";
    let requete = format!("GET /echo HTTP/1.1\r\nHost: {NOM}\r\n{en_plus}\r\n");
    let vu = demander(relais.adresse(), &cert, &requete).await.texte();
    for interdit in [
        "keep-alive",
        "proxy-authorization",
        "te: trailers",
        "x-saut-designe",
        "connection:",
        "c2VjcmV0",
    ] {
        assert!(!vu.contains(interdit), "{interdit} a traversé : {vu}");
    }
    assert!(vu.contains("x-garde: oui"), "{vu}");
    // Et dans l'autre sens : la réponse de Vaultwarden porte `Keep-Alive`, le client ne le voit pas.
    let reponse = demander(relais.adresse(), &cert, &get("/saut", "")).await;
    assert_eq!(reponse.en_tete("keep-alive"), None);
    assert_eq!(reponse.en_tete("x-garde"), Some("oui"));
    relais.arreter().await;
}

#[tokio::test]
async fn un_corps_de_requete_et_un_gros_corps_de_reponse_traversent_en_entier() {
    let (relais, cert, _) = relais_complet().await;
    let corps = vec![b'a'; 1 << 20];
    let requete = format!(
        "POST /echo HTTP/1.1\r\nHost: {NOM}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        corps.len()
    );
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    ecrire(&mut flux, requete.as_bytes()).await;
    ecrire(&mut flux, &corps).await;
    let vu = analyser(&tout_lire(&mut flux).await).texte();
    assert!(vu.starts_with("POST "), "{vu}");
    assert!(vu.contains("corps: 1048576 octets"), "{vu}");
    let gros = demander(relais.adresse(), &cert, &get("/gros", "")).await;
    assert_eq!((gros.statut, gros.corps.len()), (200, 1 << 20));
    relais.arreter().await;
}

#[tokio::test]
async fn la_reponse_est_transmise_au_fil_de_l_eau() {
    let (relais, cert, apres_le_premier) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    ecrire(&mut flux, get("/flux", "").as_bytes()).await;
    // Le premier morceau doit arriver alors que Vaultwarden n'a pas fini : il attend que ce test l'ait lu.
    let mut recu = Vec::new();
    let mut tampon = [0_u8; 1024];
    let debut = Instant::now();
    while !String::from_utf8_lossy(&recu).contains("un") || !recu.windows(4).any(|f| f == b"\r\n\r\n") {
        let n = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
            .await
            .expect("le premier morceau n'est pas arrivé : le relais attend la fin de la réponse")
            .unwrap();
        assert!(n > 0, "connexion fermée avant le premier morceau");
        recu.extend_from_slice(&tampon[..n]);
    }
    assert!(debut.elapsed() < Duration::from_secs(4));
    assert!(
        !String::from_utf8_lossy(&recu).contains("deux"),
        "le second morceau ne peut pas être là"
    );
    apres_le_premier.notify_one();
    let reste = tout_lire(&mut flux).await;
    recu.extend_from_slice(&reste);
    assert!(
        String::from_utf8_lossy(&recu).contains("deux"),
        "le second morceau arrive après"
    );
    relais.arreter().await;
}

#[tokio::test]
async fn le_websocket_passe_dans_les_deux_sens() {
    let (relais, cert, _) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    let requete = format!(
        "GET /ws HTTP/1.1\r\nHost: {NOM}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    ecrire(&mut flux, requete.as_bytes()).await;
    // L'en-tête de la réponse, sans rien lire de ce qui suit.
    let mut tete = Vec::new();
    let mut octet = [0_u8; 1];
    while !tete.ends_with(b"\r\n\r\n") {
        let n = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut octet))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(n, 1, "fermé avant la fin de l'en-tête");
        tete.push(octet[0]);
    }
    let reponse = analyser(&tete);
    assert_eq!(reponse.statut, 101);
    assert_eq!(reponse.en_tete("upgrade"), Some("websocket"));
    assert_eq!(
        reponse.en_tete("sec-websocket-accept"),
        Some("accepte"),
        "les en-têtes du 101 traversent"
    );
    // Puis les octets, dans les deux sens, par Vaultwarden qui les renvoie.
    ecrire(&mut flux, b"bonjour").await;
    let mut echo = [0_u8; 7];
    tokio::time::timeout(Duration::from_secs(5), flux.read_exact(&mut echo))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&echo, b"bonjour");
    ecrire(&mut flux, b"encore").await;
    let mut echo = [0_u8; 6];
    tokio::time::timeout(Duration::from_secs(5), flux.read_exact(&mut echo))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&echo, b"encore");
    relais.arreter().await;
}

#[tokio::test]
async fn l_arret_ferme_les_websockets_ouverts_sans_attendre_leur_fin() {
    let (relais, cert, _) = relais_complet().await;
    let adresse = relais.adresse();
    let mut flux = connecter(adresse, &connecteur_simple(&cert.der)).await.unwrap();
    let requete = format!(
        "GET /ws HTTP/1.1\r\nHost: {NOM}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    ecrire(&mut flux, requete.as_bytes()).await;
    let mut tampon = [0_u8; 512];
    tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .unwrap()
        .unwrap();
    let debut = Instant::now();
    tokio::time::timeout(Duration::from_secs(5), relais.arreter())
        .await
        .expect("l'arrêt attend un WebSocket qui ne finira jamais");
    assert!(
        debut.elapsed() < Duration::from_secs(3),
        "arrêt en {:?}",
        debut.elapsed()
    );
    // Le client voit la fin de la connexion, et le port est rendu.
    let fin = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .unwrap();
    assert!(matches!(fin, Ok(0) | Err(_)));
    assert!(
        TcpStream::connect(adresse).await.is_err(),
        "le port doit être libre"
    );
}

#[tokio::test]
async fn un_vaultwarden_qui_ne_repond_pas_donne_un_502() {
    let cert = cert();
    let relais = Relais::demarrer(configuration(adresse_morte().await), &cert.certificat)
        .await
        .unwrap();
    let reponse = demander(relais.adresse(), &cert, &get("/echo", "")).await;
    assert_eq!(reponse.statut, 502);
    assert_eq!(reponse.texte(), "Vaultwarden ne répond pas");
    relais.arreter().await;
}

#[tokio::test]
async fn connect_est_refuse() {
    let (relais, cert, _) = relais_complet().await;
    let requete = format!("CONNECT {NOM}:443 HTTP/1.1\r\nHost: {NOM}:443\r\nConnection: close\r\n\r\n");
    assert_eq!(demander(relais.adresse(), &cert, &requete).await.statut, 405);
    relais.arreter().await;
}

#[tokio::test]
async fn tls_1_2_et_1_3_passent_et_http_1_1_est_le_seul_protocole() {
    let (relais, cert, _) = relais_complet().await;
    for (nom, versions) in [("1.3", &[&version::TLS13][..]), ("1.2", &[&version::TLS12][..])] {
        let flux = connecter(relais.adresse(), &connecteur(&cert.der, versions, &[b"http/1.1"])).await;
        let flux = flux.unwrap_or_else(|e| panic!("TLS {nom} refusé : {e}"));
        assert_eq!(
            flux.get_ref().1.alpn_protocol(),
            Some(&b"http/1.1"[..]),
            "TLS {nom}"
        );
    }
    // Un client qui offre h2 d'abord se voit répondre http/1.1.
    let flux = connecter(
        relais.adresse(),
        &connecteur(&cert.der, &[&version::TLS13], &[b"h2", b"http/1.1"]),
    )
    .await
    .unwrap();
    assert_eq!(flux.get_ref().1.alpn_protocol(), Some(&b"http/1.1"[..]));
    // Un client qui n'offre que h2 est refusé à la poignée de main.
    let refuse = connecter(
        relais.adresse(),
        &connecteur(&cert.der, &[&version::TLS13], &[b"h2"]),
    )
    .await;
    assert!(refuse.is_err(), "h2 seul aurait dû être refusé");
    relais.arreter().await;
}

#[tokio::test]
async fn le_certificat_se_remplace_a_chaud_et_un_mauvais_remplacant_est_refuse() {
    let (relais, ancien, _) = relais_complet().await;
    let neuf = cert();
    // Avant : seul l'ancien est accepté.
    assert!(
        connecter(relais.adresse(), &connecteur_simple(&ancien.der))
            .await
            .is_ok()
    );
    assert!(
        connecter(relais.adresse(), &connecteur_simple(&neuf.der))
            .await
            .is_err()
    );
    // Un certificat avec la clé d'un autre est refusé, et l'ancien reste servi.
    let melange = Certificat::nouveau(
        neuf.certificat.chaine_pem.clone(),
        ancien.certificat.cle_pem().to_owned(),
    );
    assert!(matches!(
        relais.remplacer_le_certificat(&melange),
        Err(ErreurRelais::Certificat(_))
    ));
    assert!(
        connecter(relais.adresse(), &connecteur_simple(&ancien.der))
            .await
            .is_ok()
    );
    // Un bon remplaçant : les nouvelles connexions le prennent, sans redémarrer.
    relais.remplacer_le_certificat(&neuf.certificat).unwrap();
    assert!(
        connecter(relais.adresse(), &connecteur_simple(&neuf.der))
            .await
            .is_ok()
    );
    assert!(
        connecter(relais.adresse(), &connecteur_simple(&ancien.der))
            .await
            .is_err()
    );
    relais.arreter().await;
}

#[tokio::test]
async fn une_connexion_ouverte_garde_son_certificat_apres_le_remplacement() {
    let (relais, ancien, _) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&ancien.der))
        .await
        .unwrap();
    relais.remplacer_le_certificat(&cert().certificat).unwrap();
    ecrire(&mut flux, get("/echo", "").as_bytes()).await;
    assert_eq!(analyser(&tout_lire(&mut flux).await).statut, 200);
    relais.arreter().await;
}

#[tokio::test]
async fn un_certificat_ou_une_cle_illisibles_empechent_le_demarrage() {
    let (amont, _) = lancer_faux().await;
    let bon = cert();
    let autre = cert();
    let cas = [
        (
            "clé d'un autre",
            Certificat::nouveau(
                bon.certificat.chaine_pem.clone(),
                autre.certificat.cle_pem().to_owned(),
            ),
        ),
        (
            "sans clé",
            Certificat::nouveau(bon.certificat.chaine_pem.clone(), "rien".to_owned()),
        ),
        (
            "sans certificat",
            Certificat::nouveau("rien".to_owned(), bon.certificat.cle_pem().to_owned()),
        ),
    ];
    for (nom, certificat) in cas {
        let resultat = Relais::demarrer(configuration(amont), &certificat).await;
        assert!(matches!(resultat, Err(ErreurRelais::Certificat(_))), "{nom}");
    }
}

#[tokio::test]
async fn un_port_deja_pris_est_dit_clairement() {
    let (amont, _) = lancer_faux().await;
    let occupant = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let mut config = configuration(amont);
    config.ecoute = occupant.local_addr().unwrap();
    let erreur = Relais::demarrer(config, &cert().certificat)
        .await
        .err()
        .expect("le port est pris");
    assert!(
        matches!(erreur, ErreurRelais::PortOccupe { port, .. } if port == config.ecoute.port()),
        "{erreur}"
    );
    assert!(erreur.to_string().contains("déjà utilisé"));
}

#[tokio::test]
async fn des_en_tetes_qui_n_arrivent_jamais_sont_coupes() {
    let (relais, cert, _) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    // Un début de requête, sans la fin des en-têtes, puis le silence.
    ecrire(
        &mut flux,
        format!("GET /echo HTTP/1.1\r\nHost: {NOM}\r\n").as_bytes(),
    )
    .await;
    let debut = Instant::now();
    let mut tampon = [0_u8; 512];
    let fin = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .expect("le relais n'a jamais coupé une connexion qui ne finit pas ses en-têtes");
    assert!(
        matches!(fin, Ok(0) | Err(_))
            || fin.is_ok_and(|n| String::from_utf8_lossy(&tampon[..n]).contains("408"))
    );
    assert!(
        debut.elapsed() >= Duration::from_millis(300),
        "coupé trop tôt : {:?}",
        debut.elapsed()
    );
    assert!(
        debut.elapsed() < Duration::from_secs(3),
        "coupé trop tard : {:?}",
        debut.elapsed()
    );
    relais.arreter().await;
}

#[tokio::test]
async fn une_connexion_qui_ne_finit_pas_sa_poignee_de_main_est_coupee() {
    let (amont, _) = lancer_faux().await;
    let mut config = configuration(amont);
    config.delais.poignee_de_main = Duration::from_millis(300);
    let relais = Relais::demarrer(config, &cert().certificat).await.unwrap();
    // Une connexion TCP qui ne parle jamais TLS.
    let mut muet = TcpStream::connect(relais.adresse()).await.unwrap();
    let mut tampon = [0_u8; 16];
    let fin = tokio::time::timeout(Duration::from_secs(5), muet.read(&mut tampon))
        .await
        .expect("la connexion muette n'a jamais été coupée");
    assert!(matches!(fin, Ok(0) | Err(_)));
    relais.arreter().await;
}

#[tokio::test]
async fn au_dela_du_plafond_les_connexions_sont_fermees_puis_la_place_revient() {
    let (amont, _) = lancer_faux().await;
    let mut config = configuration(amont);
    config.connexions_max = 2;
    let cert = cert();
    let relais = Relais::demarrer(config, &cert.certificat).await.unwrap();
    let connecteur = connecteur_simple(&cert.der);
    let premiere = connecter(relais.adresse(), &connecteur).await.unwrap();
    let _deuxieme = connecter(relais.adresse(), &connecteur).await.unwrap();
    let troisieme =
        tokio::time::timeout(Duration::from_secs(5), connecter(relais.adresse(), &connecteur)).await;
    assert!(
        matches!(troisieme, Ok(Err(_))),
        "la troisième connexion aurait dû être refusée"
    );
    // Une place se libère : une nouvelle connexion passe.
    drop(premiere);
    let mut passe = false;
    for _ in 0..50 {
        if connecter(relais.adresse(), &connecteur).await.is_ok() {
            passe = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(passe, "la place libérée n'est jamais revenue");
    relais.arreter().await;
}

#[tokio::test]
async fn plusieurs_requetes_sur_une_meme_connexion_gardee_ouverte() {
    let (relais, cert, _) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    for numero in 1..=3 {
        let requete = format!("GET /echo?n={numero} HTTP/1.1\r\nHost: {NOM}\r\n\r\n");
        ecrire(&mut flux, requete.as_bytes()).await;
        let mut recu = Vec::new();
        let mut tampon = [0_u8; 4096];
        // La réponse a un Content-Length : on lit jusqu'à la fin du corps annoncé.
        let reponse = loop {
            let n = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0, "connexion fermée à la requête {numero}");
            recu.extend_from_slice(&tampon[..n]);
            if let Some(i) = recu.windows(4).position(|f| f == b"\r\n\r\n") {
                let analyse = analyser(&recu);
                let attendu: usize = analyse
                    .en_tete("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                if recu.len() >= i + 4 + attendu {
                    break analyse;
                }
            }
        };
        assert_eq!(reponse.statut, 200);
        assert!(
            reponse.texte().contains(&format!("n={numero}")),
            "{}",
            reponse.texte()
        );
    }
    relais.arreter().await;
}

#[tokio::test]
async fn apres_l_arret_le_port_est_libre() {
    let (relais, cert, _) = relais_complet().await;
    let adresse = relais.adresse();
    assert!(relais.est_actif());
    assert_eq!(demander(adresse, &cert, &get("/echo", "")).await.statut, 200);
    relais.arreter().await;
    assert!(TcpStream::connect(adresse).await.is_err());
}

#[test]
fn la_configuration_du_coffre_est_celle_de_ports_md() {
    let config = Configuration::pour_le_coffre(8000);
    assert_eq!(config.ecoute, "0.0.0.0:443".parse::<SocketAddr>().unwrap());
    assert_eq!(config.amont, "127.0.0.1:8000".parse::<SocketAddr>().unwrap());
    assert_eq!(config.connexions_max, 256);
    let defauts = Delais::default();
    assert_eq!(defauts.en_tetes, Duration::from_secs(15));
    assert_eq!(config.delais.en_tetes, defauts.en_tetes);
    assert_eq!(config.delais.poignee_de_main, defauts.poignee_de_main);
    assert_eq!(config.delais.arret_propre, defauts.arret_propre);
}

/// Le relais devant un **vrai Vaultwarden**, lancé à la main (`ARIA_VW_PORT=<port>`, voir la PR) : jamais joué par
/// `cargo test`. Les requêtes partent de `127.0.0.2` : l'IP que Vaultwarden note dans son journal doit être celle-là,
/// pas `127.0.0.1` (celle du relais), preuve qu'il croit l'en-tête que le relais lui donne.
#[tokio::test]
#[ignore = "demande un vrai Vaultwarden déjà lancé : ARIA_VW_PORT=<port>"]
async fn le_relais_devant_le_vrai_vaultwarden() {
    let port: u16 = std::env::var("ARIA_VW_PORT").unwrap().parse().unwrap();
    let cert = cert();
    let relais = Relais::demarrer(
        configuration(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)),
        &cert.certificat,
    )
    .await
    .unwrap();
    let connecteur = connecteur_simple(&cert.der);
    let depuis_127_0_0_2 = || async {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.2:0".parse().unwrap()).unwrap();
        let flux = socket.connect(relais.adresse()).await.unwrap();
        connecteur
            .connect(ServerName::try_from(NOM).unwrap(), flux)
            .await
            .unwrap()
    };

    let mut flux = depuis_127_0_0_2().await;
    ecrire(&mut flux, get("/alive", "").as_bytes()).await;
    let alive = analyser(&tout_lire(&mut flux).await);
    println!("GET /alive           -> {}", alive.statut);
    assert_eq!(alive.statut, 200);

    let mut flux = depuis_127_0_0_2().await;
    ecrire(&mut flux, get("/api/config", "").as_bytes()).await;
    let config = analyser(&tout_lire(&mut flux).await);
    println!(
        "GET /api/config      -> {} ({} octets)",
        config.statut,
        config.corps.len()
    );
    assert_eq!(config.statut, 200);
    assert!(
        config.texte().contains(NOM),
        "la configuration doit citer le domaine"
    );

    let mut flux = depuis_127_0_0_2().await;
    ecrire(&mut flux, get("/", "").as_bytes()).await;
    let index = analyser(&tout_lire(&mut flux).await);
    println!(
        "GET /                -> {} {:?} ({} octets)",
        index.statut,
        index.en_tete("content-type"),
        index.corps.len()
    );
    assert_eq!(index.statut, 200);

    // Une connexion ratée : Vaultwarden la note avec l'IP du client dans son journal.
    let corps = "grant_type=password&username=essai%40exemple.org&password=faux&scope=api+offline_access&client_id=web\
                 &deviceType=9&deviceIdentifier=00000000-0000-4000-8000-000000000000&deviceName=essai";
    let requete = format!(
        "POST /identity/connect/token HTTP/1.1\r\nHost: {NOM}\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{corps}",
        corps.len()
    );
    let mut flux = depuis_127_0_0_2().await;
    ecrire(&mut flux, requete.as_bytes()).await;
    let connexion = analyser(&tout_lire(&mut flux).await);
    println!("POST /identity/token -> {}", connexion.statut);
    assert_eq!(
        connexion.statut, 400,
        "une connexion avec un mauvais mot de passe est refusée"
    );

    // Le WebSocket des notifications, sur le même port que le reste.
    let mut flux = depuis_127_0_0_2().await;
    let requete = format!(
        "GET /notifications/anonymous-hub?token=essai HTTP/1.1\r\nHost: {NOM}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    ecrire(&mut flux, requete.as_bytes()).await;
    let mut tampon = [0_u8; 1024];
    let n = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .unwrap()
        .unwrap();
    let debut = String::from_utf8_lossy(&tampon[..n])
        .lines()
        .next()
        .unwrap_or("")
        .to_owned();
    println!("WS  anonymous-hub    -> {debut}");
    assert!(debut.starts_with("HTTP/1.1 "), "{debut}");
    relais.arreter().await;
}

#[tokio::test]
async fn une_connexion_gardee_ouverte_puis_inactive_est_coupee() {
    // La 0.8.x coupait au bout de 2 minutes d'inactivité : sans minuterie, 256 connexions inactives suffiraient à
    // occuper toutes les places du relais.
    let (relais, cert, _) = relais_complet().await;
    let mut flux = connecter(relais.adresse(), &connecteur_simple(&cert.der))
        .await
        .unwrap();
    ecrire(
        &mut flux,
        format!("GET /echo HTTP/1.1\r\nHost: {NOM}\r\n\r\n").as_bytes(),
    )
    .await;
    let mut tampon = [0_u8; 4096];
    let n = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&tampon[..n]).starts_with("HTTP/1.1 200"));
    // La requête est finie, la connexion reste ouverte et ne dit plus rien : en-têtes = 400 ms dans ces tests.
    let debut = Instant::now();
    let fin = tokio::time::timeout(Duration::from_secs(5), flux.read(&mut tampon))
        .await
        .expect("une connexion inactive n'est jamais coupée : le relais peut être rempli par des connexions muettes");
    assert!(matches!(fin, Ok(0) | Err(_)));
    println!("connexion inactive coupée au bout de {:?}", debut.elapsed());
    relais.arreter().await;
}
