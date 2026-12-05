//! Ranger le certificat et le compte ACME dans `secrets\`, et décider quand renouveler.
//!
//! **Un seul secret pour le certificat**, `tls-certificat` : un commentaire `# domaine : …`, la chaîne, puis la clé
//! privée, en PEM, protégés ensemble par DPAPI et écrits d'un coup. Deux fichiers (la chaîne d'un côté, la clé de
//! l'autre) laisseraient, après une coupure entre les deux écritures, une chaîne qui ne va pas avec sa clé.
//!
//! Le compte ACME (sa clé privée et l'adresse de son compte) est un autre secret, par serveur : `acme-compte-prod`
//! et `acme-compte-test`.
//!
//! Ce qui ne se lit pas (autre compte Windows, secret abîmé, certificat illisible) est comme un certificat absent :
//! il est renouvelé.

use aria_coeur::secrets::{Coffre, Protection};

use super::der::{blocs_pem, validite};
use super::{Certificat, ErreurCertificat};

/// Le secret du certificat et de sa clé.
const SECRET_CERTIFICAT: &str = "tls-certificat";
/// Le début de la ligne qui dit pour quel domaine est le certificat.
const ENTETE_DOMAINE: &str = "# domaine : ";
/// On renouvelle à 30 jours de la fin : Let's Encrypt en donne 90 et conseille de renouveler aux deux tiers.
pub const AVANT_FIN: i64 = 30 * 86_400;

/// Un certificat rangé, relu.
#[derive(Debug)]
pub struct Stocke {
    pub domaine: String,
    pub certificat: Certificat,
    /// Début de validité, en secondes depuis 1970.
    pub debut: i64,
    /// Fin de validité, en secondes depuis 1970.
    pub fin: i64,
}

/// Où l'on range : le coffre des secrets de l'appli.
pub struct Stockage<'a, P: Protection> {
    coffre: &'a Coffre<'a, P>,
}

impl<'a, P: Protection> Stockage<'a, P> {
    pub const fn new(coffre: &'a Coffre<'a, P>) -> Self {
        Self { coffre }
    }

    /// Range le certificat pour ce domaine, et le relit : il n'est rangé que s'il se relit à l'identique.
    ///
    /// # Errors
    /// Le certificat ou la clé ne sont pas des PEM lisibles, le domaine n'est pas sûr à écrire, ou l'écriture ou la
    /// relecture échoue.
    pub fn enregistrer(&self, domaine: &str, certificat: &Certificat) -> Result<(), ErreurCertificat> {
        if domaine.is_empty() || domaine.contains(['\n', '\r']) {
            return Err(ErreurCertificat::Illisible("le domaine n'est pas sûr à écrire"));
        }
        let (chaine, cle) = (certificat.chaine_pem.trim(), certificat.cle_pem().trim());
        analyser(chaine, cle)?;
        let texte = format!("{ENTETE_DOMAINE}{domaine}\n{chaine}\n{cle}\n");
        self.coffre.enregistrer(SECRET_CERTIFICAT, &texte)?;
        match self.lire() {
            Some(relu)
                if relu.domaine == domaine
                    && relu.certificat == Certificat::nouveau(chaine.to_owned(), cle.to_owned()) =>
            {
                Ok(())
            }
            _ => {
                // Ménage d'un enregistrement qui ne se relit pas ; le certificat reste à obtenir.
                let _ = self.coffre.supprimer(SECRET_CERTIFICAT);
                Err(ErreurCertificat::Illisible(
                    "la relecture ne redonne pas le certificat",
                ))
            }
        }
    }

    /// Le certificat rangé ; rien s'il n'y en a pas ou s'il ne se lit pas.
    pub fn lire(&self) -> Option<Stocke> {
        let texte = self.coffre.lire(SECRET_CERTIFICAT).ok().flatten()?;
        let (entete, reste) = texte.split_once('\n')?;
        let domaine = entete.strip_prefix(ENTETE_DOMAINE)?.to_owned();
        // La chaîne va jusqu'à la clé, qui commence au premier bloc `… PRIVATE KEY`.
        // Les PEM ont des fins de ligne Unix ou Windows : on cherche le marqueur, on ne compte pas les octets.
        let position = reste.match_indices("-----BEGIN ").map(|(i, _)| i).find(|&i| {
            reste
                .get(i..)
                .and_then(|r| r.lines().next())
                .is_some_and(|ligne| ligne.trim_end().ends_with("PRIVATE KEY-----"))
        })?;
        let (chaine, cle) = (reste.get(..position)?.trim(), reste.get(position..)?.trim());
        let (debut, fin) = analyser(chaine, cle).ok()?;
        Some(Stocke {
            domaine,
            certificat: Certificat::nouveau(chaine.to_owned(), cle.to_owned()),
            debut,
            fin,
        })
    }

    /// Les identifiants du compte ACME de ce serveur (JSON), rangés par `enregistrer_compte`.
    pub fn lire_compte(&self, nom: &str) -> Option<String> {
        self.coffre.lire(nom).ok().flatten()
    }

