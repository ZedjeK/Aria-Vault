//! Les réglages propres à Vault, rangés sous la clé `appli` de `reglages.json` (le socle garde les siens à côté).
//!
//! Aucun secret ici : les secrets vivent dans `secrets\`, un fichier par secret, sous les noms ci-dessous. Les
//! réglages que la 0.8.x notait en négatif (`sansIPAuto`, `sansSauvegardeAuto`) sont ici en positif, avec la même
//! valeur par défaut qu'avant : activés.

use serde::{Deserialize, Serialize};

/// Les identifiants du fournisseur DNS : un objet JSON de texte (`{"jeton": "…"}` pour DuckDNS), dont les clés
/// dépendent du fournisseur.
pub const SECRET_DNS: &str = "dns-identifiants";
/// La phrase qui chiffre les sauvegardes.
pub const SECRET_PHRASE: &str = "phrase-sauvegardes";
/// La clé d'installation de la synchronisation instantanée des téléphones (Bitwarden Push).
pub const SECRET_PUSH: &str = "push-cle";
/// Le mot de passe du serveur d'e-mails.
pub const SECRET_SMTP: &str = "smtp-mot-de-passe";

/// Les noms des secrets de l'appli, pour tout ce qui doit les parcourir.
pub const SECRETS: [&str; 4] = [SECRET_DNS, SECRET_PHRASE, SECRET_PUSH, SECRET_SMTP];

/// Le fournisseur DNS des réglages d'avant la 0.6, qui ne le notaient pas.
pub const FOURNISSEUR_PAR_DEFAUT: &str = "duckdns";

/// Les réglages de Vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Parametres {
    /// Le nom de domaine du coffre.
    pub domaine: String,
    /// Le fournisseur DNS : `duckdns`, `cloudflare`, `ovh` ou `desec`.
    pub fournisseur: String,
    /// L'adresse que Let's Encrypt prévient en cas de souci ; vide si aucune.
    pub email: String,
    /// La création de comptes est permise.
    pub inscriptions: bool,
    /// Les invitations sont permises.
    pub invitations: bool,
    /// L'adresse IP publique est publiée automatiquement chez le fournisseur DNS.
    pub ip_auto: bool,
    /// Le dossier des sauvegardes du coffre ; vide tant qu'il n'est pas choisi (aucune sauvegarde).
    pub dossier_sauvegarde: String,
    /// La sauvegarde quotidienne.
    pub sauvegarde_auto: bool,
    /// Les sauvegardes sont chiffrées par la phrase de `secrets\`.
    pub sauvegardes_chiffrees: bool,
    /// La date de la dernière sauvegarde (RFC 3339), absente s'il n'y en a pas eu.
    pub derniere_sauvegarde: Option<String>,
    /// Le PC ne se met pas en veille tant que le coffre est servi.
    pub empecher_veille: bool,
    /// Le certificat vient de l'environnement de test de Let's Encrypt (que rien ne reconnaît, mais aux limites de débit
    /// larges) : pour essayer sans risquer de faire refuser le domaine par le vrai.
    pub certificat_de_test: bool,
    /// La synchronisation instantanée des téléphones ; sa clé est dans `secrets\`.
    pub push: Option<ParametresPush>,
    /// Les e-mails ; le mot de passe est dans `secrets\`.
    pub smtp: Option<ParametresSmtp>,
}

/// La synchronisation instantanée des téléphones (hors la clé, qui est un secret).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ParametresPush {
    /// `us` ou `eu`.
    pub region: String,
    /// L'identifiant d'installation.
    pub id: String,
}

/// Le serveur d'e-mails (hors le mot de passe, qui est un secret).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ParametresSmtp {
    pub hote: String,
    /// 0 : le port de la sécurité choisie.
    pub port: u16,
    /// `starttls`, `force_tls` ou `off`.
    pub securite: String,
    pub utilisateur: String,
    /// L'adresse d'expédition.
    pub de: String,
}

impl Default for Parametres {
    fn default() -> Self {
        Self {
            domaine: String::new(),
            fournisseur: FOURNISSEUR_PAR_DEFAUT.to_owned(),
            email: String::new(),
            inscriptions: false,
            invitations: false,
            ip_auto: true,
            dossier_sauvegarde: String::new(),
            sauvegarde_auto: true,
            sauvegardes_chiffrees: false,
            derniere_sauvegarde: None,
            empecher_veille: false,
            certificat_de_test: false,
            push: None,
            smtp: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_valeurs_par_defaut_sont_celles_de_la_0_8() {
        let p = Parametres::default();
        assert!(p.ip_auto && p.sauvegarde_auto);
        assert!(!p.inscriptions && !p.invitations && !p.sauvegardes_chiffrees && !p.empecher_veille);
        assert!(!p.certificat_de_test, "le vrai Let's Encrypt par défaut");
        assert_eq!(p.fournisseur, "duckdns");
    }

    #[test]
    fn un_champ_absent_prend_sa_valeur_par_defaut_sans_emporter_les_autres() {
        let lu: Parametres = serde_json::from_str(r#"{"domaine": "coffre.exemple.org"}"#).unwrap();
        assert_eq!(lu.domaine, "coffre.exemple.org");
        assert!(lu.ip_auto && lu.sauvegarde_auto);
    }

    #[test]
    fn les_noms_de_secrets_sont_des_noms_valides_et_distincts() {
        for nom in SECRETS {
            assert!(aria_coeur::secrets::nom_valide(nom), "{nom}");
        }
        let mut tries = SECRETS.to_vec();
        tries.sort_unstable();
        tries.dedup();
        assert_eq!(tries.len(), SECRETS.len());
    }
}
