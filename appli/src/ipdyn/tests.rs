//! Les tests du veilleur : un faux réseau, un faux fournisseur DNS, une horloge qu'on avance. Rien ne touche un vrai
//! fournisseur ni un vrai résolveur.

use std::cell::RefCell;
use std::sync::Mutex;

use time::macros::datetime;

use super::*;
use crate::dns::{ErreurDns, Pose};

const DOMAINE: &str = "vault.exemple.fr";

fn ip(a: u8, b: u8, c: u8, d: u8) -> Ipv4Addr {
    Ipv4Addr::new(a, b, c, d)
}

struct FauxReseau {
    locale: Result<Locale, String>,
    resolu: RefCell<Result<Vec<Ipv4Addr>, String>>,
    demandes: RefCell<Vec<String>>,
}

impl FauxReseau {
    fn avec(adresse: Ipv4Addr) -> Self {
        Self {
            locale: Ok(Locale {
                ip: adresse,
                interface: "Ethernet".to_owned(),
                mac: "3C-52-82-AA-BB-CC".to_owned(),
            }),
            resolu: RefCell::new(Ok(vec![])),
            demandes: RefCell::new(Vec::new()),
        }
    }
}

impl Reseau for FauxReseau {
    fn locale(&self) -> Result<Locale, String> {
        self.locale.clone()
    }
    fn resoudre(&self, hote: &str) -> Result<Vec<Ipv4Addr>, String> {
        self.demandes.borrow_mut().push(hote.to_owned());
        self.resolu.borrow().clone()
    }
}

/// Un fournisseur dont on règle ce que `lire_a` rend, et qui note ce qu'on lui publie.
struct FauxDns {
    lue: Mutex<Result<Option<Ipv4Addr>, ErreurDns>>,
    publier_ok: bool,
    publications: Mutex<Vec<(String, Ipv4Addr)>>,
    dns_public: bool,
}

impl FauxDns {
    fn nouveau(lue: Option<Ipv4Addr>) -> Self {
        Self {
            lue: Mutex::new(Ok(lue)),
            publier_ok: true,
            publications: Mutex::new(Vec::new()),
            dns_public: false,
        }
    }
    fn publications(&self) -> Vec<(String, Ipv4Addr)> {
        self.publications.lock().unwrap().clone()
    }
}

fn refus(statut: u16) -> ErreurDns {
    ErreurDns::Refus {
        fournisseur: "Faux",
        statut,
        detail: String::new(),
    }
}

impl Dns for FauxDns {
    fn poser_txt(&self, _: &str, _: &str) -> Result<Pose, ErreurDns> {
        Err(refus(500))
    }
    fn retirer_txt(&self, _: &Pose) -> Result<(), ErreurDns> {
        Err(refus(500))
    }
    fn lire_a(&self, _: &str) -> Result<Option<Ipv4Addr>, ErreurDns> {
        self.lue.lock().unwrap().clone()
    }
    fn publier_a(&self, domaine: &str, adresse: Ipv4Addr) -> Result<(), ErreurDns> {
        if self.publier_ok {
            self.publications
                .lock()
                .unwrap()
                .push((domaine.to_owned(), adresse));
            Ok(())
        } else {
            Err(refus(403))
        }
    }
    fn lecture_par_dns_public(&self) -> bool {
        self.dns_public
    }
}

static HORLOGE: Mutex<OffsetDateTime> = Mutex::new(datetime!(2026-12-05 21:00:00 UTC));

fn maintenant() -> OffsetDateTime {
    *HORLOGE.lock().unwrap()
}

/// Un veilleur avec sa propre horloge : chaque test règle la sienne (ils tournent en parallèle, d'où une horloge par veilleur
/// plutôt qu'une seule globale).
fn veilleur(reseau: FauxReseau) -> Veilleur<FauxReseau> {
    Veilleur::avec_horloge(reseau, maintenant)
}

/// Une horloge globale partagée : les tests qui l'avancent s'exécutent l'un après l'autre.
static VERROU_D_HORLOGE: Mutex<()> = Mutex::new(());

fn regler_l_heure(h: OffsetDateTime) {
    *HORLOGE.lock().unwrap() = h;
}

#[test]
fn une_adresse_privee_differente_est_publiee() {
    let _h = VERROU_D_HORLOGE.lock().unwrap();
    regler_l_heure(datetime!(2026-12-05 21:00:00 UTC));
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    let message = v.verifier(Some(&dns), DOMAINE, true).unwrap().unwrap();
    assert_eq!(
        message,
        "Adresse de vault.exemple.fr mise à jour : 192.168.1.20 → 192.168.1.77"
    );
    assert_eq!(dns.publications(), [(DOMAINE.to_owned(), ip(192, 168, 1, 77))]);
    let e = v.etat();
    assert_eq!(e.publiee, Some(ip(192, 168, 1, 77)));
    assert_eq!(e.verifie.as_deref(), Some("2026-12-05T21:00:00Z"));
    assert_eq!(e.modifie.as_deref(), Some("2026-12-05T21:00:00Z"));
    assert_eq!((e.erreur.as_deref(), e.avertissement.as_deref()), (None, None));
    assert_eq!(e.locale.as_ref().unwrap().mac, "3C-52-82-AA-BB-CC");
}

