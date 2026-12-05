//! Le client ACME réel : `instant-acme`, avec `ring` pour la crypto et le magasin de certificats de Windows pour
//! vérifier Let's Encrypt (`rustls-platform-verifier`).
//!
//! Il n'est pas testé sans réseau : il se joue contre l'environnement de test de Let's Encrypt, avec un vrai domaine
//! et un vrai fournisseur DNS (voir la PR). Ce qui l'entoure (ordre des étapes, retrait du TXT, rangement,
//! renouvellement) est testé dans les autres modules.

use std::time::Duration;

use aria_coeur::secrets::Protection;
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, Identifier, LetsEncrypt, NewAccount,
    NewOrder, Order, OrderStatus, RetryPolicy,
};

use super::stockage::Stockage;
use super::{Autorite, Certificat, ErreurCertificat};
use crate::dns::expurger;

/// Le temps laissé à Let's Encrypt pour vérifier le TXT puis délivrer le certificat.
#[cfg_attr(test, allow(dead_code, reason = "joué contre Let's Encrypt, pas par un test"))]
const DELAI_VERIFICATION: Duration = Duration::from_secs(120);

/// Quel Let's Encrypt : le vrai, ou son environnement de test (mêmes étapes, certificat que rien ne reconnaît, et des
/// limites de débit beaucoup plus larges : c'est là qu'on essaie).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Serveur {
    Production,
    Test,
}

impl Serveur {
    fn adresse(self) -> String {
        match self {
            Self::Production => LetsEncrypt::Production,
            Self::Test => LetsEncrypt::Staging,
        }
        .url()
        .to_owned()
    }

    /// Le nom du secret qui garde le compte de ce serveur : un compte de test ne sert pas en production.
    pub const fn secret_du_compte(self) -> &'static str {
        match self {
            Self::Production => "acme-compte-prod",
            Self::Test => "acme-compte-test",
        }
    }
}

/// Une erreur d'`instant-acme`, ramenée à un texte que le journal peut garder : ce que Let's Encrypt a répondu, sans
/// motif de jeton, borné.
fn acme(erreur: &instant_acme::Error) -> ErreurCertificat {
    ErreurCertificat::Acme(expurger(&erreur.to_string(), &[]).chars().take(300).collect())
}

/// Le compte ACME de ce serveur : celui qui est rangé, sinon un compte neuf, rangé à son tour.
///
/// Créer un compte, c'est accepter l'accord d'abonné de Let's Encrypt : sans `cgu_acceptees`, rien n'est créé. `email`
/// (facultatif, vide si aucun) reçoit les avertissements d'expiration de Let's Encrypt.
///
/// # Errors
/// L'accord n'est pas accepté, Let's Encrypt ne répond pas ou refuse, ou le compte ne peut pas être rangé.
pub async fn compte<P: Protection>(
    stockage: &Stockage<'_, P>,
    serveur: Serveur,
    email: &str,
    cgu_acceptees: bool,
) -> Result<Account, ErreurCertificat> {
    let nom = serveur.secret_du_compte();
    if let Some(identifiants) = stockage
        .lire_compte(nom)
        .and_then(|json| serde_json::from_str::<AccountCredentials>(&json).ok())
    {
        // Un compte rangé qui ne se rouvre pas (supprimé chez Let's Encrypt, réseau coupé) : on en crée un neuf.
        if let Ok(constructeur) = Account::builder()
            && let Ok(compte) = constructeur.from_credentials(identifiants).await
        {
            return Ok(compte);
        }
    }
    if !cgu_acceptees {
        return Err(ErreurCertificat::CguRefusees);
    }
    let contact = (!email.is_empty()).then(|| format!("mailto:{email}"));
    let contacts: Vec<&str> = contact.iter().map(String::as_str).collect();
    let (compte, identifiants) = Account::builder()
        .map_err(|e| acme(&e))?
        .create(
            &NewAccount {
                contact: &contacts,
                terms_of_service_agreed: true,
                only_return_existing: false,
            },
            serveur.adresse(),
            None,
        )
        .await
        .map_err(|e| acme(&e))?;
    let json =
        serde_json::to_string(&identifiants).map_err(|_| ErreurCertificat::Illisible("compte ACME"))?;
    stockage.enregistrer_compte(nom, &json)?;
    Ok(compte)
}

/// Une commande de certificat chez Let's Encrypt, pour un domaine, validée par DNS-01.
#[cfg_attr(test, allow(dead_code, reason = "joué contre Let's Encrypt, pas par un test"))]
pub struct CommandeAcme {
    commande: Order,
}

