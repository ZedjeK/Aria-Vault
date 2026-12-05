//! Les tests du chiffrement des sauvegardes. Le coût de scrypt est petit (`LOG_N_ESSAI`) partout où le test ne porte pas
//! sur lui : à `LOG_N` (128 Mo), chaque dérivation de clé prend de quoi ralentir toute la suite.
//!
//! Le format est celui de la 0.8.x : un vecteur produit par une implémentation indépendante (Python, d'après le source
//! du paquet Go) est relu ici, avec les paramètres de production.

use super::*;

const MAGIE: &[u8; 8] = MAGIE_SAUVEGARDE;
const PHRASE: &str = "une phrase de passe d'essai";
/// log2 de N pour les essais : 16 Mo, quelques millisecondes.
const LOG_N_ESSAI: u8 = 14;

fn clair(n: usize) -> Vec<u8> {
    (0..n).map(|i| u8::try_from((i * 7 + 3) % 251).unwrap()).collect()
}

fn chiffre(clair: &[u8]) -> Vec<u8> {
    let mut sortie = Vec::new();
    chiffrer_avec(&mut sortie, &mut &*clair, PHRASE, MAGIE, LOG_N_ESSAI).unwrap();
    sortie
}

fn dechiffre(chiffre: &[u8], phrase: &str) -> Result<Vec<u8>, ErreurChiffre> {
    let mut sortie = Vec::new();
    dechiffrer(&mut sortie, &mut &*chiffre, phrase, MAGIE).map(|()| sortie)
}

#[test]
fn le_clair_revient_tel_quel_quelle_que_soit_sa_taille() {
    // Autour des frontières de bloc : vide, un octet, un bloc moins un, un bloc, un bloc plus un, plusieurs blocs.
    for n in [
        0,
        1,
        TAILLE_BLOC - 1,
        TAILLE_BLOC,
        TAILLE_BLOC + 1,
        2 * TAILLE_BLOC,
        2 * TAILLE_BLOC + 1,
        3 * TAILLE_BLOC + 1234,
    ] {
        let origine = clair(n);
        let scelle = chiffre(&origine);
        assert_eq!(dechiffre(&scelle, PHRASE).unwrap(), origine, "{n} octets");
    }
}

#[test]
fn la_taille_du_fichier_est_celle_du_format_de_la_0_8() {
    for n in [0, 1, TAILLE_BLOC, TAILLE_BLOC + 1, 3 * TAILLE_BLOC + 5] {
        // En-tête de 34 octets, puis le clair, et 16 octets d'étiquette par bloc. Un bloc plein est le dernier s'il n'y a
        // rien derrière (pas de bloc vide en plus) ; un clair vide donne un bloc vide.
        let blocs = if n == 0 { 1 } else { n.div_ceil(TAILLE_BLOC) };
        assert_eq!(
            chiffre(&clair(n)).len(),
            TAILLE_ENTETE + n + TAILLE_ETIQUETTE * blocs,
            "{n} octets"
        );
    }
}

#[test]
fn l_en_tete_porte_la_magie_les_parametres_le_sel_et_le_prefixe() {
    let scelle = chiffre(b"x");
    assert_eq!(&scelle[..8], MAGIE);
    assert_eq!(&scelle[8..11], &[LOG_N_ESSAI, 8, 1]);
    assert!(est_chiffre(&scelle, MAGIE));
    assert!(!est_chiffre(&scelle, b"ARIAVLT2"));
    assert!(!est_chiffre(b"ARIA", MAGIE));
}

#[test]
fn deux_chiffrements_du_meme_clair_ne_se_ressemblent_pas() {
    let a = chiffre(b"le meme clair");
    let b = chiffre(b"le meme clair");
    assert_ne!(a[11..], b[11..], "sel et préfixe tirés au hasard");
    assert_eq!(dechiffre(&a, PHRASE).unwrap(), dechiffre(&b, PHRASE).unwrap());
}

#[test]
fn une_mauvaise_phrase_est_dite_et_rien_n_est_ecrit() {
    let scelle = chiffre(&clair(1000));
    let mut sortie = Vec::new();
    let erreur = dechiffrer(&mut sortie, &mut &*scelle, "une autre phrase de passe", MAGIE).unwrap_err();
    assert!(matches!(erreur, ErreurChiffre::Phrase), "{erreur}");
    assert!(
        sortie.is_empty(),
        "rien n'est écrit avant l'authentification du premier bloc"
    );
}

