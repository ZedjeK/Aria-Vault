//! L'ancien `config.json` de la 0.8.x et sa conversion en réglages et en secrets de la version sur le socle.
//!
//! Rien ne s'écrit ici : `convertir` lit, déchiffre ce qui se déchiffre et dit ce qui ne se reprend pas. Un secret
//! qui ne se déchiffre pas (autre compte Windows, bloc abîmé) ne fait pas échouer le reste : il est à ressaisir. Les
//! secrets ne sortent jamais de ce module autrement que dans `Converti::secrets`, et aucun message ne les cite.

use std::collections::BTreeMap;

use aria_coeur::secrets::Protection;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::parametres::{
    FOURNISSEUR_PAR_DEFAUT, Parametres, ParametresPush, ParametresSmtp, SECRET_DNS, SECRET_PHRASE,
    SECRET_PUSH, SECRET_SMTP,
};

/// Les champs que la 0.8.x écrivait. Un autre champ n'est pas repris, et le bilan le dit (son nom, jamais sa valeur).
const CHAMPS_CONNUS: [&str; 19] = [
    "domaine",
    "fournisseur",
    "identifiants",
    "jetonDuckDNS",
    "email",
    "inscriptions",
    "sansIPAuto",
    "dossierSauvegarde",
    "sansSauvegardeAuto",
    "derniereSauvegarde",
    "sauvegardesChiffrees",
    "phraseSauvegardes",
    "push",
    "smtp",
    "invitations",
    "sansVerifMaj",
    "empecherVeille",
    // Deux champs que les versions d'avant la 0.6 écrivaient encore parfois, sans effet depuis.
    "jeton",
    "jetonChiffre",
];

