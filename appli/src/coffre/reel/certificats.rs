//! Les certificats réels : le fournisseur DNS de l'utilisateur, Let's Encrypt, et le rangement dans `secrets\`.
//!
//! `obtenir` enchaîne : les identifiants DNS (secret `dns-identifiants`) validés, le compte ACME (créé seulement si
//! l'utilisateur a accepté l'accord d'abonné), la commande, la preuve DNS-01 (le TXT est retiré dans tous les cas,
//! voir `certificat::emettre`), puis le certificat lu avec sa clé. Tout refus qui peut être détecté avant le
//! réseau l'est avant : identifiants absents ou invalides, accord non accepté.

use std::collections::BTreeMap;
use std::sync::Arc;

use aria_coeur::secrets::{Coffre, Protection};
use aria_coeur::{Dossier, Reglages};

use crate::certificat::acme::{CommandeAcme, Serveur, compte};
use crate::certificat::stockage::Stockage;
use crate::certificat::{Certificat, Politique, emettre};
use crate::coffre::{Certificats, InfoCertificat};
use crate::dns::http::Ureq;
use crate::dns::{self, Dns, Fournisseur};
use crate::parametres::{Parametres, SECRET_DNS};

/// Le fournisseur DNS de l'utilisateur et son client, depuis ses réglages et le secret des identifiants. Rien
/// n'est envoyé : le client est seulement construit.
///
/// # Errors
/// Le fournisseur est inconnu, les identifiants ne sont pas enregistrés, ou ne se lisent pas / ne sont pas valides :
/// le message dit ce qu'il faut refaire, sans jamais citer un identifiant.
pub fn dns_de_l_utilisateur(
    parametres: &Parametres,
    coffre: &Coffre<'_, impl Protection>,
) -> Result<(Fournisseur, Arc<dyn Dns>), String> {
    let fournisseur = Fournisseur::depuis_id(&parametres.fournisseur)
        .ok_or_else(|| "le fournisseur DNS choisi n'est pas pris en charge".to_owned())?;
    let json = coffre.lire(SECRET_DNS).ok().flatten().ok_or_else(|| {
        "les identifiants du fournisseur DNS ne sont pas enregistrés : à ressaisir".to_owned()
    })?;
    let saisis: BTreeMap<String, String> = serde_json::from_str(&json)
        .map_err(|_| "les identifiants du fournisseur DNS sont illisibles : à ressaisir".to_owned())?;
    let identifiants = dns::valider(fournisseur, &saisis).map_err(|_| {
        "les identifiants du fournisseur DNS sont incomplets ou invalides : à ressaisir".to_owned()
    })?;
    let client: Arc<dyn Dns> = Arc::from(dns::client(fournisseur, &identifiants, Arc::new(Ureq::new())));
    Ok((fournisseur, client))
}

pub struct CertificatsReels<P: Protection + Send + Sync> {
    dossier: Dossier,
    protection: P,
    /// L'utilisateur a accepté l'accord d'abonné de Let's Encrypt (nécessaire pour créer un compte).
    pub cgu_acceptees: bool,
}

impl<P: Protection + Send + Sync> CertificatsReels<P> {
    pub const fn new(dossier: Dossier, protection: P) -> Self {
        Self {
            dossier,
            protection,
            cgu_acceptees: false,
        }
    }
}

impl<P: Protection + Send + Sync> Certificats for CertificatsReels<P> {
    fn range(&self) -> Option<(InfoCertificat, Certificat)> {
        let coffre = Coffre::du_dossier(&self.dossier, &self.protection);
        let lu = Stockage::new(&coffre).lire()?;
        Some((
            InfoCertificat {
                domaine: lu.domaine,
                debut: lu.debut,
                fin: lu.fin,
            },
            lu.certificat,
        ))
    }

