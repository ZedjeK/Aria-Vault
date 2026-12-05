//! Lire un certificat : les blocs d'un fichier PEM, et les dates de validité du premier certificat.
//!
//! Juste assez de DER pour y trouver `notBefore` et `notAfter`, sans crate de plus : la chaîne rendue par Let's Encrypt
//! est celle d'une autorité de confiance, et ce qu'on en lit sert seulement à décider quand renouveler. Tout ce qui
//! n'est pas exactement la forme attendue donne `None` : un certificat qu'on ne sait pas lire est renouvelé.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// Un bloc PEM décodé : `CERTIFICATE`, `PRIVATE KEY`…
#[derive(Debug, PartialEq, Eq)]
pub struct Bloc {
    pub etiquette: String,
    pub der: Vec<u8>,
}

/// Les blocs d'un texte PEM, dans l'ordre. Ce qui est entre les blocs (commentaires) est ignoré ; un bloc illisible
/// (base64 invalide, fin absente) est passé.
pub fn blocs_pem(texte: &str) -> Vec<Bloc> {
    let mut blocs = Vec::new();
    let mut courant: Option<(String, String)> = None;
    for ligne in texte.lines() {
        let ligne = ligne.trim();
        if let Some(etiquette) = ligne
            .strip_prefix("-----BEGIN ")
            .and_then(|r| r.strip_suffix("-----"))
        {
            courant = Some((etiquette.to_owned(), String::new()));
        } else if let Some(etiquette) = ligne
            .strip_prefix("-----END ")
            .and_then(|r| r.strip_suffix("-----"))
        {
            if let Some((debut, corps)) = courant.take()
                && debut == etiquette
                && let Ok(der) = STANDARD.decode(corps.as_bytes())
            {
                blocs.push(Bloc {
                    etiquette: debut,
                    der,
                });
            }
        } else if let Some((_, corps)) = courant.as_mut() {
            corps.push_str(ligne);
        }
    }
    blocs
}

/// Un élément DER : l'étiquette, le contenu, et ce qui suit. Longueurs définies seulement, sur 4 octets au plus.
fn lire_tlv(octets: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&etiquette, reste) = octets.split_first()?;
    let (&premier, reste) = reste.split_first()?;
    let (longueur, reste) = if premier < 0x80 {
        (usize::from(premier), reste)
    } else {
        let nombre = usize::from(premier & 0x7f);
        if nombre == 0 || nombre > 4 {
            return None;
        }
        let (octets_longueur, reste) = reste.split_at_checked(nombre)?;
        let longueur = octets_longueur
            .iter()
            .fold(0_usize, |acc, &o| (acc << 8) | usize::from(o));
        (longueur, reste)
    };
    let (contenu, suite) = reste.split_at_checked(longueur)?;
    Some((etiquette, contenu, suite))
}

const SEQUENCE: u8 = 0x30;
const ENTIER: u8 = 0x02;
const TEMPS_UTC: u8 = 0x17;
const TEMPS_GENERALISE: u8 = 0x18;
/// `[0]` explicite : la version, qui précède le numéro de série.
const VERSION: u8 = 0xA0;

/// Les jours entre le 1er janvier 1970 et cette date du calendrier grégorien (algorithme de Howard Hinnant).
const fn jours_depuis_1970(annee: i64, mois: i64, jour: i64) -> i64 {
    let annee = if mois <= 2 { annee - 1 } else { annee };
    let ere = annee.div_euclid(400);
    let annee_de_l_ere = annee - ere * 400;
    let mois_decale = (mois + 9) % 12;
    let jour_de_l_annee = (153 * mois_decale + 2) / 5 + jour - 1;
    let jour_de_l_ere = annee_de_l_ere * 365 + annee_de_l_ere / 4 - annee_de_l_ere / 100 + jour_de_l_annee;
    ere * 146_097 + jour_de_l_ere - 719_468
}

