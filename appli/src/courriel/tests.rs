//! Les tests du client d'e-mails : un faux serveur local (en clair, en TLS dès la connexion, ou en STARTTLS), un vrai
//! certificat auto-signé (rcgen) que le client reçoit comme racine de confiance. Jamais un vrai serveur d'e-mails.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use super::*;

const MOT_DE_PASSE: &str = "mot-de-passe-secret-0123";

// ---------------------------------------------------------------------------------------------------------------
// Le faux serveur
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// En clair du début à la fin.
    Clair,
    /// Chiffré dès la connexion.
    Tls,
    /// En clair, puis chiffré sur `STARTTLS`.
    Starttls,
}

#[derive(Clone)]
struct Comportement {
    mode: Mode,
    /// La ligne `AUTH` offerte, ou rien.
    auth: Option<&'static str>,
    /// `STARTTLS` est annoncé (en mode `Starttls`).
    annonce_starttls: bool,
    /// Le serveur refuse ce destinataire.
    refuse_le_destinataire: bool,
    /// Le serveur accepte seulement ce mot de passe.
    mot_de_passe: &'static str,
    /// Réponse d'accueil.
    accueil: &'static str,
    /// Le serveur coupe la connexion après l'accueil.
    coupe_apres_l_accueil: bool,
    /// Le serveur glisse une réponse de plus avec celle de `STARTTLS` (l'attaque classique : ce qui arrive avant le
    /// chiffrement ne doit pas être pris pour du chiffré).
    injecte_avec_starttls: bool,
}

impl Comportement {
    fn nouveau(mode: Mode) -> Self {
        Self {
            mode,
            auth: Some("PLAIN LOGIN"),
            annonce_starttls: true,
            refuse_le_destinataire: false,
            mot_de_passe: MOT_DE_PASSE,
            accueil: "220 faux ESMTP prêt",
            coupe_apres_l_accueil: false,
            injecte_avec_starttls: false,
        }
    }
}

/// Ce que le serveur a vu.
#[derive(Default)]
struct Vu {
    /// Les commandes reçues, dans l'ordre (les mots de passe n'y sont pas).
    commandes: Vec<String>,
    /// Les identifiants reçus : `utilisateur:mot de passe`.
    identifiants: Vec<String>,
    /// Le message reçu après `DATA`.
    message: String,
    /// Le nombre de connexions.
    connexions: usize,
}

struct Faux {
    port: u16,
    vu: Arc<Mutex<Vu>>,
    fil: Option<JoinHandle<()>>,
}

impl Faux {
    /// Attend la fin de la session (le serveur ne sert qu'une connexion).
    fn terminer(mut self) -> Arc<Mutex<Vu>> {
        if let Some(fil) = self.fil.take() {
            fil.join().unwrap();
        }
        Arc::clone(&self.vu)
    }
}

/// Un certificat auto-signé pour `localhost`, avec sa clé : la config TLS du serveur, et le certificat que le client
/// reçoit comme racine.
fn certificat() -> (Arc<ServerConfig>, Certificate) {
    let cle = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    // Une autorité : Windows n'accepte comme racine de confiance qu'un certificat qui peut en être une.
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let signe = params.self_signed(&cle).unwrap();
    let der: CertificateDer<'static> = signe.der().clone();
    let cle_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cle.serialize_der()));
    #[allow(deprecated, reason = "ring, sans post-quantique : décision du 2026-12-05")]
    let fournisseur = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(fournisseur)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der], cle_der)
        .unwrap();
    (
        Arc::new(config),
        Certificate::from_pem(signe.pem().as_bytes()).unwrap(),
    )
}

fn ecrire(flux: &mut BufReader<Box<dyn Flux>>, texte: &str) {
    let dedans = flux.get_mut();
    dedans.write_all(texte.as_bytes()).unwrap();
    dedans.flush().unwrap();
}

fn lire(flux: &mut BufReader<Box<dyn Flux>>) -> Option<String> {
    let mut ligne = String::new();
    match flux.read_line(&mut ligne) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(ligne.trim_end_matches(['\r', '\n']).to_owned()),
    }
}

fn en_tls(flux: &mut BufReader<Box<dyn Flux>>, config: &Arc<ServerConfig>) {
    let clair = std::mem::replace(flux.get_mut(), Box::new(Inerte));
    // `StreamOwned` veut un flux concret : celui-ci est le `TcpStream` que le serveur a reçu.
    let chiffre = StreamOwned::new(ServerConnection::new(Arc::clone(config)).unwrap(), clair);
    *flux = BufReader::new(Box::new(chiffre));
}

