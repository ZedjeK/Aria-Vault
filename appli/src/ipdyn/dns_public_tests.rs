//! Les tests de la requête DNS : des messages construits à la main (compression de noms comprise), et de faux résolveurs
//! UDP locaux. Jamais un vrai résolveur.

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::*;

/// Le nom `vault.exemple.fr` en étiquettes.
const NOM_EN_ETIQUETTES: &[u8] = b"\x05vault\x07exemple\x02fr\x00";

/// Un enregistrement de réponse dont le nom est un renvoi vers la question (octet 12), comme le font les résolveurs.
fn enregistrement(type_: u16, rdata: &[u8]) -> Vec<u8> {
    let mut octets = vec![0xC0, 0x0C];
    octets.extend_from_slice(&type_.to_be_bytes());
    octets.extend_from_slice(&[0x00, 0x01]); // classe IN
    octets.extend_from_slice(&[0x00, 0x00, 0x00, 0x3C]); // 60 s
    octets.extend_from_slice(&u16::try_from(rdata.len()).unwrap().to_be_bytes());
    octets.extend_from_slice(rdata);
    octets
}

fn a(ip: [u8; 4]) -> Vec<u8> {
    enregistrement(1, &ip)
}

/// Une réponse à la question `vault.exemple.fr`.
fn reponse(identifiant: u16, drapeaux: u16, enregistrements: &[Vec<u8>]) -> Vec<u8> {
    let mut octets = Vec::new();
    octets.extend_from_slice(&identifiant.to_be_bytes());
    octets.extend_from_slice(&drapeaux.to_be_bytes());
    octets.extend_from_slice(&[0x00, 0x01]); // une question
    octets.extend_from_slice(&u16::try_from(enregistrements.len()).unwrap().to_be_bytes());
    octets.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    octets.extend_from_slice(NOM_EN_ETIQUETTES);
    octets.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]);
    for e in enregistrements {
        octets.extend_from_slice(e);
    }
    octets
}

/// Un drapeau de réponse ordinaire (QR, RD, RA), avec ce code de réponse.
const fn drapeaux(code: u16) -> u16 {
    0x8180 | code
}

#[test]
fn la_question_est_celle_d_une_requete_a_recursive() {
    let q = question(0xABCD, "vault.exemple.fr").unwrap();
    let mut attendu = vec![
        0xAB, 0xCD, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    attendu.extend_from_slice(NOM_EN_ETIQUETTES);
    attendu.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]);
    assert_eq!(q, attendu);
    assert_eq!(
        question(1, "vault.exemple.fr.").unwrap(),
        question(1, "vault.exemple.fr").unwrap(),
        "le point final ne compte pas"
    );
}

#[test]
fn un_nom_invalide_n_est_pas_envoye() {
    for mauvais in [
        "",
        ".",
        "a..b",
        &"a".repeat(64),
        &format!("{}.fr", "a".repeat(250)),
        "vault.exemple.frè",
        "a b.fr",
    ] {
        // « a b.fr » est de l'ASCII : une étiquette avec une espace n'est pas refusée ici, le résolveur la jugera.
        let resultat = question(1, mauvais);
        if mauvais == "a b.fr" {
            assert!(resultat.is_ok());
        } else {
            assert_eq!(resultat.unwrap_err(), "nom de domaine invalide", "{mauvais:?}");
        }
    }
}

#[test]
fn une_adresse_se_lit_avec_un_nom_compresse() {
    let r = reponse(7, drapeaux(0), &[a([192, 168, 1, 20])]);
    assert_eq!(
        analyser(7, &r).unwrap(),
        Reponse::Adresses(vec![Ipv4Addr::new(192, 168, 1, 20)])
    );
}

#[test]
fn plusieurs_adresses_se_lisent_dans_l_ordre_et_un_cname_est_saute() {
    let cname = enregistrement(5, b"\x05autre\x02fr\x00");
    let r = reponse(7, drapeaux(0), &[cname, a([10, 0, 0, 1]), a([10, 0, 0, 2])]);
    assert_eq!(
        analyser(7, &r).unwrap(),
        Reponse::Adresses(vec![Ipv4Addr::new(10, 0, 0, 1), Ipv4Addr::new(10, 0, 0, 2)])
    );
}