#[test]
fn la_phrase_vide_est_refusee_au_dechiffrement_et_la_phrase_courte_au_chiffrement() {
    let scelle = chiffre(b"x");
    assert!(matches!(
        dechiffre(&scelle, "").unwrap_err(),
        ErreurChiffre::PhraseAbsente
    ));
    let mut sortie = Vec::new();
    let erreur = chiffrer_avec(&mut sortie, &mut &b"x"[..], "court", MAGIE, LOG_N_ESSAI).unwrap_err();
    assert!(matches!(erreur, ErreurChiffre::PhraseTropCourte));
    assert!(sortie.is_empty(), "rien n'est écrit si la phrase est refusée");
    // Huit caractères, pas huit octets : des accents comptent pour un.
    assert!(verifier_la_phrase("éééééééé").is_ok());
    assert!(verifier_la_phrase("ééééééé").is_err());
    assert!(verifier_la_phrase("12345678").is_ok());
    assert!(verifier_la_phrase("1234567").is_err());
}

#[test]
fn un_fichier_d_un_autre_format_est_refuse() {
    assert!(matches!(
        dechiffre(b"", PHRASE).unwrap_err(),
        ErreurChiffre::Format
    ));
    assert!(
        matches!(dechiffre(b"ARIABAK1", PHRASE).unwrap_err(), ErreurChiffre::Format),
        "en-tête incomplet"
    );
    let mut autre = chiffre(b"x");
    autre[..8].copy_from_slice(b"ARIAVLT2");
    assert!(matches!(
        dechiffre(&autre, PHRASE).unwrap_err(),
        ErreurChiffre::Format
    ));
    assert!(matches!(
        dechiffre(
            b"PK\x03\x04 un zip en clair, assez long pour avoir un en-tete",
            PHRASE
        )
        .unwrap_err(),
        ErreurChiffre::Format
    ));
}

#[test]
fn des_parametres_qui_feraient_exploser_la_memoire_sont_refuses_sans_calcul() {
    for (log_n, r, p) in [
        (31, 8, 1),
        (64, 8, 1),
        (13, 8, 1),
        (17, 0, 1),
        (17, 8, 0),
        (17, 255, 1),
        (17, 8, 200),
        (20, 16, 1),
        (19, 8, 1),
    ] {
        let mut piege = chiffre(b"x");
        piege[8..11].copy_from_slice(&[log_n, r, p]);
        let erreur = dechiffre(&piege, PHRASE).unwrap_err();
        assert!(
            matches!(erreur, ErreurChiffre::Parametres),
            "({log_n}, {r}, {p}) : {erreur}"
        );
    }
}

#[test]
fn un_fichier_sans_aucun_bloc_est_tronque() {
    let scelle = chiffre(&clair(100));
    let erreur = dechiffre(&scelle[..TAILLE_ENTETE], PHRASE).unwrap_err();
    assert!(matches!(erreur, ErreurChiffre::Tronque), "{erreur}");
    let erreur = dechiffre(&scelle[..TAILLE_ENTETE + TAILLE_ETIQUETTE - 1], PHRASE).unwrap_err();
    assert!(matches!(erreur, ErreurChiffre::Tronque), "{erreur}");
}

#[test]
fn un_fichier_coupe_n_importe_ou_est_refuse() {
    let origine = clair(2 * TAILLE_BLOC + 500);
    let scelle = chiffre(&origine);
    let pas_de_bloc = TAILLE_BLOC + TAILLE_ETIQUETTE;
    for coupe in [
        TAILLE_ENTETE + 1,
        TAILLE_ENTETE + TAILLE_ETIQUETTE,
        TAILLE_ENTETE + pas_de_bloc, // juste après le bloc 0 : un bloc entier manque à la fin
        TAILLE_ENTETE + pas_de_bloc + 100,
        TAILLE_ENTETE + 2 * pas_de_bloc, // juste après le bloc 1
        scelle.len() - 1,
        scelle.len() - TAILLE_ETIQUETTE,
    ] {
        let mut sortie = Vec::new();
        let erreur = dechiffrer(&mut sortie, &mut &scelle[..coupe], PHRASE, MAGIE);
        assert!(erreur.is_err(), "coupé à {coupe} : accepté");
        // Ce qui a pu être écrit est authentifié : jamais plus que le début du vrai clair.
        assert!(
            origine.starts_with(&sortie),
            "coupé à {coupe} : du clair faux a été écrit"
        );
    }
}

#[test]
fn un_octet_change_n_importe_ou_est_detecte() {
    let scelle = chiffre(&clair(TAILLE_BLOC + 10));
    // En-tête (magie, paramètres, sel, préfixe), premier bloc, étiquette, second bloc.
    for place in [
        0,
        9,
        10,
        11,
        26,
        27,
        33,
        TAILLE_ENTETE,
        TAILLE_ENTETE + 100,
        TAILLE_ENTETE + TAILLE_BLOC + TAILLE_ETIQUETTE - 1,
        scelle.len() - 1,
    ] {
        let mut abime = scelle.clone();
        abime[place] ^= 0x01;
        assert!(
            dechiffre(&abime, PHRASE).is_err(),
            "octet {place} changé : accepté"
        );
    }
}