fn servir(tcp: TcpStream, comportement: &Comportement, config: &Arc<ServerConfig>, vu: &Arc<Mutex<Vu>>) {
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut flux = BufReader::new(Box::new(tcp) as Box<dyn Flux>);
    let mut chiffre = false;
    if comportement.mode == Mode::Tls {
        en_tls(&mut flux, config);
        chiffre = true;
    }
    ecrire(&mut flux, &format!("{}\r\n", comportement.accueil));
    if comportement.coupe_apres_l_accueil {
        return;
    }
    let mut dans_les_donnees = false;
    while let Some(ligne) = lire(&mut flux) {
        if dans_les_donnees {
            if ligne == "." {
                dans_les_donnees = false;
                ecrire(&mut flux, "250 2.0.0 message accepté\r\n");
            } else {
                let mut vu = vu.lock().unwrap();
                vu.message.push_str(&ligne);
                vu.message.push('\n');
            }
            continue;
        }
        let majuscules = ligne.to_uppercase();
        if majuscules.starts_with("AUTH ") {
            vu.lock()
                .unwrap()
                .commandes
                .push(ligne.split(' ').take(2).collect::<Vec<_>>().join(" "));
        } else {
            vu.lock().unwrap().commandes.push(ligne.clone());
        }
        if majuscules.starts_with("EHLO") {
            let mut reponse = "250-faux.exemple.org\r\n".to_owned();
            if comportement.mode == Mode::Starttls && !chiffre && comportement.annonce_starttls {
                reponse.push_str("250-STARTTLS\r\n");
            }
            if let Some(auth) = comportement.auth {
                reponse.push_str(&format!("250-AUTH {auth}\r\n"));
            }
            reponse.push_str("250 SIZE 10485760\r\n");
            ecrire(&mut flux, &reponse);
        } else if majuscules == "STARTTLS" {
            let reponse = if comportement.injecte_avec_starttls {
                "220 2.0.0 vas-y\r\n250 2.0.0 ceci n'a rien à faire là\r\n"
            } else {
                "220 2.0.0 vas-y\r\n"
            };
            ecrire(&mut flux, reponse);
            en_tls(&mut flux, config);
            chiffre = true;
        } else if let Some(jeton) = ligne.strip_prefix("AUTH PLAIN ") {
            let decode = String::from_utf8(STANDARD.decode(jeton).unwrap()).unwrap();
            let mut champs = decode.split('\0').skip(1);
            let (utilisateur, mot_de_passe) = (champs.next().unwrap(), champs.next().unwrap());
            vu.lock()
                .unwrap()
                .identifiants
                .push(format!("{utilisateur}:{mot_de_passe}"));
            let ok = mot_de_passe == comportement.mot_de_passe;
            ecrire(
                &mut flux,
                if ok {
                    "235 2.7.0 ok\r\n"
                } else {
                    "535 5.7.8 identifiants refusés\r\n"
                },
            );
        } else if majuscules == "AUTH LOGIN" {
            ecrire(&mut flux, "334 VXNlcm5hbWU6\r\n");
            let utilisateur = String::from_utf8(STANDARD.decode(lire(&mut flux).unwrap()).unwrap()).unwrap();
            ecrire(&mut flux, "334 UGFzc3dvcmQ6\r\n");
            let mot_de_passe = String::from_utf8(STANDARD.decode(lire(&mut flux).unwrap()).unwrap()).unwrap();
            vu.lock()
                .unwrap()
                .identifiants
                .push(format!("{utilisateur}:{mot_de_passe}"));
            let ok = mot_de_passe == comportement.mot_de_passe;
            ecrire(
                &mut flux,
                if ok {
                    "235 2.7.0 ok\r\n"
                } else {
                    "535 5.7.8 identifiants refusés\r\n"
                },
            );
        } else if majuscules.starts_with("MAIL FROM:") {
            ecrire(&mut flux, "250 2.1.0 ok\r\n");
        } else if majuscules.starts_with("RCPT TO:") {
            let reponse = if comportement.refuse_le_destinataire {
                "550 5.1.1 pas de boîte à cette adresse\r\n"
            } else {
                "250 2.1.5 ok\r\n"
            };
            ecrire(&mut flux, reponse);
        } else if majuscules == "DATA" {
            dans_les_donnees = true;
            ecrire(&mut flux, "354 envoie\r\n");
        } else if majuscules == "QUIT" {
            ecrire(&mut flux, "221 2.0.0 au revoir\r\n");
            return;
        } else {
            ecrire(&mut flux, "502 5.5.1 commande inconnue\r\n");
        }
    }
}

