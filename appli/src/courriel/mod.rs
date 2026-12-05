//! L'e-mail de test des réglages : il vérifie, avec les mêmes paramètres que Vaultwarden, que le serveur d'e-mails
//! accepte la connexion, l'identification et l'envoi.
//!
//! Un client SMTP minimal, synchrone, sur le TLS de Windows (SChannel, par `native-tls` : celui de `ureq`, déjà dans
//! l'exe, qui suit le magasin de certificats et le proxy de Windows). Trois sécurités, comme Vaultwarden : `starttls`
//! (connexion en clair, puis chiffrée sur demande, port 587), `force_tls` (chiffrée dès la connexion, port 465) et
//! `off` (en clair, port 25).
//!
//! **Le mot de passe ne part jamais en clair** : avec `off`, le client refuse de s'identifier. Aucune erreur ne
//! contient le mot de passe ; la réponse du serveur y est citée (nettoyée et tronquée), parce qu'elle dit pourquoi un
//! envoi est refusé.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use native_tls::{Certificate, HandshakeError, Protocol, TlsConnector};
use sha2::{Digest, Sha256};

/// Le temps laissé à tout l'envoi de test.
const DELAI_TOTAL: Duration = Duration::from_secs(30);
/// Le temps laissé à une connexion, par adresse du serveur.
const DELAI_DE_CONNEXION: Duration = Duration::from_secs(10);
/// La plus longue ligne qu'on accepte du serveur ; la norme en permet 512.
const LIGNE_MAX: u64 = 4096;
/// Le plus grand nombre de lignes d'une réponse.
const LIGNES_MAX: usize = 100;
/// Le nom que le client donne à `EHLO`.
const NOM_DU_CLIENT: &str = "aria-vault.local";

/// La sécurité de la connexion au serveur d'e-mails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Securite {
    /// En clair, puis chiffrée sur demande (`STARTTLS`) : le port 587.
    Starttls,
    /// Chiffrée dès la connexion : le port 465.
    ForceTls,
    /// Jamais chiffrée : le port 25, sans mot de passe.
    Aucune,
}

impl Securite {
    /// La sécurité d'un réglage (`starttls`, `force_tls` ou `off`).
    pub fn depuis_le_reglage(texte: &str) -> Option<Self> {
        match texte {
            "starttls" => Some(Self::Starttls),
            "force_tls" => Some(Self::ForceTls),
            "off" => Some(Self::Aucune),
            _ => None,
        }
    }

    /// Le port habituel de cette sécurité.
    pub const fn port_par_defaut(self) -> u16 {
        match self {
            Self::Starttls => 587,
            Self::ForceTls => 465,
            Self::Aucune => 25,
        }
    }
}

/// Le serveur d'e-mails.
#[derive(Clone)]
pub struct Serveur {
    pub hote: String,
    pub port: u16,
    pub securite: Securite,
    /// Vide : envoi sans identification (réseau de confiance).
    pub utilisateur: Option<String>,
    pub mot_de_passe: Option<String>,
    /// L'adresse d'expédition.
    pub de: String,
}

// À la main : un `{:?}` ne doit jamais pouvoir montrer le mot de passe.
impl fmt::Debug for Serveur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Serveur")
            .field("hote", &self.hote)
            .field("port", &self.port)
            .field("securite", &self.securite)
            .field("utilisateur", &self.utilisateur)
            .field("mot_de_passe", &self.mot_de_passe.as_ref().map(|_| "…"))
            .field("de", &self.de)
            .finish()
    }
}

/// Pourquoi l'envoi de test a échoué. Les messages sont ceux que l'utilisateur lit : jamais le mot de passe dedans.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCourriel {
    #[error("adresse refusée : {0}")]
    Adresse(String),
    #[error("connexion à {adresse} impossible : {cause}")]
    Connexion { adresse: String, cause: String },
    #[error("la connexion sécurisée a échoué : {0}")]
    Tls(String),
    #[error("le serveur ne répond pas comme un serveur d'e-mails : {0}")]
    Protocole(String),
    #[error("le serveur ne propose pas STARTTLS : essaie la sécurité « TLS » (port 465)")]
    StarttlsAbsent,
    #[error("identification refusée (identifiant ou mot de passe) : {0}")]
    Identification(String),
    #[error("{etape} refusé : {reponse}")]
    Refus { etape: &'static str, reponse: String },
    #[error("sans chiffrement, le mot de passe circulerait en clair : choisis STARTTLS ou TLS")]
    MotDePasseEnClair,
    #[error("le serveur a mis trop de temps à répondre")]
    Delai,
}

type Resultat<T> = Result<T, ErreurCourriel>;