#[cfg_attr(test, allow(dead_code, reason = "joué contre Let's Encrypt, pas par un test"))]
impl CommandeAcme {
    /// Ouvre la commande.
    ///
    /// # Errors
    /// Let's Encrypt ne répond pas ou refuse la commande (domaine refusé, limite de débit atteinte).
    pub async fn nouvelle(compte: &Account, domaine: &str) -> Result<Self, ErreurCertificat> {
        let identifiants = [Identifier::Dns(domaine.to_owned())];
        let commande = compte
            .new_order(&NewOrder::new(&identifiants))
            .await
            .map_err(|e| acme(&e))?;
        Ok(Self { commande })
    }
}

impl Autorite for CommandeAcme {
    async fn valeur_du_defi(&mut self) -> Result<String, ErreurCertificat> {
        let mut autorisations = self.commande.authorizations();
        while let Some(resultat) = autorisations.next().await {
            let mut autorisation = resultat.map_err(|e| acme(&e))?;
            match autorisation.status {
                AuthorizationStatus::Pending => {}
                AuthorizationStatus::Valid => continue,
                _ => {
                    return Err(ErreurCertificat::Acme(
                        "l'autorisation du domaine est refusée".to_owned(),
                    ));
                }
            }
            let defi = autorisation
                .challenge(ChallengeType::Dns01)
                .ok_or_else(|| ErreurCertificat::Acme("pas de défi DNS-01 proposé".to_owned()))?;
            return Ok(defi.key_authorization().dns_value());
        }
        Err(ErreurCertificat::Acme(
            "aucune autorisation en attente de validation".to_owned(),
        ))
    }

    async fn valider(&mut self) -> Result<Certificat, ErreurCertificat> {
        {
            let mut autorisations = self.commande.authorizations();
            while let Some(resultat) = autorisations.next().await {
                let mut autorisation = resultat.map_err(|e| acme(&e))?;
                if autorisation.status != AuthorizationStatus::Pending {
                    continue;
                }
                let mut defi = autorisation
                    .challenge(ChallengeType::Dns01)
                    .ok_or_else(|| ErreurCertificat::Acme("pas de défi DNS-01 proposé".to_owned()))?;
                defi.set_ready().await.map_err(|e| acme(&e))?;
            }
        }
        let attente = RetryPolicy::new().timeout(DELAI_VERIFICATION);
        let statut = self.commande.poll_ready(&attente).await.map_err(|e| acme(&e))?;
        if statut != OrderStatus::Ready {
            return Err(ErreurCertificat::Acme(format!(
                "la commande est {statut:?} : Let's Encrypt n'a pas retrouvé le TXT _acme-challenge (le fournisseur DNS \
                 l'a-t-il publié ?)"
            )));
        }
        let cle_pem = self.commande.finalize().await.map_err(|e| acme(&e))?;
        let chaine_pem = self
            .commande
            .poll_certificate(&attente)
            .await
            .map_err(|e| acme(&e))?;
        Ok(Certificat::nouveau(chaine_pem, cle_pem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aria_coeur::Dossier;
    use aria_coeur::secrets::Coffre;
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

    #[test]
    fn chaque_serveur_a_son_adresse_et_son_compte() {
        assert_eq!(
            Serveur::Production.adresse(),
            "https://acme-v02.api.letsencrypt.org/directory"
        );
        assert_eq!(
            Serveur::Test.adresse(),
            "https://acme-staging-v02.api.letsencrypt.org/directory"
        );
        assert_eq!(Serveur::Production.secret_du_compte(), "acme-compte-prod");
        assert_eq!(Serveur::Test.secret_du_compte(), "acme-compte-test");
        for serveur in [Serveur::Production, Serveur::Test] {
            assert!(aria_coeur::secrets::nom_valide(serveur.secret_du_compte()));
        }
    }

    #[tokio::test]
    async fn sans_accord_aucun_compte_n_est_cree_ni_aucune_requete_envoyee() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        let coffre = Coffre::du_dossier(&dossier, &Imitation);
        let stockage = Stockage::new(&coffre);
        let erreur = compte(&stockage, Serveur::Test, "moi@exemple.org", false)
            .await
            .err()
            .unwrap();
        assert!(matches!(erreur, ErreurCertificat::CguRefusees), "{erreur}");
        assert!(
            stockage.lire_compte("acme-compte-test").is_none(),
            "rien n'est rangé"
        );
    }

    #[tokio::test]
    async fn un_compte_range_illisible_sans_accord_ne_cree_rien() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        let coffre = Coffre::du_dossier(&dossier, &Imitation);
        let stockage = Stockage::new(&coffre);
        stockage
            .enregistrer_compte("acme-compte-test", "pas du json")
            .unwrap();
        let erreur = compte(&stockage, Serveur::Test, "", false).await.err().unwrap();
        assert!(matches!(erreur, ErreurCertificat::CguRefusees), "{erreur}");
    }
}