fn demarrer(comportement: Comportement) -> (Faux, Arc<ServerConfig>, Certificate) {
    let (config, racine) = certificat();
    let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ecoute.local_addr().unwrap().port();
    let vu = Arc::new(Mutex::new(Vu::default()));
    let (vu_du_fil, config_du_fil) = (Arc::clone(&vu), Arc::clone(&config));
    let fil = thread::spawn(move || {
        if let Ok((tcp, _)) = ecoute.accept() {
            vu_du_fil.lock().unwrap().connexions += 1;
            servir(tcp, &comportement, &config_du_fil, &vu_du_fil);
        }
    });
    (
        Faux {
            port,
            vu,
            fil: Some(fil),
        },
        config,
        racine,
    )
}

fn serveur(faux: &Faux, securite: Securite, avec_identifiants: bool) -> Serveur {
    Serveur {
        hote: "localhost".to_owned(),
        port: faux.port,
        securite,
        utilisateur: avec_identifiants.then(|| "moi@exemple.org".to_owned()),
        mot_de_passe: avec_identifiants.then(|| MOT_DE_PASSE.to_owned()),
        de: "moi@exemple.org".to_owned(),
    }
}

const DEST: &str = "toi@exemple.org";

fn envoyer(serveur: &Serveur, racine: &Certificate) -> Resultat<()> {
    tester_avec(
        serveur,
        DEST,
        Some(racine),
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Le dialogue
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn un_envoi_en_clair_sans_identification_suit_le_dialogue_de_la_norme() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Clair));
    envoyer(&serveur(&faux, Securite::Aucune, false), &racine).unwrap();
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert_eq!(
        vu.commandes,
        [
            "EHLO aria-vault.local",
            "MAIL FROM:<moi@exemple.org>",
            "RCPT TO:<toi@exemple.org>",
            "DATA",
            "QUIT"
        ]
    );
    assert!(vu.identifiants.is_empty());
    assert!(vu.message.contains("From: Aria Vault <moi@exemple.org>"));
    assert!(vu.message.contains("To: <toi@exemple.org>"));
    assert!(vu.message.contains("Subject: =?utf-8?B?"));
}

#[test]
fn le_corps_du_message_recu_se_decode_en_texte() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Clair));
    envoyer(&serveur(&faux, Securite::Aucune, false), &racine).unwrap();
    let vu = faux.terminer();
    let message = vu.lock().unwrap().message.clone();
    let (_, corps) = message.split_once("\n\n").unwrap();
    let decode = STANDARD.decode(corps.replace('\n', "")).unwrap();
    let texte = String::from_utf8(decode).unwrap();
    assert!(texte.contains("ton coffre Aria Vault peut envoyer des e-mails"));
}

#[test]
fn en_tls_des_la_connexion_l_identification_passe_par_plain() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Tls));
    envoyer(&serveur(&faux, Securite::ForceTls, true), &racine).unwrap();
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert_eq!(vu.identifiants, ["moi@exemple.org:mot-de-passe-secret-0123"]);
    assert_eq!(
        vu.commandes[1], "AUTH PLAIN",
        "PLAIN est préféré quand le serveur l'offre"
    );
}

#[test]
fn en_starttls_on_se_presente_deux_fois_et_on_s_identifie_apres_le_chiffrement() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Starttls));
    envoyer(&serveur(&faux, Securite::Starttls, true), &racine).unwrap();
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert_eq!(
        vu.commandes,
        [
            "EHLO aria-vault.local",
            "STARTTLS",
            "EHLO aria-vault.local",
            "AUTH PLAIN",
            "MAIL FROM:<moi@exemple.org>",
            "RCPT TO:<toi@exemple.org>",
            "DATA",
            "QUIT"
        ],
        "aucune identification avant STARTTLS"
    );
    assert_eq!(vu.identifiants.len(), 1);
}