/// Envoie un e-mail de test à `destinataire`.
///
/// # Errors
/// La première étape qui échoue : adresse, connexion, chiffrement, identification, expéditeur, destinataire, envoi.
pub fn tester(serveur: &Serveur, destinataire: &str) -> Resultat<()> {
    tester_avec(serveur, destinataire, None, SystemTime::now())
}

/// `tester`, avec une racine de confiance en plus (les essais, pour un certificat auto-signé) et l'heure donnée.
fn tester_avec(
    serveur: &Serveur,
    destinataire: &str,
    racine: Option<&Certificate>,
    maintenant: SystemTime,
) -> Resultat<()> {
    adresse_sure(&serveur.de)?;
    adresse_sure(destinataire)?;
    if serveur.utilisateur.is_some() && serveur.securite == Securite::Aucune {
        return Err(ErreurCourriel::MotDePasseEnClair);
    }
    let fin = Instant::now() + DELAI_TOTAL;
    let mut session = Session::ouvrir(serveur, racine, fin)?;
    session.attendre(220, "accueil")?;
    let mut extensions = session.saluer()?;
    if serveur.securite == Securite::Starttls {
        if !extensions.iter().any(|e| e == "STARTTLS") {
            return Err(ErreurCourriel::StarttlsAbsent);
        }
        session.commande("STARTTLS", 220, "STARTTLS")?;
        session.chiffrer(&serveur.hote, racine)?;
        // Après le chiffrement, tout ce qui a été dit avant est oublié : on se présente de nouveau.
        extensions = session.saluer()?;
    }
    if let Some(utilisateur) = &serveur.utilisateur {
        let mot_de_passe = serveur.mot_de_passe.as_deref().unwrap_or_default();
        session.identifier(&extensions, utilisateur, mot_de_passe)?;
    }
    session.commande(&format!("MAIL FROM:<{}>", serveur.de), 250, "expéditeur")?;
    session.commande_ou(&format!("RCPT TO:<{destinataire}>"), &[250, 251], "destinataire")?;
    session.commande("DATA", 354, "envoi")?;
    session.ecrire_brut(&proteger_les_points(&message_de_test(
        &serveur.de,
        destinataire,
        maintenant,
    )))?;
    session.ecrire_brut(b".\r\n")?;
    session.attendre(250, "envoi")?;
    // Le message est parti : un `QUIT` que le serveur ne comprend pas ne change rien.
    let _ = session.commande("QUIT", 221, "fermeture");
    Ok(())
}