/// Une date DER (`UTCTime` `AAMMJJhhmmssZ` ou `GeneralizedTime` `AAAAMMJJhhmmssZ`, toujours en UTC) en secondes depuis
/// 1970.
fn lire_temps(etiquette: u8, contenu: &[u8]) -> Option<i64> {
    let texte = std::str::from_utf8(contenu).ok()?.strip_suffix('Z')?;
    if !texte.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (annee, reste) = match etiquette {
        TEMPS_UTC if texte.len() == 12 => {
            let aa: i64 = texte.get(..2)?.parse().ok()?;
            // RFC 5280 : de 50 à 99, c'est 19xx ; de 00 à 49, c'est 20xx.
            (if aa >= 50 { 1900 + aa } else { 2000 + aa }, texte.get(2..)?)
        }
        TEMPS_GENERALISE if texte.len() == 14 => (texte.get(..4)?.parse().ok()?, texte.get(4..)?),
        _ => return None,
    };
    let champ = |debut: usize| -> Option<i64> { reste.get(debut..debut + 2)?.parse().ok() };
    let (mois, jour, heure, minute, seconde) = (champ(0)?, champ(2)?, champ(4)?, champ(6)?, champ(8)?);
    if !(1..=12).contains(&mois) || !(1..=31).contains(&jour) || heure > 23 || minute > 59 || seconde > 60 {
        return None;
    }
    Some(jours_depuis_1970(annee, mois, jour) * 86_400 + heure * 3_600 + minute * 60 + seconde)
}