#[test]
fn un_aaaa_n_est_pas_une_adresse_ipv4() {
    let aaaa = enregistrement(28, &[0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    let r = reponse(7, drapeaux(0), &[aaaa]);
    assert_eq!(analyser(7, &r).unwrap(), Reponse::Adresses(vec![]));
}

#[test]
fn un_nom_sans_enregistrement_a_n_a_pas_d_adresse() {
    assert_eq!(
        analyser(7, &reponse(7, drapeaux(0), &[])).unwrap(),
        Reponse::Adresses(vec![])
    );
}

#[test]
fn un_nom_inconnu_se_distingue_d_une_panne() {
    assert_eq!(
        analyser(7, &reponse(7, drapeaux(3), &[])).unwrap(),
        Reponse::Inconnu
    );
    for code in [1, 2, 4, 5] {
        let erreur = analyser(7, &reponse(7, drapeaux(code), &[])).unwrap_err();
        assert_eq!(erreur, format!("le résolveur a répondu avec l'erreur {code}"));
    }
}

#[test]
fn une_reponse_d_une_autre_question_ou_tronquee_est_refusee() {
    let bonne = reponse(7, drapeaux(0), &[a([10, 0, 0, 1])]);
    assert_eq!(
        analyser(8, &bonne).unwrap_err(),
        "le résolveur a répondu à une autre question"
    );
    let tronquee = reponse(7, drapeaux(0) | 0x0200, &[a([10, 0, 0, 1])]);
    assert_eq!(
        analyser(7, &tronquee).unwrap_err(),
        "réponse du résolveur tronquée"
    );
    let question_seule = reponse(7, 0x0100, &[]);
    assert_eq!(
        analyser(7, &question_seule).unwrap_err(),
        "ce n'est pas une réponse"
    );
}

#[test]
fn des_messages_coupes_ou_pieges_ne_font_pas_paniquer() {
    let bonne = reponse(7, drapeaux(0), &[a([10, 0, 0, 1])]);
    // Coupée à chaque longueur : une erreur, jamais un plantage ; et jamais une adresse inventée.
    for coupe in 0..bonne.len() {
        let resultat = analyser(7, &bonne[..coupe]);
        if let Ok(Reponse::Adresses(adresses)) = &resultat {
            assert!(
                adresses.is_empty() || coupe == bonne.len(),
                "coupée à {coupe} : {adresses:?}"
            );
        }
    }
    // Un octet changé n'importe où : pas de panique.
    for place in 0..bonne.len() {
        let mut abimee = bonne.clone();
        abimee[place] ^= 0xFF;
        let _ = analyser(7, &abimee);
    }
    // Un renvoi qui pointe sur lui-même : le nom s'arrête au renvoi, sans le suivre, et le message ne boucle pas.
    let mut boucle = bonne.clone();
    boucle[12] = 0xC0;
    boucle[13] = 0x0C;
    let _ = analyser(7, &boucle);
    // Un nom de plus d'étiquettes qu'il n'en existe : refusé, sans parcourir tout le message.
    let mut trop_d_etiquettes = bonne.clone();
    trop_d_etiquettes.splice(12..12, std::iter::repeat_n([1u8, b'a'], 200).flatten());
    assert!(analyser(7, &trop_d_etiquettes).is_err());
    // Une longueur de donnée qui dépasse le message.
    let mut trop_long = bonne.clone();
    let fin = trop_long.len();
    trop_long[fin - 5] = 0xFF;
    assert!(analyser(7, &trop_long).is_err());
}

/// Un faux résolveur UDP : il répond à chaque question avec ce que `fabrique` fait de l'identifiant, et compte les questions.
fn faux_resolveur(
    fabrique: impl Fn(u16) -> Option<Vec<u8>> + Send + 'static,
) -> (SocketAddr, Arc<AtomicUsize>) {
    let prise = UdpSocket::bind("127.0.0.1:0").unwrap();
    let adresse = prise.local_addr().unwrap();
    let compte = Arc::new(AtomicUsize::new(0));
    let compte_du_fil = Arc::clone(&compte);
    thread::spawn(move || {
        let mut tampon = [0u8; 512];
        while let Ok((n, de)) = prise.recv_from(&mut tampon) {
            if n < 2 {
                continue;
            }
            compte_du_fil.fetch_add(1, Ordering::SeqCst);
            let identifiant = u16::from_be_bytes([tampon[0], tampon[1]]);
            if let Some(octets) = fabrique(identifiant) {
                let _ = prise.send_to(&octets, de);
            }
        }
    });
    (adresse, compte)
}

const COURT: Duration = Duration::from_millis(300);

#[test]
fn le_premier_resolveur_qui_repond_fait_foi() {
    let (premier, n1) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[a([192, 168, 1, 20])])));
    let (second, n2) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[a([10, 9, 9, 9])])));
    let adresses = resoudre_via(&[premier, second], "vault.exemple.fr", COURT).unwrap();
    assert_eq!(adresses, [Ipv4Addr::new(192, 168, 1, 20)]);
    assert_eq!(
        (n1.load(Ordering::SeqCst), n2.load(Ordering::SeqCst)),
        (1, 0),
        "le second n'est pas interrogé"
    );
}