/// Une adresse qu'on peut mettre telle quelle dans une commande : pas de saut de ligne, pas de chevron, pas
/// d'espace, une arobase. C'est ce qui empêche d'injecter une commande SMTP par une adresse.
fn adresse_sure(adresse: &str) -> Resultat<()> {
    let refus = |raison: &str| Err(ErreurCourriel::Adresse(raison.to_owned()));
    if adresse.is_empty() || adresse.len() > 254 {
        return refus("vide ou trop longue");
    }
    if adresse
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
    {
        return refus("caractère interdit");
    }
    match adresse.split_once('@') {
        Some((nom, domaine)) if !nom.is_empty() && !domaine.is_empty() && !domaine.contains('@') => Ok(()),
        _ => refus("il faut un nom, une arobase et un domaine"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// La session
// ---------------------------------------------------------------------------------------------------------------

/// Un flux lisible et inscriptible : la connexion en clair, ou chiffrée.
trait Flux: Read + Write {}
impl<T: Read + Write> Flux for T {}

/// Une réponse du serveur : son code, et le texte de chacune de ses lignes.
#[derive(Debug)]
struct Reponse {
    code: u16,
    lignes: Vec<String>,
}

struct Session {
    flux: BufReader<Box<dyn Flux>>,
    fin: Instant,
}

impl Session {
    fn ouvrir(serveur: &Serveur, racine: Option<&Certificate>, fin: Instant) -> Resultat<Self> {
        let adresse = format!("{}:{}", serveur.hote, serveur.port);
        let connexion = |cause: String| ErreurCourriel::Connexion {
            adresse: adresse.clone(),
            cause,
        };
        let adresses: Vec<SocketAddr> = adresse
            .to_socket_addrs()
            .map_err(|e| connexion(format!("nom introuvable ({e})")))?
            .collect();
        let mut derniere = "aucune adresse".to_owned();
        let mut tcp = None;
        for a in adresses {
            match TcpStream::connect_timeout(&a, DELAI_DE_CONNEXION) {
                Ok(t) => {
                    tcp = Some(t);
                    break;
                }
                Err(e) => derniere = e.to_string(),
            }
        }
        let tcp = tcp.ok_or_else(|| connexion(derniere))?;
        // Chaque lecture ou écriture est bornée ; `verifier_le_delai` borne l'ensemble.
        tcp.set_read_timeout(Some(DELAI_DE_CONNEXION))
            .map_err(|e| connexion(e.to_string()))?;
        tcp.set_write_timeout(Some(DELAI_DE_CONNEXION))
            .map_err(|e| connexion(e.to_string()))?;
        let flux: Box<dyn Flux> = Box::new(tcp);
        let mut session = Self {
            flux: BufReader::new(flux),
            fin,
        };
        if serveur.securite == Securite::ForceTls {
            session.chiffrer(&serveur.hote, racine)?;
        }
        Ok(session)
    }

    /// Passe la connexion en TLS. Rien n'a été lu d'avance : le serveur attend notre premier mot.
    fn chiffrer(&mut self, hote: &str, racine: Option<&Certificate>) -> Resultat<()> {
        let mut constructeur = TlsConnector::builder();
        constructeur.min_protocol_version(Some(Protocol::Tlsv12));
        if let Some(racine) = racine {
            constructeur.add_root_certificate(racine.clone());
        }
        let connecteur = constructeur
            .build()
            .map_err(|e| ErreurCourriel::Tls(e.to_string()))?;
        // Le serveur n'a rien à dire avant que nous parlions : s'il a déjà écrit au-delà de sa réponse, ce qu'il a
        // écrit viendrait d'avant le chiffrement (l'attaque classique contre STARTTLS). On s'arrête.
        if !self.flux.buffer().is_empty() {
            return Err(ErreurCourriel::Protocole(
                "le serveur a envoyé des données avant le chiffrement".to_owned(),
            ));
        }
        // On sort le flux du tampon, et on le remplace le temps de la poignée de main par un flux inerte.
        let en_clair = std::mem::replace(self.flux.get_mut(), Box::new(Inerte));
        let chiffre = connecteur.connect(hote, en_clair).map_err(|e| {
            ErreurCourriel::Tls(match e {
                HandshakeError::Failure(erreur) => erreur.to_string(),
                HandshakeError::WouldBlock(_) => "la poignée de main n'a pas abouti".to_owned(),
            })
        })?;
        self.flux = BufReader::new(Box::new(chiffre));
        Ok(())
    }

    fn verifier_le_delai(&self) -> Resultat<()> {
        if Instant::now() > self.fin {
            Err(ErreurCourriel::Delai)
        } else {
            Ok(())
        }
    }

    fn erreur_d_entree_sortie(erreur: &io::Error) -> ErreurCourriel {
        match erreur.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => ErreurCourriel::Delai,
            _ => ErreurCourriel::Protocole(erreur.to_string()),
        }
    }

    fn ecrire_brut(&mut self, octets: &[u8]) -> Resultat<()> {
        self.verifier_le_delai()?;
        let flux = self.flux.get_mut();
        flux.write_all(octets)
            .and_then(|()| flux.flush())
            .map_err(|e| Self::erreur_d_entree_sortie(&e))
    }

    /// Lit une réponse, éventuellement sur plusieurs lignes (`250-…` puis `250 …`).
    fn lire_la_reponse(&mut self) -> Resultat<Reponse> {
        let mut lignes = Vec::new();
        loop {
            self.verifier_le_delai()?;
            let mut ligne = String::new();
            let lu = (&mut self.flux)
                .take(LIGNE_MAX)
                .read_line(&mut ligne)
                .map_err(|e| Self::erreur_d_entree_sortie(&e))?;
            if lu == 0 {
                return Err(ErreurCourriel::Protocole(
                    "le serveur a coupé la connexion".to_owned(),
                ));
            }
            if !ligne.ends_with('\n') {
                return Err(ErreurCourriel::Protocole(
                    "ligne de réponse trop longue".to_owned(),
                ));
            }
            let ligne = ligne.trim_end_matches(['\r', '\n']);
            let (code, suite, texte) = decouper(ligne)
                .ok_or_else(|| ErreurCourriel::Protocole(nettoyer("réponse incompréhensible", ligne)))?;
            lignes.push(texte.to_owned());
            if lignes.len() > LIGNES_MAX {
                return Err(ErreurCourriel::Protocole("réponse trop longue".to_owned()));
            }
            if !suite {
                return Ok(Reponse { code, lignes });
            }
        }
    }

    fn envoyer(&mut self, ligne: &str) -> Resultat<Reponse> {
        // Une commande tient sur une ligne : un saut de ligne dedans serait une commande de plus.
        if ligne.contains(['\r', '\n']) {
            return Err(ErreurCourriel::Protocole("commande invalide".to_owned()));
        }
        self.ecrire_brut(format!("{ligne}\r\n").as_bytes())?;
        self.lire_la_reponse()
    }

    fn attendre(&mut self, code: u16, etape: &'static str) -> Resultat<()> {
        let reponse = self.lire_la_reponse()?;
        verifier(&reponse, &[code], etape)
    }

    fn commande(&mut self, ligne: &str, code: u16, etape: &'static str) -> Resultat<()> {
        self.commande_ou(ligne, &[code], etape)
    }

    fn commande_ou(&mut self, ligne: &str, codes: &[u16], etape: &'static str) -> Resultat<()> {
        let reponse = self.envoyer(ligne)?;
        verifier(&reponse, codes, etape)
    }

    /// `EHLO`, et les extensions que le serveur offre (en majuscules).
    fn saluer(&mut self) -> Resultat<Vec<String>> {
        let reponse = self.envoyer(&format!("EHLO {NOM_DU_CLIENT}"))?;
        verifier(&reponse, &[250], "présentation")?;
        // La première ligne est le nom du serveur ; les suivantes sont ses extensions.
        Ok(reponse.lignes.iter().skip(1).map(|l| l.to_uppercase()).collect())
    }

    /// S'identifie : `PLAIN` si le serveur l'offre, sinon `LOGIN` (Outlook, certains hébergeurs), sinon `PLAIN` quand
    /// même.
    fn identifier(&mut self, extensions: &[String], utilisateur: &str, mot_de_passe: &str) -> Resultat<()> {
        let offerts: Vec<&str> = extensions
            .iter()
            .filter_map(|e| e.strip_prefix("AUTH ").or_else(|| e.strip_prefix("AUTH=")))
            .flat_map(str::split_whitespace)
            .collect();
        let refus = |reponse: &Reponse| {
            ErreurCourriel::Identification(nettoyer(&reponse.code.to_string(), &reponse.lignes.join(" ")))
        };
        if offerts.contains(&"LOGIN") && !offerts.contains(&"PLAIN") {
            let reponse = self.envoyer("AUTH LOGIN")?;
            if reponse.code != 334 {
                return Err(refus(&reponse));
            }
            let reponse = self.envoyer(&STANDARD.encode(utilisateur))?;
            if reponse.code != 334 {
                return Err(refus(&reponse));
            }
            let reponse = self.envoyer(&STANDARD.encode(mot_de_passe))?;
            return if reponse.code == 235 {
                Ok(())
            } else {
                Err(refus(&reponse))
            };
        }
        let jeton = STANDARD.encode(format!("\0{utilisateur}\0{mot_de_passe}"));
        let reponse = self.envoyer(&format!("AUTH PLAIN {jeton}"))?;
        if reponse.code == 235 {
            Ok(())
        } else {
            Err(refus(&reponse))
        }
    }
}

/// Un flux qui ne fait rien : il tient la place de la connexion pendant la poignée de main TLS.
struct Inerte;

impl Read for Inerte {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for Inerte {
    fn write(&mut self, tampon: &[u8]) -> io::Result<usize> {
        Ok(tampon.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn verifier(reponse: &Reponse, codes: &[u16], etape: &'static str) -> Resultat<()> {
    if codes.contains(&reponse.code) {
        return Ok(());
    }
    Err(ErreurCourriel::Refus {
        etape,
        reponse: nettoyer(&reponse.code.to_string(), &reponse.lignes.join(" ")),
    })
}

/// Découpe `250-texte` ou `250 texte` : le code, « la réponse continue », et le texte.
fn decouper(ligne: &str) -> Option<(u16, bool, &str)> {
    let code: u16 = ligne.get(..3)?.parse().ok()?;
    match ligne.as_bytes().get(3) {
        None => Some((code, false, "")),
        Some(b' ') => Some((code, false, ligne.get(4..)?)),
        Some(b'-') => Some((code, true, ligne.get(4..)?)),
        Some(_) => None,
    }
}

/// Un texte venu du serveur, prêt à être montré : sans caractère de contrôle, et pas plus de 200 caractères.
fn nettoyer(debut: &str, texte: &str) -> String {
    let propre: String = texte
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let propre = propre.trim();
    let mut sortie = if debut.is_empty() || propre.is_empty() {
        format!("{debut}{propre}")
    } else {
        format!("{debut} {propre}")
    };
    if sortie.chars().count() > 200 {
        sortie = sortie.chars().take(200).collect::<String>() + "…";
    }
    sortie
}

// ---------------------------------------------------------------------------------------------------------------
// Le message
// ---------------------------------------------------------------------------------------------------------------

/// Les secondes depuis 1970 écrites comme l'exige un en-tête `Date` : `Sat, 05 Dec 2026 21:00:00 +0000`.
fn date_rfc2822(secondes: u64) -> String {
    const JOURS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MOIS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let jours = secondes / 86_400;
    let reste = secondes % 86_400;
    // Le 1er janvier 1970 était un jeudi.
    let jour_de_la_semaine = JOURS
        .get(usize::try_from(jours % 7).unwrap_or(0))
        .copied()
        .unwrap_or("Thu");
    // Du nombre de jours au calendrier grégorien (algorithme de Howard Hinnant, valable sur toute l'étendue utile).
    let z = i64::try_from(jours).unwrap_or(0) + 719_468;
    let ere = z.div_euclid(146_097);
    let jour_de_l_ere = z.rem_euclid(146_097);
    let annee_de_l_ere =
        (jour_de_l_ere - jour_de_l_ere / 1_460 + jour_de_l_ere / 36_524 - jour_de_l_ere / 146_096) / 365;
    let jour_de_l_annee = jour_de_l_ere - (365 * annee_de_l_ere + annee_de_l_ere / 4 - annee_de_l_ere / 100);
    let mp = (5 * jour_de_l_annee + 2) / 153;
    let jour = jour_de_l_annee - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = annee_de_l_ere + ere * 400 + i64::from(mois <= 2);
    let nom_du_mois = MOIS
        .get(usize::try_from(mois - 1).unwrap_or(0))
        .copied()
        .unwrap_or("Jan");
    format!(
        "{jour_de_la_semaine}, {jour:02} {nom_du_mois} {annee} {:02}:{:02}:{:02} +0000",
        reste / 3_600,
        reste % 3_600 / 60,
        reste % 60
    )
}

/// Du texte UTF-8 dans un en-tête : un mot encodé (RFC 2047).
fn mot_encode(texte: &str) -> String {
    format!("=?utf-8?B?{}?=", STANDARD.encode(texte))
}

/// Le message de test : du texte UTF-8, le corps en base64 (que tout serveur accepte, avec ou sans `8BITMIME`).
fn message_de_test(de: &str, a: &str, maintenant: SystemTime) -> Vec<u8> {
    let secondes = maintenant.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let nanos = maintenant
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let domaine = de.rsplit_once('@').map_or("aria-vault.local", |(_, d)| d);
    // Un identifiant unique, pas secret : l'heure, le processus et l'expéditeur suffisent.
    let empreinte = Sha256::digest(format!("{secondes}.{nanos}.{}.{de}", std::process::id()));
    let identifiant: String = empreinte.iter().take(12).map(|o| format!("{o:02x}")).collect();
    let corps = "Bonjour,\r\n\r\nCet e-mail confirme que ton coffre Aria Vault peut envoyer des e-mails :\r\n\
                 alertes de connexion, double authentification par e-mail, invitations.\r\n\r\n\
                 Aucune action n'est nécessaire.\r\n\r\n-- \r\nAria Vault\r\n";
    let corps_base64 = STANDARD.encode(corps);
    let mut message = String::new();
    for en_tete in [
        format!("From: Aria Vault <{de}>"),
        format!("To: <{a}>"),
        format!("Subject: {}", mot_encode("Aria Vault : e-mail de test ✓")),
        format!("Date: {}", date_rfc2822(secondes)),
        format!("Message-ID: <{identifiant}@{domaine}>"),
        "MIME-Version: 1.0".to_owned(),
        "Content-Type: text/plain; charset=utf-8".to_owned(),
        "Content-Transfer-Encoding: base64".to_owned(),
    ] {
        message.push_str(&en_tete);
        message.push_str("\r\n");
    }
    message.push_str("\r\n");
    // 76 colonnes par ligne, comme l'exige MIME.
    for morceau in corps_base64.as_bytes().chunks(76) {
        message.push_str(&String::from_utf8_lossy(morceau));
        message.push_str("\r\n");
    }
    message.into_bytes()
}

/// Double le point qui commence une ligne : sinon le serveur y verrait la fin du message.
fn proteger_les_points(message: &[u8]) -> Vec<u8> {
    let mut sortie = Vec::with_capacity(message.len() + 8);
    let mut debut_de_ligne = true;
    for &octet in message {
        if debut_de_ligne && octet == b'.' {
            sortie.push(b'.');
        }
        sortie.push(octet);
        debut_de_ligne = octet == b'\n';
    }
    sortie
}

#[cfg(test)]
mod tests;