#[test]
fn des_donnees_glissees_avant_le_chiffrement_arretent_tout() {
    let mut comportement = Comportement::nouveau(Mode::Starttls);
    comportement.injecte_avec_starttls = true;
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::Starttls, true), &racine).unwrap_err();
    assert_eq!(
        erreur,
        ErreurCourriel::Protocole("le serveur a envoyé des données avant le chiffrement".to_owned())
    );
    let vu = faux.terminer();
    assert!(vu.lock().unwrap().identifiants.is_empty());
}

#[test]
fn login_sert_quand_le_serveur_n_offre_pas_plain() {
    let mut comportement = Comportement::nouveau(Mode::Tls);
    comportement.auth = Some("LOGIN");
    let (faux, _, racine) = demarrer(comportement);
    envoyer(&serveur(&faux, Securite::ForceTls, true), &racine).unwrap();
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert_eq!(vu.identifiants, ["moi@exemple.org:mot-de-passe-secret-0123"]);
    assert!(vu.commandes.contains(&"AUTH LOGIN".to_owned()));
}

#[test]
fn sans_extension_auth_le_client_tente_plain_comme_la_0_8() {
    let mut comportement = Comportement::nouveau(Mode::Tls);
    comportement.auth = None;
    let (faux, _, racine) = demarrer(comportement);
    envoyer(&serveur(&faux, Securite::ForceTls, true), &racine).unwrap();
    let vu = faux.terminer();
    assert_eq!(vu.lock().unwrap().identifiants.len(), 1);
}

#[test]
fn starttls_non_annonce_est_refuse_sans_rien_envoyer_de_secret() {
    let mut comportement = Comportement::nouveau(Mode::Starttls);
    comportement.annonce_starttls = false;
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::Starttls, true), &racine).unwrap_err();
    assert_eq!(erreur, ErreurCourriel::StarttlsAbsent);
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert!(
        vu.identifiants.is_empty(),
        "le mot de passe n'est jamais parti en clair"
    );
    assert_eq!(vu.commandes, ["EHLO aria-vault.local"]);
}

#[test]
fn un_mauvais_mot_de_passe_est_dit_sans_jamais_le_citer() {
    let mut comportement = Comportement::nouveau(Mode::Tls);
    comportement.mot_de_passe = "un-autre-mot-de-passe";
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::ForceTls, true), &racine).unwrap_err();
    assert!(matches!(erreur, ErreurCourriel::Identification(_)));
    let message = erreur.to_string();
    assert!(message.contains("identification refusée"));
    assert!(
        message.contains("535"),
        "la réponse du serveur est citée : {message}"
    );
    assert!(!message.contains(MOT_DE_PASSE));
    drop(faux.terminer());
}

#[test]
fn un_destinataire_refuse_est_dit_avec_la_reponse_du_serveur() {
    let mut comportement = Comportement::nouveau(Mode::Clair);
    comportement.refuse_le_destinataire = true;
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::Aucune, false), &racine).unwrap_err();
    assert_eq!(
        erreur.to_string(),
        "destinataire refusé : 550 5.1.1 pas de boîte à cette adresse"
    );
    drop(faux.terminer());
}

#[test]
fn un_accueil_qui_refuse_arrete_tout() {
    let mut comportement = Comportement::nouveau(Mode::Clair);
    comportement.accueil = "421 4.3.2 service indisponible";
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::Aucune, false), &racine).unwrap_err();
    assert_eq!(
        erreur.to_string(),
        "accueil refusé : 421 4.3.2 service indisponible"
    );
    drop(faux.terminer());
}

#[test]
fn un_serveur_qui_coupe_la_connexion_est_dit() {
    let mut comportement = Comportement::nouveau(Mode::Clair);
    comportement.coupe_apres_l_accueil = true;
    let (faux, _, racine) = demarrer(comportement);
    let erreur = envoyer(&serveur(&faux, Securite::Aucune, false), &racine).unwrap_err();
    assert!(matches!(erreur, ErreurCourriel::Protocole(_)), "{erreur}");
    drop(faux.terminer());
}

#[test]
fn le_mot_de_passe_ne_part_jamais_sans_chiffrement() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Clair));
    let erreur = envoyer(&serveur(&faux, Securite::Aucune, true), &racine).unwrap_err();
    assert_eq!(erreur, ErreurCourriel::MotDePasseEnClair);
    // Le client n'a même pas ouvert la connexion : débloquer le serveur qui attend.
    drop(TcpStream::connect(("127.0.0.1", faux.port)));
    let vu = faux.terminer();
    let vu = vu.lock().unwrap();
    assert!(vu.identifiants.is_empty());
    assert!(vu.commandes.is_empty());
}