    /// Range les identifiants du compte ACME (sa clé privée et son adresse).
    ///
    /// # Errors
    /// Le nom est refusé, ou le chiffrement ou l'écriture échoue.
    pub fn enregistrer_compte(&self, nom: &str, credentials_json: &str) -> Result<(), ErreurCertificat> {
        self.coffre.enregistrer(nom, credentials_json)?;
        Ok(())
    }
}

/// Vérifie que la chaîne commence par un certificat qui se lit, et que la clé en est une : rend les dates de
/// validité du premier certificat.
fn analyser(chaine: &str, cle: &str) -> Result<(i64, i64), ErreurCertificat> {
    let blocs = blocs_pem(chaine);
    let feuille = blocs
        .iter()
        .find(|b| b.etiquette == "CERTIFICATE")
        .ok_or(ErreurCertificat::Illisible("aucun certificat dans la chaîne"))?;
    let dates =
        validite(&feuille.der).ok_or(ErreurCertificat::Illisible("dates du certificat illisibles"))?;
    if !blocs_pem(cle)
        .iter()
        .any(|b| b.etiquette.ends_with("PRIVATE KEY"))
    {
        return Err(ErreurCertificat::Illisible("aucune clé privée"));
    }
    Ok(dates)
}

/// Faut-il obtenir un nouveau certificat ? Oui s'il n'y en a pas, s'il est pour un autre domaine, s'il n'est pas
/// encore valable, ou s'il finit dans moins de 30 jours. `maintenant` est en secondes depuis 1970.
pub fn a_renouveler(stocke: Option<&Stocke>, domaine: &str, maintenant: i64) -> bool {
    match stocke {
        None => true,
        Some(s) => s.domaine != domaine || maintenant < s.debut || s.fin - maintenant <= AVANT_FIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aria_coeur::Dossier;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use rcgen::{CertificateParams, KeyPair, date_time_ymd};
    use std::io;

    /// Une imitation de DPAPI : un « ou exclu » réversible. `autre_compte` : refuse de déchiffrer.
    struct Imitation {
        autre_compte: bool,
    }

    impl Protection for Imitation {
        fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
            Ok(clair.iter().map(|o| o ^ 0x5a).collect())
        }
        fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
            if self.autre_compte {
                return Err(io::Error::other("autre compte"));
            }
            Ok(chiffre.iter().map(|o| o ^ 0x5a).collect())
        }
    }

    const NORMALE: Imitation = Imitation { autre_compte: false };

    /// Un vrai certificat et sa clé, en PEM, valable du 1er janvier `de` au 1er janvier `a`.
    fn certificat(de: i32, a: i32) -> Certificat {
        let mut parametres = CertificateParams::new(vec!["vault.exemple.fr".to_owned()]).unwrap();
        parametres.not_before = date_time_ymd(de, 1, 1);
        parametres.not_after = date_time_ymd(a, 1, 1);
        let cle = KeyPair::generate().unwrap();
        let cert = parametres.self_signed(&cle).unwrap();
        Certificat::nouveau(cert.pem(), cle.serialize_pem())
    }

    fn dossier() -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        (temp, dossier)
    }

    #[test]
    fn un_certificat_range_se_relit_avec_ses_dates() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let stockage = Stockage::new(&coffre);
        assert!(stockage.lire().is_none(), "rien au départ");
        let cert = certificat(2026, 2030);
        stockage.enregistrer("vault.exemple.fr", &cert).unwrap();
        let relu = stockage.lire().unwrap();
        assert_eq!(relu.domaine, "vault.exemple.fr");
        assert_eq!(relu.certificat.chaine_pem, cert.chaine_pem.trim());
        assert_eq!(relu.certificat.cle_pem(), cert.cle_pem().trim());
        assert!(relu.debut < relu.fin);
    }

    #[test]
    fn la_cle_n_est_en_clair_dans_aucun_fichier() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let cert = certificat(2026, 2030);
        Stockage::new(&coffre)
            .enregistrer("vault.exemple.fr", &cert)
            .unwrap();
        let corps = cert.cle_pem().lines().nth(1).unwrap().to_owned();
        let mut a_voir = vec![dossier.racine().to_path_buf()];
        while let Some(d) = a_voir.pop() {
            for entree in std::fs::read_dir(d).unwrap() {
                let chemin = entree.unwrap().path();
                if chemin.is_dir() {
                    a_voir.push(chemin);
                } else {
                    let octets = std::fs::read(&chemin).unwrap();
                    assert!(
                        !octets.windows(corps.len()).any(|f| f == corps.as_bytes()),
                        "clé en clair dans {}",
                        chemin.display()
                    );
                }
            }
        }
        assert!(dossier.secrets().join("tls-certificat.dpapi").is_file());
    }

    #[test]
    fn un_secret_d_un_autre_compte_est_comme_un_certificat_absent() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        Stockage::new(&coffre)
            .enregistrer("vault.exemple.fr", &certificat(2026, 2030))
            .unwrap();
        let autre = Imitation { autre_compte: true };
        let coffre_autre = Coffre::du_dossier(&dossier, &autre);
        assert!(Stockage::new(&coffre_autre).lire().is_none());
    }

    #[test]
    fn un_secret_abime_ou_sans_cle_ne_se_lit_pas() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let cert = certificat(2026, 2030);
        for (numero, texte) in [
            "pas un certificat".to_owned(),
            format!("# domaine : x\n{}\n", cert.chaine_pem),
            format!("{}\n{}\n", cert.chaine_pem, cert.cle_pem()),
            format!("# domaine : x\n{}\n", cert.cle_pem()),
            format!(
                "# domaine : x\n{}\n{}\n",
                cert.chaine_pem.replace("CERTIFICATE", "CERTIFICAT"),
                cert.cle_pem()
            ),
        ]
        .into_iter()
        .enumerate()
        {
            coffre.enregistrer("tls-certificat", &texte).unwrap();
            // Le cas par son numéro, jamais par son contenu : un échec ne doit rien recopier d'un certificat.
            assert!(
                Stockage::new(&coffre).lire().is_none(),
                "le cas {numero} se lit alors qu'il ne devrait pas"
            );
        }
    }

    #[test]
    fn des_pem_illisibles_ne_sont_pas_ranges() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let stockage = Stockage::new(&coffre);
        let cert = certificat(2026, 2030);
        let sans_cle = Certificat::nouveau(cert.chaine_pem.clone(), "rien".to_owned());
        assert!(matches!(
            stockage.enregistrer("vault.exemple.fr", &sans_cle),
            Err(ErreurCertificat::Illisible(_))
        ));
        let sans_certificat = Certificat::nouveau("rien".to_owned(), cert.cle_pem().to_owned());
        assert!(matches!(
            stockage.enregistrer("vault.exemple.fr", &sans_certificat),
            Err(ErreurCertificat::Illisible(_))
        ));
        let faux_der = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
            STANDARD.encode(b"pas un certificat")
        );
        let illisible = Certificat::nouveau(faux_der, cert.cle_pem().to_owned());
        assert!(matches!(
            stockage.enregistrer("vault.exemple.fr", &illisible),
            Err(ErreurCertificat::Illisible(_))
        ));
        for domaine in ["", "a\nb"] {
            assert!(stockage.enregistrer(domaine, &cert).is_err(), "{domaine:?}");
        }
        assert!(stockage.lire().is_none(), "rien n'a été rangé");
    }

    #[test]
    fn un_nouvel_enregistrement_remplace_le_precedent() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let stockage = Stockage::new(&coffre);
        stockage
            .enregistrer("vault.exemple.fr", &certificat(2026, 2030))
            .unwrap();
        let neuf = certificat(2027, 2031);
        stockage.enregistrer("autre.exemple.fr", &neuf).unwrap();
        let relu = stockage.lire().unwrap();
        assert_eq!(relu.domaine, "autre.exemple.fr");
        assert_eq!(relu.certificat.chaine_pem, neuf.chaine_pem.trim());
    }

    #[test]
    fn le_compte_acme_se_range_par_serveur() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let stockage = Stockage::new(&coffre);
        assert!(stockage.lire_compte("acme-compte-test").is_none());
        stockage
            .enregistrer_compte("acme-compte-test", r#"{"id":"x"}"#)
            .unwrap();
        assert_eq!(
            stockage.lire_compte("acme-compte-test").as_deref(),
            Some(r#"{"id":"x"}"#)
        );
        assert!(
            stockage.lire_compte("acme-compte-prod").is_none(),
            "l'autre serveur n'a pas de compte"
        );
        assert!(stockage.enregistrer_compte("../hors", "x").is_err(), "nom refusé");
    }

    #[test]
    fn le_renouvellement_se_decide_a_trente_jours_de_la_fin() {
        let (_temp, dossier) = dossier();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        let stockage = Stockage::new(&coffre);
        stockage
            .enregistrer("vault.exemple.fr", &certificat(2026, 2030))
            .unwrap();
        let s = stockage.lire().unwrap();
        let (debut, fin) = (s.debut, s.fin);
        assert!(
            !a_renouveler(Some(&s), "vault.exemple.fr", debut + 86_400),
            "au début de validité"
        );
        assert!(
            !a_renouveler(Some(&s), "vault.exemple.fr", fin - AVANT_FIN - 1),
            "un peu plus de 30 jours avant la fin"
        );
        assert!(
            a_renouveler(Some(&s), "vault.exemple.fr", fin - AVANT_FIN),
            "à 30 jours exactement"
        );
        assert!(a_renouveler(Some(&s), "vault.exemple.fr", fin + 1), "expiré");
        assert!(
            a_renouveler(Some(&s), "vault.exemple.fr", debut - 1),
            "pas encore valable : l'horloge ment ou le certificat est faux"
        );
        assert!(
            a_renouveler(Some(&s), "autre.exemple.fr", debut + 86_400),
            "autre domaine"
        );
        assert!(
            a_renouveler(None, "vault.exemple.fr", debut + 86_400),
            "rien de rangé"
        );
    }
}