    async fn obtenir(&mut self, domaine: &str) -> Result<Vec<String>, String> {
        let parametres: Parametres = Reglages::charger(&self.dossier).de_l_appli();
        let coffre = Coffre::du_dossier(&self.dossier, &self.protection);
        // Les refus qu'on peut dire sans réseau passent d'abord.
        let (_, dns) = dns_de_l_utilisateur(&parametres, &coffre)?;
        let serveur = if parametres.certificat_de_test {
            Serveur::Test
        } else {
            Serveur::Production
        };
        let stockage = Stockage::new(&coffre);
        let compte = compte(&stockage, serveur, &parametres.email, self.cgu_acceptees)
            .await
            .map_err(|e| e.to_string())?;
        let mut commande = CommandeAcme::nouvelle(&compte, domaine)
            .await
            .map_err(|e| e.to_string())?;
        let emission = emettre(&mut commande, &dns, domaine, &Politique::default())
            .await
            .map_err(|e| e.to_string())?;
        stockage
            .enregistrer(domaine, &emission.certificat)
            .map_err(|e| e.to_string())?;
        Ok(emission.avertissements)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    struct Imitation;

    impl Protection for Imitation {
        fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
            Ok(clair.iter().map(|o| o ^ 0x5a).collect())
        }
        fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
            Ok(chiffre.iter().map(|o| o ^ 0x5a).collect())
        }
    }

    const JETON: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

    fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        (temp, dossier)
    }

    fn parametres(fournisseur: &str) -> Parametres {
        Parametres {
            domaine: "exemple.duckdns.org".to_owned(),
            fournisseur: fournisseur.to_owned(),
            ..Parametres::default()
        }
    }

    fn regler(dossier: &Dossier, parametres: &Parametres) {
        let mut reglages = Reglages::default();
        reglages.regler_l_appli(parametres).unwrap();
        reglages.enregistrer(dossier).unwrap();
    }

    #[test]
    fn le_client_dns_se_construit_depuis_les_reglages_et_le_secret() {
        let (_t, dossier) = dossier_jetable();
        let coffre = Coffre::du_dossier(&dossier, &Imitation);
        coffre
            .enregistrer(SECRET_DNS, &format!(r#"{{"jeton":"{JETON}"}}"#))
            .unwrap();
        let (fournisseur, _) = dns_de_l_utilisateur(&parametres("duckdns"), &coffre).unwrap();
        assert_eq!(fournisseur, Fournisseur::DuckDns);
    }

    #[test]
    fn des_identifiants_absents_illisibles_ou_invalides_sont_dits_sans_les_citer() {
        let (_t, dossier) = dossier_jetable();
        let coffre = Coffre::du_dossier(&dossier, &Imitation);
        let erreur = |p: &Parametres| dns_de_l_utilisateur(p, &coffre).err().expect("doit refuser");
        assert!(erreur(&parametres("duckdns")).contains("ne sont pas enregistrés"));
        coffre.enregistrer(SECRET_DNS, "pas du json").unwrap();
        assert!(erreur(&parametres("duckdns")).contains("illisibles"));
        coffre
            .enregistrer(SECRET_DNS, r#"{"jeton":"pas-un-uuid-valide"}"#)
            .unwrap();
        let invalide = erreur(&parametres("duckdns"));
        assert!(
            invalide.contains("incomplets ou invalides"),
            "l'erreur d'identifiants invalides n'est pas celle attendue"
        );
        // Un fournisseur inconnu, même avec de bons identifiants.
        coffre
            .enregistrer(SECRET_DNS, &format!(r#"{{"jeton":"{JETON}"}}"#))
            .unwrap();
        assert!(erreur(&parametres("route53")).contains("pas pris en charge"));
        // Jamais la valeur saisie dans le message.
        assert!(
            !invalide.contains("pas-un-uuid"),
            "un message d'erreur d'identifiants recopie la saisie"
        );
    }

    #[tokio::test]
    async fn sans_accord_d_abonne_aucun_compte_n_est_cree_et_rien_ne_part() {
        let (_t, dossier) = dossier_jetable();
        regler(&dossier, &parametres("duckdns"));
        Coffre::du_dossier(&dossier, &Imitation)
            .enregistrer(SECRET_DNS, &format!(r#"{{"jeton":"{JETON}"}}"#))
            .unwrap();
        let mut certificats = CertificatsReels::new(dossier.clone(), Imitation);
        assert!(!certificats.cgu_acceptees, "refusé par défaut");
        let erreur = certificats.obtenir("exemple.duckdns.org").await.unwrap_err();
        assert!(
            erreur.contains("accord d'abonné"),
            "le refus n'est pas celui de l'accord d'abonné"
        );
        assert!(certificats.range().is_none());
        let coffre = Coffre::du_dossier(&dossier, &Imitation);
        assert!(
            Stockage::new(&coffre).lire_compte("acme-compte-prod").is_none(),
            "aucun compte lu"
        );
    }

    #[tokio::test]
    async fn sans_identifiants_dns_l_obtention_s_arrete_avant_tout() {
        let (_t, dossier) = dossier_jetable();
        regler(&dossier, &parametres("duckdns"));
        let mut certificats = CertificatsReels::new(dossier, Imitation);
        certificats.cgu_acceptees = true;
        let erreur = certificats.obtenir("exemple.duckdns.org").await.unwrap_err();
        assert!(
            erreur.contains("ne sont pas enregistrés"),
            "l'identifiant manquant n'est pas dit"
        );
    }

    #[test]
    fn rien_de_range_veut_dire_pas_de_certificat() {
        let (_t, dossier) = dossier_jetable();
        let certificats = CertificatsReels::new(dossier, Imitation);
        assert!(certificats.range().is_none());
    }
}