#[test]
fn une_erreur_ou_un_silence_renvoient_au_resolveur_suivant() {
    let (panne, n1) = faux_resolveur(|id| Some(reponse(id, drapeaux(2), &[])));
    let (muet, n2) = faux_resolveur(|_| None);
    let (bon, n3) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[a([172, 16, 0, 9])])));
    let adresses = resoudre_via(&[panne, muet, bon], "vault.exemple.fr", COURT).unwrap();
    assert_eq!(adresses, [Ipv4Addr::new(172, 16, 0, 9)]);
    assert_eq!(
        (
            n1.load(Ordering::SeqCst),
            n2.load(Ordering::SeqCst),
            n3.load(Ordering::SeqCst)
        ),
        (1, 1, 1)
    );
}

#[test]
fn un_nom_inconnu_n_a_pas_d_adresse_et_les_autres_ne_sont_pas_interroges() {
    let (inconnu, _) = faux_resolveur(|id| Some(reponse(id, drapeaux(3), &[])));
    let (autre, n2) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[a([10, 0, 0, 1])])));
    assert_eq!(
        resoudre_via(&[inconnu, autre], "vault.exemple.fr", COURT).unwrap(),
        Vec::<Ipv4Addr>::new()
    );
    assert_eq!(n2.load(Ordering::SeqCst), 0);
}

#[test]
fn une_reponse_d_une_autre_question_est_ignoree_pour_la_suivante() {
    // Un résolveur (ou quelqu'un d'autre) qui répond avec un autre identifiant n'est pas cru.
    let (menteur, _) =
        faux_resolveur(|id| Some(reponse(id.wrapping_add(1), drapeaux(0), &[a([6, 6, 6, 6])])));
    let (bon, _) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[a([192, 168, 0, 5])])));
    assert_eq!(
        resoudre_via(&[menteur, bon], "vault.exemple.fr", COURT).unwrap(),
        [Ipv4Addr::new(192, 168, 0, 5)]
    );
}

#[test]
fn si_tous_echouent_la_derniere_erreur_est_rendue() {
    let (muet, _) = faux_resolveur(|_| None);
    let (panne, _) = faux_resolveur(|id| Some(reponse(id, drapeaux(5), &[])));
    let erreur = resoudre_via(&[muet, panne], "vault.exemple.fr", COURT).unwrap_err();
    assert_eq!(erreur, "le résolveur a répondu avec l'erreur 5");
    let erreur = resoudre_via(&[], "vault.exemple.fr", COURT).unwrap_err();
    assert_eq!(erreur, "aucun résolveur à interroger");
}

#[test]
fn un_silence_est_dit() {
    let (muet, _) = faux_resolveur(|_| None);
    assert_eq!(
        resoudre_via(&[muet], "vault.exemple.fr", COURT).unwrap_err(),
        "le résolveur n'a pas répondu"
    );
}

#[test]
fn un_nom_invalide_ne_part_pas_sur_le_reseau() {
    let (resolveur, compte) = faux_resolveur(|id| Some(reponse(id, drapeaux(0), &[])));
    assert_eq!(
        resoudre_via(&[resolveur], "a..b", COURT).unwrap_err(),
        "nom de domaine invalide"
    );
    assert_eq!(compte.load(Ordering::SeqCst), 0);
}

#[test]
fn les_resolveurs_publics_sont_ceux_de_la_0_8() {
    assert_eq!(RESOLVEURS, ["1.1.1.1:53", "9.9.9.9:53", "8.8.8.8:53"]);
}

/// À lancer à la main : les vrais résolveurs publics répondent, et un nom qui n'existe pas n'a pas d'adresse.
#[test]
#[ignore = "interroge les vrais résolveurs publics (réseau)"]
fn les_vrais_resolveurs_publics_repondent() {
    let adresses = resoudre("example.com").unwrap();
    println!("example.com -> {adresses:?}");
    assert!(!adresses.is_empty());
    let inconnu = resoudre("ce-nom-n-existe-pas-aria-vault-essai.example.invalid").unwrap();
    assert!(inconnu.is_empty(), "{inconnu:?}");
}