#[test]
fn un_certificat_inconnu_est_refuse() {
    // Sans la racine de confiance que le test donne d'ordinaire, le certificat auto-signé n'est pas accepté.
    let (faux, _, _) = demarrer(Comportement::nouveau(Mode::Tls));
    let s = serveur(&faux, Securite::ForceTls, true);
    let erreur = tester_avec(&s, DEST, None, SystemTime::UNIX_EPOCH).unwrap_err();
    assert!(matches!(erreur, ErreurCourriel::Tls(_)), "{erreur}");
    drop(faux.terminer());
}

#[test]
fn un_delai_depasse_est_dit() {
    let (faux, _, racine) = demarrer(Comportement::nouveau(Mode::Clair));
    let s = serveur(&faux, Securite::Aucune, false);
    // Un délai déjà écoulé : la première lecture le constate.
    let erreur = {
        let fin = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
        let mut session = Session::ouvrir(&s, Some(&racine), fin).unwrap();
        session.attendre(220, "accueil").unwrap_err()
    };
    assert_eq!(erreur, ErreurCourriel::Delai);
    drop(faux.terminer());
}

#[test]
fn un_nom_de_serveur_introuvable_est_dit() {
    let s = Serveur {
        hote: "serveur-qui-n-existe-pas.invalid".to_owned(),
        port: 587,
        securite: Securite::Starttls,
        utilisateur: None,
        mot_de_passe: None,
        de: "moi@exemple.org".to_owned(),
    };
    let erreur = tester(&s, DEST).unwrap_err();
    assert!(
        matches!(&erreur, ErreurCourriel::Connexion { adresse, .. } if adresse == "serveur-qui-n-existe-pas.invalid:587"),
        "{erreur}"
    );
}

#[test]
fn le_debug_du_serveur_ne_montre_pas_le_mot_de_passe() {
    let (faux, _, _) = demarrer(Comportement::nouveau(Mode::Clair));
    let formate = format!("{:?}", serveur(&faux, Securite::Starttls, true));
    assert!(formate.contains("moi@exemple.org"));
    assert!(!formate.contains(MOT_DE_PASSE));
    drop(TcpStream::connect(("127.0.0.1", faux.port)));
    drop(faux.terminer());
}

// ---------------------------------------------------------------------------------------------------------------
// Les adresses, les réponses, le message
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn une_adresse_qui_pourrait_injecter_une_commande_est_refusee_avant_toute_connexion() {
    for mauvaise in [
        "",
        "sans-arobase",
        "@exemple.org",
        "nom@",
        "a@b@c",
        "avec espace@exemple.org",
        "a@exemple.org\r\nRCPT TO:<autre@exemple.org>",
        "<a@exemple.org>",
        "a\u{0}@exemple.org",
    ] {
        assert!(adresse_sure(mauvaise).is_err(), "refusée : {mauvaise:?}");
    }
    assert!(adresse_sure("moi@exemple.org").is_ok());
    assert!(adresse_sure("prenom.nom+tag@sous.exemple.org").is_ok());
    // Une erreur d'adresse arrive avant toute connexion : ce serveur-là n'existe pas.
    let s = Serveur {
        hote: "serveur-qui-n-existe-pas.invalid".to_owned(),
        port: 587,
        securite: Securite::Starttls,
        utilisateur: None,
        mot_de_passe: None,
        de: "moi@exemple.org".to_owned(),
    };
    assert!(matches!(
        tester(&s, "x@y\r\nDATA"),
        Err(ErreurCourriel::Adresse(_))
    ));
}

#[test]
fn les_reponses_se_decoupent_en_code_suite_et_texte() {
    assert_eq!(decouper("250 ok"), Some((250, false, "ok")));
    assert_eq!(decouper("250-SIZE 100"), Some((250, true, "SIZE 100")));
    assert_eq!(decouper("354"), Some((354, false, "")));
    assert_eq!(decouper("25"), None);
    assert_eq!(decouper("abc ok"), None);
    assert_eq!(decouper("250xok"), None);
    assert_eq!(decouper(""), None);
    // Un caractère multi-octet à la frontière ne fait pas paniquer.
    assert_eq!(decouper("25é suite"), None);
}