#[test]
fn des_blocs_echanges_ou_ajoutes_sont_detectes() {
    let origine = clair(3 * TAILLE_BLOC - 10);
    let scelle = chiffre(&origine);
    let pas = TAILLE_BLOC + TAILLE_ETIQUETTE;
    let bloc = |i: usize| {
        let debut = TAILLE_ENTETE + i * pas;
        &scelle[debut..(debut + pas).min(scelle.len())]
    };
    // Deux premiers blocs échangés.
    let mut echange = scelle[..TAILLE_ENTETE].to_vec();
    echange.extend_from_slice(bloc(1));
    echange.extend_from_slice(bloc(0));
    echange.extend_from_slice(bloc(2));
    assert!(dechiffre(&echange, PHRASE).is_err());
    // Un bloc répété.
    let mut double = scelle.clone();
    double.extend_from_slice(bloc(0));
    assert!(dechiffre(&double, PHRASE).is_err());
    // Des octets ajoutés à la fin.
    let mut rallonge = scelle.clone();
    rallonge.extend_from_slice(&[0u8; 20]);
    assert!(dechiffre(&rallonge, PHRASE).is_err());
    // Le bloc du milieu retiré.
    let mut troue = scelle[..TAILLE_ENTETE].to_vec();
    troue.extend_from_slice(bloc(0));
    troue.extend_from_slice(bloc(2));
    assert!(dechiffre(&troue, PHRASE).is_err());
}

#[test]
fn un_bloc_altere_apres_le_premier_ne_laisse_ecrire_que_du_clair_authentifie() {
    let origine = clair(3 * TAILLE_BLOC);
    let mut scelle = chiffre(&origine);
    let pas = TAILLE_BLOC + TAILLE_ETIQUETTE;
    scelle[TAILLE_ENTETE + 2 * pas + 5] ^= 0xff;
    let mut sortie = Vec::new();
    let erreur = dechiffrer(&mut sortie, &mut &*scelle, PHRASE, MAGIE).unwrap_err();
    assert!(matches!(erreur, ErreurChiffre::Altere), "{erreur}");
    assert_eq!(
        sortie,
        origine[..2 * TAILLE_BLOC],
        "les deux premiers blocs, authentifiés, et rien de plus"
    );
}

/// Un vecteur produit par une implémentation indépendante (Python, `hashlib.scrypt` et `AESGCM`, écrite d'après le
/// source du paquet Go de la 0.8.0), avec les paramètres de production (log2 N = 17, r = 8, p = 1), un sel
/// `00 01 … 0f` et un préfixe `64 65 … 6a`. Le relire prouve que ce code lit ce que la 0.8.x écrit.
const VECTEUR_DE_REFERENCE: &str = "4152494142414b31110801000102030405060708090a0b0c0d0e0f6465666768696a3e4fd86d75b1e6d2f7e932319acfd8ac9e262a4efd443dd22c9c132d";