#[test]
fn sans_enregistrement_l_adresse_est_publiee_pour_la_premiere_fois() {
    let mut v = veilleur(FauxReseau::avec(ip(10, 0, 0, 5)));
    let dns = FauxDns::nouveau(None);
    assert_eq!(
        v.verifier(Some(&dns), DOMAINE, true).unwrap().unwrap(),
        "Adresse de vault.exemple.fr publiée : 10.0.0.5"
    );
}

#[test]
fn une_adresse_deja_a_jour_ne_fait_aucun_appel() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 77)));
    assert_eq!(v.verifier(Some(&dns), DOMAINE, true).unwrap(), None);
    assert!(dns.publications().is_empty());
    assert_eq!(v.etat().modifie, None, "rien n'a été modifié");
    assert_eq!(v.etat().publiee, Some(ip(192, 168, 1, 77)));
}

#[test]
fn la_publication_desactivee_lit_mais_ne_touche_a_rien() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    assert_eq!(v.verifier(Some(&dns), DOMAINE, false).unwrap(), None);
    assert!(dns.publications().is_empty());
    let e = v.etat();
    assert!(!e.actif);
    assert_eq!(
        e.publiee,
        Some(ip(192, 168, 1, 20)),
        "l'adresse publiée est lue quand même"
    );
    assert!(e.verifie.is_some());
}

#[test]
fn une_adresse_qui_n_est_pas_du_reseau_local_n_est_jamais_publiee() {
    for non_privee in [
        ip(8, 8, 4, 4),
        ip(100, 64, 0, 1),
        ip(172, 32, 0, 1),
        ip(169, 254, 1, 1),
        ip(192, 169, 1, 1),
        ip(11, 0, 0, 1),
    ] {
        let mut v = veilleur(FauxReseau::avec(non_privee));
        let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
        assert_eq!(
            v.verifier(Some(&dns), DOMAINE, true).unwrap(),
            None,
            "{non_privee}"
        );
        assert!(dns.publications().is_empty(), "{non_privee} a été publiée");
        let avertissement = v.etat().avertissement.clone().unwrap();
        assert!(
            avertissement.contains(&non_privee.to_string()) && avertissement.contains("rien n'est publié")
        );
    }
}

#[test]
fn les_trois_plages_privees_sont_publiables() {
    for privee in [
        ip(10, 0, 0, 1),
        ip(10, 255, 255, 254),
        ip(172, 16, 0, 1),
        ip(172, 31, 255, 254),
        ip(192, 168, 0, 1),
        ip(192, 168, 255, 254),
    ] {
        assert!(publiable(privee), "{privee}");
    }
    for publique in [
        ip(172, 15, 0, 1),
        ip(172, 32, 0, 1),
        ip(192, 167, 0, 1),
        ip(127, 0, 0, 1),
        ip(0, 0, 0, 0),
    ] {
        assert!(!publiable(publique), "{publique}");
    }
}

#[test]
fn pas_encore_configure_seule_la_carte_est_relevee() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    assert_eq!(v.verifier(None, DOMAINE, true).unwrap(), None);
    let e = v.etat();
    assert!(e.locale.is_some());
    assert_eq!((e.publiee, e.verifie.as_deref()), (None, None));
}

#[test]
fn le_cache_du_dns_ne_fait_pas_republier_l_adresse_qu_on_vient_de_publier() {
    let _h = VERROU_D_HORLOGE.lock().unwrap();
    regler_l_heure(datetime!(2026-12-05 21:00:00 UTC));
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    assert!(v.verifier(Some(&dns), DOMAINE, true).unwrap().is_some());
    // Dix minutes plus tard, la lecture donne encore l'ancienne adresse (cache) : on ne republie pas.
    regler_l_heure(datetime!(2026-12-05 21:10:00 UTC));
    assert_eq!(v.verifier(Some(&dns), DOMAINE, true).unwrap(), None);
    assert_eq!(dns.publications().len(), 1);
    assert_eq!(
        v.etat().publiee,
        Some(ip(192, 168, 1, 20)),
        "ce que le fournisseur dit, pas ce qu'on espère"
    );
    // Au-delà de deux intervalles, on republie.
    regler_l_heure(datetime!(2026-12-05 21:20:00 UTC));
    assert!(v.verifier(Some(&dns), DOMAINE, true).unwrap().is_some());
    assert_eq!(dns.publications().len(), 2);
}

#[test]
fn une_nouvelle_adresse_est_publiee_meme_juste_apres_une_publication() {
    let _h = VERROU_D_HORLOGE.lock().unwrap();
    regler_l_heure(datetime!(2026-12-05 21:00:00 UTC));
    let mut v = Veilleur::avec_horloge(FauxReseau::avec(ip(192, 168, 1, 77)), maintenant);
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    assert!(v.verifier(Some(&dns), DOMAINE, true).unwrap().is_some());
    // Le PC change d'adresse deux minutes après : ce n'est pas l'adresse déjà publiée, on publie tout de suite.
    v.reseau = FauxReseau::avec(ip(192, 168, 1, 99));
    regler_l_heure(datetime!(2026-12-05 21:02:00 UTC));
    assert!(v.verifier(Some(&dns), DOMAINE, true).unwrap().is_some());
    assert_eq!(dns.publications().last().unwrap().1, ip(192, 168, 1, 99));
}