/// `config.json` de la 0.8.x. Les secrets y sont des blocs DPAPI encodés en base64, comme Go écrit un `[]byte`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AncienneConfig {
    #[serde(rename = "domaine")]
    pub domaine: String,
    #[serde(rename = "fournisseur")]
    pub fournisseur: String,
    #[serde(rename = "identifiants")]
    pub identifiants: String,
    #[serde(rename = "jetonDuckDNS")]
    pub jeton_duckdns: String,
    #[serde(rename = "email")]
    pub email: String,
    #[serde(rename = "inscriptions")]
    pub inscriptions: bool,
    #[serde(rename = "sansIPAuto")]
    pub sans_ip_auto: bool,
    #[serde(rename = "dossierSauvegarde")]
    pub dossier_sauvegarde: String,
    #[serde(rename = "sansSauvegardeAuto")]
    pub sans_sauvegarde_auto: bool,
    #[serde(rename = "derniereSauvegarde")]
    pub derniere_sauvegarde: String,
    #[serde(rename = "sauvegardesChiffrees")]
    pub sauvegardes_chiffrees: bool,
    #[serde(rename = "phraseSauvegardes")]
    pub phrase_sauvegardes: String,
    #[serde(rename = "push")]
    pub push: Option<AnciennePush>,
    #[serde(rename = "smtp")]
    pub smtp: Option<AncienSmtp>,
    #[serde(rename = "invitations")]
    pub invitations: bool,
    #[serde(rename = "sansVerifMaj")]
    pub sans_verif_maj: bool,
    #[serde(rename = "empecherVeille")]
    pub empecher_veille: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnciennePush {
    pub region: String,
    pub id: String,
    /// La clé d'installation, en bloc DPAPI base64.
    pub cle: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AncienSmtp {
    pub hote: String,
    pub port: i64,
    pub securite: String,
    pub utilisateur: String,
    /// Le mot de passe, en bloc DPAPI base64.
    #[serde(rename = "motDePasse")]
    pub mot_de_passe: String,
    pub de: String,
}

/// Un secret en clair, prêt à être rechiffré par le socle sous son nom.
pub struct Secret {
    pub nom: &'static str,
    /// Ce qu'il est, pour le bilan.
    pub libelle: &'static str,
    pub clair: String,
}

/// Ce que la conversion donne.
#[derive(Default)]
pub struct Converti {
    pub parametres: Parametres,
    /// Le réglage du socle : chercher une nouvelle version au lancement (l'ancien `sansVerifMaj`, inversé).
    pub chercher_mises_a_jour: bool,
    pub secrets: Vec<Secret>,
    pub repris: Vec<String>,
    pub non_repris: Vec<String>,
}

/// Lit le texte de `config.json`, et rend avec lui les noms des champs que la 0.8.x n'écrivait pas.
///
/// # Errors
/// Le texte n'est pas du JSON, ou pas un objet, ou un champ n'a pas le type que la 0.8.x lui donnait.
pub fn lire(texte: &str) -> Result<(AncienneConfig, Vec<String>), String> {
    let valeur: Value = serde_json::from_str(texte).map_err(|e| format!("pas du JSON ({e})"))?;
    let Value::Object(objet) = &valeur else {
        return Err("pas un objet JSON".to_owned());
    };
    let inconnus = objet
        .keys()
        .filter(|cle| !CHAMPS_CONNUS.contains(&cle.as_str()))
        .cloned()
        .collect();
    let ancienne = serde_json::from_value(valeur).map_err(|e| format!("un champ est illisible ({e})"))?;
    Ok((ancienne, inconnus))
}

/// Le texte clair d'un secret : `Ok(None)` s'il n'y en a pas, la raison s'il ne se déchiffre pas.
fn ouvrir(base64: &str, protection: &impl Protection) -> Result<Option<String>, String> {
    if base64.is_empty() {
        return Ok(None);
    }
    let chiffre = STANDARD
        .decode(base64)
        .map_err(|_| "ce n'est pas du base64".to_owned())?;
    if chiffre.is_empty() {
        return Ok(None);
    }
    let clair = protection
        .deproteger(&chiffre)
        .map_err(|e| format!("indéchiffrable, enregistré par un autre compte Windows ? ({e})"))?;
    String::from_utf8(clair)
        .map(Some)
        .map_err(|_| "le texte n'est pas lisible".to_owned())
}

/// Les identifiants DNS doivent former un objet JSON de texte, comme `Identifiants()` les lisait.
fn verifier_identifiants(clair: &str) -> Result<(), String> {
    serde_json::from_str::<BTreeMap<String, String>>(clair)
        .map(|_| ())
        .map_err(|_| "ce ne sont pas des identifiants lisibles".to_owned())
}

/// Convertit l'ancienne configuration. `protection` est celle de la 0.8.x (DPAPI sans entropie).
pub fn convertir(ancienne: &AncienneConfig, protection: &impl Protection) -> Converti {
    let mut repris = Vec::new();
    let mut non_repris = Vec::new();
    let mut secrets = Vec::new();
    let mut garder = |resultat: Result<Option<String>, String>, nom, libelle: &'static str| match resultat {
        Ok(Some(clair)) => secrets.push(Secret { nom, libelle, clair }),
        Ok(None) => {}
        Err(raison) => non_repris.push(format!("{libelle} : {raison} ; à ressaisir")),
    };

    // Identifiants DNS : les identifiants de la 0.6 priment, sinon le jeton DuckDNS des 0.5 et avant.
    let dns = if ancienne.identifiants.is_empty() {
        ouvrir(&ancienne.jeton_duckdns, protection)
            .map(|jeton| jeton.map(|jeton| json!({ "jeton": jeton }).to_string()))
    } else {
        ouvrir(&ancienne.identifiants, protection).and_then(|clair| {
            if let Some(texte) = &clair {
                verifier_identifiants(texte)?;
            }
            Ok(clair)
        })
    };
    garder(dns, SECRET_DNS, "identifiants DNS");
    garder(
        ouvrir(&ancienne.phrase_sauvegardes, protection),
        SECRET_PHRASE,
        "phrase des sauvegardes",
    );

    let push = ancienne.push.as_ref().map(|p| {
        garder(
            ouvrir(&p.cle, protection),
            SECRET_PUSH,
            "clé de la synchronisation des téléphones",
        );
        ParametresPush {
            region: p.region.clone(),
            id: p.id.clone(),
        }
    });
    let smtp = ancienne.smtp.as_ref().map(|s| {
        garder(
            ouvrir(&s.mot_de_passe, protection),
            SECRET_SMTP,
            "mot de passe du serveur d'e-mails",
        );
        ParametresSmtp {
            hote: s.hote.clone(),
            // 0 : le port de la sécurité choisie, comme dans la 0.8.x.
            port: u16::try_from(s.port).unwrap_or(0),
            securite: s.securite.clone(),
            utilisateur: s.utilisateur.clone(),
            de: s.de.clone(),
        }
    });

    // Une date nulle (Go écrivait l'an 1 avant d'omettre les dates vides) veut dire « jamais ».
    let derniere = (!ancienne.derniere_sauvegarde.is_empty()
        && !ancienne.derniere_sauvegarde.starts_with("0001-"))
    .then(|| ancienne.derniere_sauvegarde.clone());
    let fournisseur = if ancienne.fournisseur.is_empty() {
        FOURNISSEUR_PAR_DEFAUT.to_owned()
    } else {
        ancienne.fournisseur.clone()
    };

    if !ancienne.domaine.is_empty() {
        repris.push(format!("domaine et fournisseur DNS ({fournisseur})"));
    }
    if !ancienne.dossier_sauvegarde.is_empty() {
        repris.push("réglages des sauvegardes".to_owned());
    }
    if push.is_some() {
        repris.push("réglages de la synchronisation des téléphones".to_owned());
    }
    if smtp.is_some() {
        repris.push("réglages du serveur d'e-mails".to_owned());
    }
    repris.push("réglages généraux (inscriptions, invitations, IP, mises à jour, veille)".to_owned());

    Converti {
        parametres: Parametres {
            domaine: ancienne.domaine.clone(),
            fournisseur,
            email: ancienne.email.clone(),
            inscriptions: ancienne.inscriptions,
            invitations: ancienne.invitations,
            ip_auto: !ancienne.sans_ip_auto,
            dossier_sauvegarde: ancienne.dossier_sauvegarde.clone(),
            sauvegarde_auto: !ancienne.sans_sauvegarde_auto,
            sauvegardes_chiffrees: ancienne.sauvegardes_chiffrees,
            derniere_sauvegarde: derniere,
            empecher_veille: ancienne.empecher_veille,
            // La 0.8.x n'avait pas ce réglage : le vrai Let's Encrypt.
            certificat_de_test: false,
            push,
            smtp,
        },
        chercher_mises_a_jour: !ancienne.sans_verif_maj,
        secrets,
        repris,
        non_repris,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io;

    /// Une imitation de l'ancienne protection : un « ou exclu » réversible, et un bloc dont le premier octet est 0
    /// que personne ne déchiffre (un autre compte Windows).
    pub struct AncienneImitation;

    impl Protection for AncienneImitation {
        fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
            Ok(clair.iter().map(|o| o ^ 0x33).collect())
        }
        fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
            if chiffre.first() == Some(&0x33) {
                return Err(io::Error::other("autre compte"));
            }
            Ok(chiffre.iter().map(|o| o ^ 0x33).collect())
        }
    }

    /// Ce que la 0.8.x écrirait pour ce secret : le bloc, en base64.
    pub fn bloc(clair: &str) -> String {
        STANDARD.encode(AncienneImitation.proteger(clair.as_bytes()).unwrap())
    }

    /// Un bloc que l'imitation refuse : il commence par l'octet 0x33 une fois « déchiffré » (clair vide d'abord).
    pub fn bloc_d_un_autre_compte() -> String {
        STANDARD.encode([0x33, 0x01, 0x02])
    }

    pub fn config_complete() -> String {
        json!({
            "domaine": "coffre.exemple.org",
            "fournisseur": "cloudflare",
            "identifiants": bloc(r#"{"jeton":"cf-secret","zone":"z1"}"#),
            "email": "moi@exemple.org",
            "inscriptions": true,
            "sansIPAuto": true,
            "dossierSauvegarde": "D:\\Sauvegardes",
            "sansSauvegardeAuto": true,
            "derniereSauvegarde": "2026-12-04T08:21:35.123+01:00",
            "sauvegardesChiffrees": true,
            "phraseSauvegardes": bloc("phrase de sauvegarde secrete"),
            "push": { "region": "eu", "id": "id-installation", "cle": bloc("cle-push-secrete") },
            "smtp": {
                "hote": "smtp.exemple.org", "port": 587, "securite": "starttls",
                "utilisateur": "moi", "motDePasse": bloc("mdp-smtp-secret"), "de": "coffre@exemple.org"
            },
            "invitations": true,
            "sansVerifMaj": true,
            "empecherVeille": true
        })
        .to_string()
    }

    fn convertir_texte(texte: &str) -> Converti {
        let (ancienne, _) = lire(texte).unwrap();
        convertir(&ancienne, &AncienneImitation)
    }

    fn secret<'a>(converti: &'a Converti, nom: &str) -> Option<&'a str> {
        converti
            .secrets
            .iter()
            .find(|s| s.nom == nom)
            .map(|s| s.clair.as_str())
    }

    #[test]
    fn une_config_complete_se_convertit_en_entier() {
        let c = convertir_texte(&config_complete());
        let p = &c.parametres;
        assert_eq!(p.domaine, "coffre.exemple.org");
        assert_eq!(p.fournisseur, "cloudflare");
        assert_eq!(p.email, "moi@exemple.org");
        assert!(p.inscriptions && p.invitations && p.sauvegardes_chiffrees && p.empecher_veille);
        assert_eq!(p.dossier_sauvegarde, "D:\\Sauvegardes");
        assert_eq!(
            p.derniere_sauvegarde.as_deref(),
            Some("2026-12-04T08:21:35.123+01:00")
        );
        assert_eq!(
            p.push,
            Some(ParametresPush {
                region: "eu".into(),
                id: "id-installation".into()
            })
        );
        let smtp = p.smtp.as_ref().unwrap();
        assert_eq!(
            (smtp.hote.as_str(), smtp.port, smtp.securite.as_str()),
            ("smtp.exemple.org", 587, "starttls")
        );
        assert_eq!(
            (smtp.utilisateur.as_str(), smtp.de.as_str()),
            ("moi", "coffre@exemple.org")
        );
        assert_eq!(
            secret(&c, SECRET_DNS),
            Some(r#"{"jeton":"cf-secret","zone":"z1"}"#)
        );
        assert_eq!(secret(&c, SECRET_PHRASE), Some("phrase de sauvegarde secrete"));
        assert_eq!(secret(&c, SECRET_PUSH), Some("cle-push-secrete"));
        assert_eq!(secret(&c, SECRET_SMTP), Some("mdp-smtp-secret"));
        assert!(c.non_repris.is_empty(), "{:?}", c.non_repris);
    }

    #[test]
    fn les_reglages_en_negatif_sont_inverses() {
        let c = convertir_texte(&config_complete());
        assert!(!c.parametres.ip_auto, "sansIPAuto: true");
        assert!(!c.parametres.sauvegarde_auto, "sansSauvegardeAuto: true");
        assert!(!c.chercher_mises_a_jour, "sansVerifMaj: true");
        let defauts = convertir_texte(r#"{"domaine": "a.exemple.org"}"#);
        assert!(
            defauts.parametres.ip_auto && defauts.parametres.sauvegarde_auto && defauts.chercher_mises_a_jour
        );
    }

    #[test]
    fn le_jeton_duckdns_d_avant_la_0_6_devient_des_identifiants() {
        let texte = json!({ "domaine": "a.duckdns.org", "jetonDuckDNS": bloc("jeton-duck") }).to_string();
        let c = convertir_texte(&texte);
        assert_eq!(c.parametres.fournisseur, "duckdns");
        assert_eq!(secret(&c, SECRET_DNS), Some(r#"{"jeton":"jeton-duck"}"#));
    }

    #[test]
    fn les_identifiants_de_la_0_6_priment_sur_le_vieux_jeton() {
        let texte = json!({
            "domaine": "a.exemple.org", "fournisseur": "desec",
            "identifiants": bloc(r#"{"jeton":"neuf"}"#), "jetonDuckDNS": bloc("vieux")
        })
        .to_string();
        let c = convertir_texte(&texte);
        assert_eq!(secret(&c, SECRET_DNS), Some(r#"{"jeton":"neuf"}"#));
    }

    #[test]
    fn un_secret_d_un_autre_compte_n_empeche_pas_le_reste() {
        let texte = json!({
            "domaine": "a.exemple.org",
            "identifiants": bloc_d_un_autre_compte(),
            "phraseSauvegardes": bloc("phrase"),
        })
        .to_string();
        let c = convertir_texte(&texte);
        assert!(secret(&c, SECRET_DNS).is_none());
        assert_eq!(secret(&c, SECRET_PHRASE), Some("phrase"));
        assert_eq!(c.non_repris.len(), 1);
        assert!(
            c.non_repris[0].starts_with("identifiants DNS : indéchiffrable"),
            "{:?}",
            c.non_repris
        );
        assert!(c.non_repris[0].ends_with("à ressaisir"));
        assert_eq!(c.parametres.domaine, "a.exemple.org");
    }

    #[test]
    fn un_secret_qui_n_est_pas_du_base64_est_signale_sans_etre_cite() {
        let texte = json!({ "phraseSauvegardes": "ceci n'est pas du base64 !!" }).to_string();
        let c = convertir_texte(&texte);
        assert!(c.secrets.is_empty());
        assert_eq!(c.non_repris.len(), 1);
        assert!(!c.non_repris[0].contains("ceci n'est pas"), "{:?}", c.non_repris);
    }

    #[test]
    fn des_identifiants_qui_ne_sont_pas_du_json_ne_sont_pas_repris() {
        let texte = json!({ "identifiants": bloc("pas du json") }).to_string();
        let c = convertir_texte(&texte);
        assert!(secret(&c, SECRET_DNS).is_none());
        assert_eq!(c.non_repris.len(), 1);
        assert!(!c.non_repris[0].contains("pas du json"));
    }

    #[test]
    fn une_date_nulle_veut_dire_jamais_sauvegarde() {
        let texte = json!({ "derniereSauvegarde": "0001-01-01T00:00:00Z" }).to_string();
        assert_eq!(convertir_texte(&texte).parametres.derniere_sauvegarde, None);
    }

    #[test]
    fn un_port_smtp_hors_limites_vaut_zero() {
        let texte = json!({ "smtp": { "hote": "h", "port": 99999, "securite": "off" } }).to_string();
        assert_eq!(convertir_texte(&texte).parametres.smtp.unwrap().port, 0);
    }

    #[test]
    fn un_champ_inconnu_est_nomme_sans_sa_valeur() {
        let (_, inconnus) = lire(r#"{"domaine": "a", "futurReglage": "valeur secrete"}"#).unwrap();
        assert_eq!(inconnus, ["futurReglage"]);
    }

    #[test]
    fn un_fichier_qui_n_est_pas_un_objet_est_refuse() {
        assert!(lire("[1, 2]").is_err());
        assert!(lire("pas du json").is_err());
        assert!(lire(r#"{"inscriptions": "oui"}"#).is_err());
    }

    #[test]
    fn rien_de_secret_dans_les_lignes_du_bilan() {
        let c = convertir_texte(&config_complete());
        let tout = c
            .repris
            .iter()
            .chain(&c.non_repris)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        for clair in [
            "cf-secret",
            "phrase de sauvegarde",
            "cle-push-secrete",
            "mdp-smtp-secret",
        ] {
            assert!(!tout.contains(clair), "{clair}");
        }
    }
}