#[test]
fn un_texte_du_serveur_est_nettoye_et_tronque() {
    assert_eq!(nettoyer("535", "5.7.8\u{7} refusé\u{0}"), "535 5.7.8  refusé");
    let long = "x".repeat(500);
    let sortie = nettoyer("550", &long);
    assert_eq!(sortie.chars().count(), 201);
    assert!(sortie.ends_with('…'));
    assert_eq!(nettoyer("", "texte"), "texte");
}

#[test]
fn la_securite_se_lit_dans_le_reglage_et_a_son_port() {
    assert_eq!(Securite::depuis_le_reglage("starttls"), Some(Securite::Starttls));
    assert_eq!(Securite::depuis_le_reglage("force_tls"), Some(Securite::ForceTls));
    assert_eq!(Securite::depuis_le_reglage("off"), Some(Securite::Aucune));
    assert_eq!(Securite::depuis_le_reglage("tls"), None);
    assert_eq!(Securite::Starttls.port_par_defaut(), 587);
    assert_eq!(Securite::ForceTls.port_par_defaut(), 465);
    assert_eq!(Securite::Aucune.port_par_defaut(), 25);
}

#[test]
fn la_date_est_celle_de_l_en_tete_date() {
    assert_eq!(date_rfc2822(0), "Thu, 01 Jan 1970 00:00:00 +0000");
    assert_eq!(date_rfc2822(1_000_000_000), "Sun, 09 Sep 2001 01:46:40 +0000");
    assert_eq!(
        date_rfc2822(951_782_400),
        "Tue, 29 Feb 2000 00:00:00 +0000",
        "année bissextile, siècle bissextile"
    );
    assert_eq!(date_rfc2822(1_709_164_800), "Thu, 29 Feb 2024 00:00:00 +0000");
    assert_eq!(date_rfc2822(1_709_251_199), "Thu, 29 Feb 2024 23:59:59 +0000");
    assert_eq!(date_rfc2822(1_709_251_200), "Fri, 01 Mar 2024 00:00:00 +0000");
    assert_eq!(date_rfc2822(4_102_444_799), "Thu, 31 Dec 2099 23:59:59 +0000");
}

#[test]
fn le_message_est_en_ascii_dans_ses_en_tetes_et_en_base64_dans_son_corps() {
    let message = message_de_test("moi@exemple.org", "toi@exemple.org", SystemTime::UNIX_EPOCH);
    let texte = String::from_utf8(message).unwrap();
    assert!(texte.is_ascii(), "rien de non ASCII ne part tel quel");
    assert!(texte.contains("\r\n\r\n"), "les en-têtes sont séparés du corps");
    assert!(
        !texte.replace("\r\n", "").contains(['\r', '\n']),
        "fins de ligne CRLF seulement"
    );
    assert!(texte.lines().all(|l| l.len() <= 78), "lignes courtes : {texte}");
    assert!(texte.contains("Date: Thu, 01 Jan 1970 00:00:00 +0000\r\n"));
    assert!(texte.contains("Content-Transfer-Encoding: base64\r\n"));
    assert!(texte.contains("Message-ID: <") && texte.contains("@exemple.org>\r\n"));
    // Le sujet décodé garde ses accents et sa coche.
    let sujet = texte.lines().find(|l| l.starts_with("Subject: ")).unwrap();
    let mot = sujet
        .trim_start_matches("Subject: =?utf-8?B?")
        .trim_end_matches("?=");
    assert_eq!(
        String::from_utf8(STANDARD.decode(mot).unwrap()).unwrap(),
        "Aria Vault : e-mail de test ✓"
    );
}

#[test]
fn deux_messages_n_ont_pas_le_meme_identifiant() {
    let a = message_de_test("moi@exemple.org", "toi@exemple.org", SystemTime::UNIX_EPOCH);
    let b = message_de_test(
        "moi@exemple.org",
        "toi@exemple.org",
        SystemTime::UNIX_EPOCH + Duration::from_micros(1),
    );
    assert_ne!(a, b);
}

#[test]
fn un_point_en_debut_de_ligne_est_double() {
    assert_eq!(
        proteger_les_points(b".a\r\nb\r\n.\r\n..c\r\nd.e\r\n"),
        b"..a\r\nb\r\n..\r\n...c\r\nd.e\r\n"
    );
    assert_eq!(proteger_les_points(b""), b"");
    assert_eq!(proteger_les_points(b"sans point\r\n"), b"sans point\r\n");
}