#[test]
fn chez_duckdns_l_adresse_publiee_se_lit_par_le_dns_public() {
    let reseau = FauxReseau::avec(ip(192, 168, 1, 77));
    *reseau.resolu.borrow_mut() = Ok(vec![ip(192, 168, 1, 20)]);
    let mut v = veilleur(reseau);
    let mut dns = FauxDns::nouveau(None);
    dns.dns_public = true;
    // `lire_a` rendrait une erreur si on s'en servait : ce n'est pas le cas.
    *dns.lue.lock().unwrap() = Err(refus(500));
    let message = v.verifier(Some(&dns), DOMAINE, true).unwrap().unwrap();
    assert!(message.contains("192.168.1.20 → 192.168.1.77"), "{message}");
    assert_eq!(v.reseau.demandes.borrow().as_slice(), [DOMAINE]);
}

#[test]
fn le_dns_public_sans_adresse_veut_dire_pas_encore_publiee() {
    let reseau = FauxReseau::avec(ip(192, 168, 1, 77));
    let mut v = veilleur(reseau);
    let mut dns = FauxDns::nouveau(None);
    dns.dns_public = true;
    assert_eq!(
        v.verifier(Some(&dns), DOMAINE, true).unwrap().unwrap(),
        "Adresse de vault.exemple.fr publiée : 192.168.1.77"
    );
}

#[test]
fn une_lecture_qui_echoue_est_dite_et_rien_n_est_publie() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(None);
    *dns.lue.lock().unwrap() = Err(refus(401));
    let erreur = v.verifier(Some(&dns), DOMAINE, true).unwrap_err();
    assert!(erreur.starts_with("lecture de l'adresse publiée : "), "{erreur}");
    assert_eq!(v.etat().erreur.as_deref(), Some(erreur.as_str()));
    assert!(dns.publications().is_empty());
}

#[test]
fn une_lecture_par_dns_public_qui_echoue_est_dite() {
    let reseau = FauxReseau::avec(ip(192, 168, 1, 77));
    *reseau.resolu.borrow_mut() = Err("le résolveur n'a pas répondu".to_owned());
    let mut v = veilleur(reseau);
    let mut dns = FauxDns::nouveau(None);
    dns.dns_public = true;
    assert_eq!(
        v.verifier(Some(&dns), DOMAINE, true).unwrap_err(),
        "lecture de l'adresse publiée : le résolveur n'a pas répondu"
    );
}

#[test]
fn une_publication_refusee_est_dite_et_la_suivante_reessaie() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let mut dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    dns.publier_ok = false;
    let erreur = v.verifier(Some(&dns), DOMAINE, true).unwrap_err();
    assert!(
        erreur.starts_with("mise à jour de l'adresse chez le fournisseur : "),
        "{erreur}"
    );
    assert_eq!(v.etat().modifie, None);
    // Le fournisseur répond de nouveau : la passe suivante publie, l'échec n'a pas posé de délai.
    dns.publier_ok = true;
    assert!(v.verifier(Some(&dns), DOMAINE, true).unwrap().is_some());
    assert_eq!(
        v.etat().erreur,
        None,
        "l'erreur est effacée par une passe réussie"
    );
}

#[test]
fn sans_carte_reseau_l_adresse_publiee_se_lit_mais_rien_n_est_publie() {
    let mut reseau = FauxReseau::avec(ip(192, 168, 1, 77));
    reseau.locale = Err("aucune connexion réseau".to_owned());
    let mut v = veilleur(reseau);
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    assert_eq!(
        v.verifier(Some(&dns), DOMAINE, true).unwrap_err(),
        "aucune connexion réseau"
    );
    assert!(dns.publications().is_empty());
    assert_eq!(v.etat().publiee, Some(ip(192, 168, 1, 20)));
    // Et si la publication est désactivée, l'absence de carte n'est pas une erreur.
    assert_eq!(v.verifier(Some(&dns), DOMAINE, false).unwrap(), None);
}

#[test]
fn les_reponses_de_l_etat_se_serialisent_comme_l_interface_les_lit() {
    let mut v = veilleur(FauxReseau::avec(ip(192, 168, 1, 77)));
    let dns = FauxDns::nouveau(Some(ip(192, 168, 1, 20)));
    let _ = v.verifier(Some(&dns), DOMAINE, true);
    let json = serde_json::to_value(v.etat()).unwrap();
    assert_eq!(json["locale"]["ip"], "192.168.1.77");
    assert_eq!(json["locale"]["interface"], "Ethernet");
    assert_eq!(json["publiee"], "192.168.1.77");
    assert_eq!(json["actif"], true);
    assert!(json["erreur"].is_null());
}

#[test]
fn l_intervalle_est_de_dix_minutes() {
    assert_eq!(INTERVALLE, Duration::from_secs(600));
}