/// Les dates de validité d'un certificat DER : `(notBefore, notAfter)`, en secondes depuis 1970.
///
/// `Certificate ::= SEQUENCE { tbsCertificate SEQUENCE { [0] version, serialNumber, signature, issuer, validity
/// SEQUENCE { notBefore, notAfter }, … }, … }`.
pub fn validite(der: &[u8]) -> Option<(i64, i64)> {
    let (etiquette, certificat, _) = lire_tlv(der)?;
    if etiquette != SEQUENCE {
        return None;
    }
    let (etiquette, tbs, _) = lire_tlv(certificat)?;
    if etiquette != SEQUENCE {
        return None;
    }
    let mut reste = tbs;
    let (mut etiquette, mut contenu, mut suite) = lire_tlv(reste)?;
    if etiquette == VERSION {
        reste = suite;
        (etiquette, contenu, suite) = lire_tlv(reste)?;
    }
    // Numéro de série, algorithme de signature, émetteur : on les passe.
    if etiquette != ENTIER {
        return None;
    }
    let _ = contenu;
    reste = suite;
    for attendu in [SEQUENCE, SEQUENCE] {
        let (etiquette, _, suite) = lire_tlv(reste)?;
        if etiquette != attendu {
            return None;
        }
        reste = suite;
    }
    let (etiquette, validite, _) = lire_tlv(reste)?;
    if etiquette != SEQUENCE {
        return None;
    }
    let (etiquette_debut, debut, suite) = lire_tlv(validite)?;
    let (etiquette_fin, fin, _) = lire_tlv(suite)?;
    Some((
        lire_temps(etiquette_debut, debut)?,
        lire_temps(etiquette_fin, fin)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{CertificateParams, KeyPair, date_time_ymd};

    /// Un certificat auto-signé valable du 1er janvier `de` au 1er janvier `a` (UTC).
    fn certificat(de: i32, a: i32) -> Vec<u8> {
        let mut parametres = CertificateParams::new(vec!["coffre.exemple.org".to_owned()]).unwrap();
        parametres.not_before = date_time_ymd(de, 1, 1);
        parametres.not_after = date_time_ymd(a, 1, 1);
        let cle = KeyPair::generate().unwrap();
        parametres.self_signed(&cle).unwrap().der().to_vec()
    }

    #[test]
    fn les_jours_depuis_1970_sont_ceux_du_calendrier() {
        assert_eq!(jours_depuis_1970(1970, 1, 1), 0);
        assert_eq!(jours_depuis_1970(1970, 1, 2), 1);
        assert_eq!(jours_depuis_1970(2000, 3, 1), 11_017);
        assert_eq!(
            jours_depuis_1970(2024, 2, 29),
            19_782,
            "29 février d'une année bissextile"
        );
        assert_eq!(jours_depuis_1970(2026, 12, 5), 20_792);
        assert_eq!(jours_depuis_1970(1969, 12, 31), -1);
    }

    #[test]
    fn les_dates_utc_et_generalisees_se_lisent() {
        // 2026-12-05T00:00:00Z = 20 792 jours.
        assert_eq!(lire_temps(TEMPS_UTC, b"261205000000Z"), Some(20_792 * 86_400));
        assert_eq!(lire_temps(TEMPS_UTC, b"261205000000"), None, "sans Z");
        assert_eq!(
            lire_temps(TEMPS_UTC, b"261205123456Z"),
            Some(20_792 * 86_400 + 12 * 3_600 + 34 * 60 + 56)
        );
        assert_eq!(lire_temps(TEMPS_UTC, b"2612050000Z"), None, "trop court");
        assert_eq!(
            lire_temps(TEMPS_GENERALISE, b"20261205123456Z"),
            Some(20_792 * 86_400 + 12 * 3_600 + 34 * 60 + 56)
        );
        // Le pivot de 1950 de la RFC 5280.
        assert_eq!(
            lire_temps(TEMPS_UTC, b"500101000000Z"),
            Some(jours_depuis_1970(1950, 1, 1) * 86_400)
        );
        assert_eq!(
            lire_temps(TEMPS_UTC, b"491231235959Z"),
            Some(jours_depuis_1970(2049, 12, 31) * 86_400 + 86_399)
        );
    }

    #[test]
    fn des_dates_invalides_sont_refusees() {
        for mauvaise in [
            &b"261305000000Z"[..],
            b"261232000000Z",
            b"261205240000Z",
            b"261205006000Z",
            b"26120500000aZ",
            b"261205000000",
        ] {
            assert_eq!(
                lire_temps(TEMPS_UTC, mauvaise),
                None,
                "{}",
                String::from_utf8_lossy(mauvaise)
            );
        }
        assert_eq!(
            lire_temps(0x16, b"261205000000Z"),
            None,
            "ni UTCTime ni GeneralizedTime"
        );
    }

    #[test]
    fn la_validite_d_un_vrai_certificat_se_lit() {
        let der = certificat(2026, 2030);
        let (debut, fin) = validite(&der).unwrap();
        assert_eq!(debut, jours_depuis_1970(2026, 1, 1) * 86_400);
        assert_eq!(fin, jours_depuis_1970(2030, 1, 1) * 86_400);
    }

    #[test]
    fn une_date_apres_2049_est_lue_aussi() {
        // rcgen écrit une GeneralizedTime au-delà de 2049.
        let der = certificat(2026, 2060);
        let (_, fin) = validite(&der).unwrap();
        assert_eq!(fin, jours_depuis_1970(2060, 1, 1) * 86_400);
    }

    #[test]
    fn un_certificat_tronque_ou_quelconque_ne_donne_rien() {
        let der = certificat(2026, 2030);
        for coupe in [0, 1, 5, 20, 60] {
            assert_eq!(validite(&der[..coupe]), None, "certificat coupé trop court");
        }
        assert_eq!(
            validite(&der[..der.len() / 2]),
            None,
            "certificat coupé à la moitié"
        );
        assert_eq!(validite(b"pas un certificat"), None);
        assert_eq!(validite(&[0x30, 0x00]), None);
        assert_eq!(
            validite(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
            None,
            "longueur annoncée énorme"
        );
        assert_eq!(validite(&[]), None);
    }

    #[test]
    fn les_blocs_pem_se_lisent_dans_l_ordre_et_le_reste_est_ignore() {
        let der = certificat(2026, 2030);
        let corps = STANDARD.encode(&der);
        let pem = format!(
            "# un commentaire\n-----BEGIN CERTIFICATE-----\n{corps}\n-----END CERTIFICATE-----\nbruit\n-----BEGIN PRIVATE KEY-----\nAAEC\n-----END PRIVATE KEY-----\n"
        );
        let blocs = blocs_pem(&pem);
        assert_eq!(blocs.len(), 2);
        assert_eq!(
            (blocs[0].etiquette.as_str(), &blocs[0].der),
            ("CERTIFICATE", &der)
        );
        assert_eq!(
            (blocs[1].etiquette.as_str(), blocs[1].der.as_slice()),
            ("PRIVATE KEY", &[0_u8, 1, 2][..])
        );
        // Des lignes coupées à 64 caractères et des fins de ligne Windows se lisent aussi.
        let coupe: Vec<String> = corps
            .as_bytes()
            .chunks(64)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect();
        let windows = format!(
            "-----BEGIN CERTIFICATE-----\r\n{}\r\n-----END CERTIFICATE-----\r\n",
            coupe.join("\r\n")
        );
        assert_eq!(blocs_pem(&windows)[0].der, der);
    }

    #[test]
    fn un_bloc_pem_abime_est_passe() {
        let pem = "-----BEGIN CERTIFICATE-----\n!!!pas du base64!!!\n-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\nAAEC\n-----BEGIN PRIVATE KEY-----\nAAEC\n-----END PRIVATE KEY-----\n-----BEGIN X-----\nAAEC\n";
        let blocs = blocs_pem(pem);
        assert_eq!(
            blocs.iter().map(|b| b.etiquette.as_str()).collect::<Vec<_>>(),
            ["PRIVATE KEY"]
        );
    }
}