fn depuis_l_hexa(texte: &str) -> Vec<u8> {
    (0..texte.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&texte[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn une_sauvegarde_chiffree_par_une_autre_implementation_se_relit() {
    let vecteur = depuis_l_hexa(VECTEUR_DE_REFERENCE);
    assert_eq!(
        dechiffre(&vecteur, "phrase de passe 123").unwrap(),
        b"bonjour aria"
    );
    assert!(matches!(
        dechiffre(&vecteur, "phrase de passe 124").unwrap_err(),
        ErreurChiffre::Phrase
    ));
}

#[test]
fn ce_qu_on_ecrit_pour_de_vrai_a_les_parametres_de_production() {
    let mut sortie = Vec::new();
    chiffrer(
        &mut sortie,
        &mut &b"bonjour aria"[..],
        "phrase de passe 123",
        MAGIE,
    )
    .unwrap();
    assert_eq!(&sortie[8..11], &[17, 8, 1]);
    assert_eq!(sortie.len(), TAILLE_ENTETE + 12 + TAILLE_ETIQUETTE);
    assert_eq!(
        dechiffre(&sortie, "phrase de passe 123").unwrap(),
        b"bonjour aria"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Les réglages exportés : un contenu scellé en un seul bloc
// ---------------------------------------------------------------------------------------------------------------

const MAGIE_REGLAGES_ESSAI: &[u8; 8] = MAGIE_REGLAGES;

fn scelle(clair: &[u8]) -> Vec<u8> {
    sceller_avec(PHRASE, MAGIE_REGLAGES_ESSAI, clair, LOG_N_ESSAI).unwrap()
}

#[test]
fn un_contenu_scelle_revient_tel_quel_quelle_que_soit_sa_taille() {
    for n in [0, 1, 100, TAILLE_BLOC, 3 * TAILLE_BLOC + 7] {
        let origine = clair(n);
        let donnees = scelle(&origine);
        assert_eq!(
            donnees.len(),
            TAILLE_ENTETE_SCELLE + n + TAILLE_ETIQUETTE,
            "{n} octets"
        );
        assert_eq!(
            ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, &donnees).unwrap(),
            origine,
            "{n} octets"
        );
    }
}

#[test]
fn un_contenu_scelle_ne_montre_rien_et_ne_se_repete_pas() {
    let a = scelle(b"le domaine est vault.exemple.fr");
    let b = scelle(b"le domaine est vault.exemple.fr");
    assert!(!String::from_utf8_lossy(&a).contains("vault.exemple.fr"));
    assert_ne!(a[11..], b[11..], "sel et nonce tirés au hasard");
    assert_eq!(&a[..8], MAGIE_REGLAGES_ESSAI);
}

#[test]
fn un_contenu_scelle_demande_la_bonne_phrase() {
    let donnees = scelle(b"secret");
    assert!(matches!(
        ouvrir("une autre phrase de passe", MAGIE_REGLAGES_ESSAI, &donnees),
        Err(ErreurChiffre::Phrase)
    ));
    assert!(matches!(
        ouvrir("", MAGIE_REGLAGES_ESSAI, &donnees),
        Err(ErreurChiffre::PhraseAbsente)
    ));
    assert!(matches!(
        sceller_avec("court", MAGIE_REGLAGES_ESSAI, b"x", LOG_N_ESSAI),
        Err(ErreurChiffre::PhraseTropCourte)
    ));
}

#[test]
fn un_contenu_scelle_d_un_autre_format_est_refuse() {
    let donnees = scelle(b"secret");
    assert!(
        matches!(ouvrir(PHRASE, MAGIE, &donnees), Err(ErreurChiffre::Format)),
        "magie d'une sauvegarde"
    );
    assert!(matches!(
        ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, b""),
        Err(ErreurChiffre::Format)
    ));
    assert!(matches!(
        ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, &donnees[..TAILLE_ENTETE_SCELLE]),
        Err(ErreurChiffre::Format)
    ));
    assert!(matches!(
        ouvrir(
            PHRASE,
            MAGIE_REGLAGES_ESSAI,
            b"du texte quelconque, assez long pour avoir un en-tete complet"
        ),
        Err(ErreurChiffre::Format)
    ));
}

#[test]
fn un_octet_change_ou_un_contenu_coupe_n_est_jamais_accepte() {
    let donnees = scelle(b"un contenu a proteger");
    for place in 0..donnees.len() {
        let mut abime = donnees.clone();
        abime[place] ^= 0x01;
        // Un octet de l'en-tête qui change les paramètres peut aussi les rendre invalides : refusé dans tous les cas.
        assert!(
            ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, &abime).is_err(),
            "octet {place} changé : accepté"
        );
    }
    for coupe in 0..donnees.len() {
        assert!(
            ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, &donnees[..coupe]).is_err(),
            "coupé à {coupe} : accepté"
        );
    }
    let mut rallonge = donnees.clone();
    rallonge.push(0);
    assert!(
        ouvrir(PHRASE, MAGIE_REGLAGES_ESSAI, &rallonge).is_err(),
        "octet ajouté : accepté"
    );
}

/// Un contenu scellé par une implémentation indépendante (Python, d'après le source du paquet Go de la 0.8.0), avec
/// les paramètres de production, un sel `00 01 … 0f` et un nonce `64 65 … 6f`.
const REGLAGES_DE_REFERENCE: &str = "41524941564c5432110801000102030405060708090a0b0c0d0e0f6465666768696a6b6c6d6e6fc4835caebb2bd6805ac7c379d14468bdd652cfc90ce8b5f26d848480da6add1d3edeffdb2041e780155b6f9f8c67";

#[test]
fn des_reglages_scelles_par_une_autre_implementation_se_relisent() {
    let donnees = depuis_l_hexa(REGLAGES_DE_REFERENCE);
    let clair = ouvrir("phrase de passe 123", MAGIE_REGLAGES_ESSAI, &donnees).unwrap();
    assert_eq!(clair, br#"{"domaine":"vault.exemple.fr"}"#);
    assert!(matches!(
        ouvrir("phrase de passe 124", MAGIE_REGLAGES_ESSAI, &donnees),
        Err(ErreurChiffre::Phrase)
    ));
}

#[test]
fn ce_qu_on_scelle_pour_de_vrai_a_les_parametres_de_production() {
    let donnees = sceller("phrase de passe 123", MAGIE_REGLAGES_ESSAI, b"x").unwrap();
    assert_eq!(&donnees[8..11], &[17, 8, 1]);
    assert_eq!(
        ouvrir("phrase de passe 123", MAGIE_REGLAGES_ESSAI, &donnees).unwrap(),
        b"x"
    );
}
