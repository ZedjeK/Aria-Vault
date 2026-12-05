//! Les fournisseurs DNS de Vault : DuckDNS, Cloudflare, OVHcloud et deSEC.
//!
//! Ils servent ici à publier la preuve DNS-01 du certificat Let's Encrypt : poser, puis retirer, l'enregistrement
//! TXT `_acme-challenge.<domaine>`. Publier l'adresse IP du PC viendra avec le module de l'IP dynamique.
//!
//! **Aucun message ne contient un secret ni une URL.** Les requêtes passent par `http::Http`, dont les erreurs ne
//! disent que leur catégorie ; un refus du fournisseur ne cite que son message, passé par [`expurger`], qui efface
//! les secrets connus et les motifs usuels (`token=`, `Bearer`…). C'est par une erreur de certificat, qui citait
//! l'adresse de mise à jour de DuckDNS, que la 0.8.x a écrit un jeton en clair dans son journal.
//!
//! Les identifiants viennent de `secrets\dns-identifiants` : un objet JSON de texte dont les clés dépendent du
//! fournisseur (voir [`Fournisseur::champs`]).

mod cloudflare;
mod desec;
mod duckdns;
pub mod http;
mod ovh;

use std::collections::BTreeMap;
use std::fmt;
use std::net::Ipv4Addr;
use std::sync::Arc;

use serde_json::Value;

use http::{ErreurHttp, Http, Reponse};

/// Les fournisseurs gérés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fournisseur {
    DuckDns,
    Cloudflare,
    Ovh,
    Desec,
}

/// Un identifiant à saisir pour un fournisseur.
#[derive(Debug, PartialEq, Eq)]
pub struct Champ {
    pub cle: &'static str,
    pub libelle: &'static str,
    /// Le champ est un secret : il ne s'affiche jamais en clair.
    pub secret: bool,
    /// Les valeurs permises, si la liste est fermée (la région d'OVHcloud) ; vide sinon.
    pub choix: &'static [&'static str],
    pub defaut: Option<&'static str>,
}

const CHAMPS_JETON_DUCKDNS: &[Champ] = &[Champ {
    cle: "jeton",
    libelle: "Jeton DuckDNS",
    secret: true,
    choix: &[],
    defaut: None,
}];
const CHAMPS_JETON_CLOUDFLARE: &[Champ] = &[Champ {
    cle: "jeton",
    libelle: "Jeton d'API Cloudflare",
    secret: true,
    choix: &[],
    defaut: None,
}];
const CHAMPS_JETON_DESEC: &[Champ] = &[Champ {
    cle: "jeton",
    libelle: "Jeton deSEC",
    secret: true,
    choix: &[],
    defaut: None,
}];
const CHAMPS_OVH: &[Champ] = &[
    Champ {
        cle: "endpoint",
        libelle: "Région du compte",
        secret: false,
        choix: &["ovh-eu", "ovh-ca", "ovh-us"],
        defaut: Some("ovh-eu"),
    },
    Champ {
        cle: "applicationKey",
        libelle: "Application key",
        secret: false,
        choix: &[],
        defaut: None,
    },
    Champ {
        cle: "applicationSecret",
        libelle: "Application secret",
        secret: true,
        choix: &[],
        defaut: None,
    },
    Champ {
        cle: "consumerKey",
        libelle: "Consumer key",
        secret: true,
        choix: &[],
        defaut: None,
    },
];

impl Fournisseur {
    /// Tous les fournisseurs, DuckDNS d'abord.
    pub const TOUS: [Self; 4] = [Self::DuckDns, Self::Cloudflare, Self::Ovh, Self::Desec];

    /// L'identifiant écrit dans les réglages (le même que dans la 0.8.x).
    pub const fn id(self) -> &'static str {
        match self {
            Self::DuckDns => "duckdns",
            Self::Cloudflare => "cloudflare",
            Self::Ovh => "ovh",
            Self::Desec => "desec",
        }
    }

    pub fn depuis_id(id: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|f| f.id() == id)
    }

    pub const fn nom(self) -> &'static str {
        match self {
            Self::DuckDns => "DuckDNS",
            Self::Cloudflare => "Cloudflare",
            Self::Ovh => "OVHcloud",
            Self::Desec => "deSEC",
        }
    }

    /// Un domaine d'exemple, pour les messages d'erreur.
    pub const fn exemple(self) -> &'static str {
        match self {
            Self::DuckDns => "exemple.duckdns.org",
            Self::Cloudflare | Self::Ovh => "vault.exemple.fr",
            Self::Desec => "exemple.dedyn.io",
        }
    }

    /// Le domaine imposé par le fournisseur, s'il y en a un.
    pub const fn suffixe(self) -> Option<&'static str> {
        match self {
            Self::DuckDns => Some(".duckdns.org"),
            _ => None,
        }
    }

    /// Les identifiants à saisir.
    pub const fn champs(self) -> &'static [Champ] {
        match self {
            Self::DuckDns => CHAMPS_JETON_DUCKDNS,
            Self::Cloudflare => CHAMPS_JETON_CLOUDFLARE,
            Self::Ovh => CHAMPS_OVH,
            Self::Desec => CHAMPS_JETON_DESEC,
        }
    }
}

/// Les identifiants d'un fournisseur, validés. Leur `Debug` ne montre que les noms des champs.
#[derive(Clone, PartialEq, Eq)]
pub struct Identifiants {
    valeurs: BTreeMap<String, String>,
}

impl Identifiants {
    /// La valeur d'un champ ; vide s'il n'y en a pas (la validation l'a refusé avant).
    pub fn get(&self, cle: &str) -> &str {
        self.valeurs.get(cle).map_or("", String::as_str)
    }

    /// Les valeurs nettoyées, champ par champ : ce qu'on range dans `secrets\dns-identifiants`.
    pub const fn valeurs(&self) -> &BTreeMap<String, String> {
        &self.valeurs
    }
}

impl fmt::Debug for Identifiants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identifiants")
            .field("champs", &self.valeurs.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Un jeton DuckDNS est un UUID : `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
fn est_un_uuid(texte: &str) -> bool {
    let groupes: Vec<&str> = texte.split('-').collect();
    groupes.len() == 5
        && groupes
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// Une clé d'API : 8 à 300 caractères imprimables, sans espace.
fn est_une_cle(texte: &str) -> bool {
    (8..=300).contains(&texte.len()) && texte.bytes().all(|c| (b'!'..=b'~').contains(&c))
}

/// Nettoie les identifiants saisis et les valide. En cas d'erreur, un message par champ, sans citer la valeur.
///
/// # Errors
/// Un champ manque, a une valeur inconnue (région) ou invalide : les messages, par clé de champ.
pub fn valider(
    fournisseur: Fournisseur,
    saisis: &BTreeMap<String, String>,
) -> Result<Identifiants, BTreeMap<String, String>> {
    let mut propres = BTreeMap::new();
    let mut erreurs = BTreeMap::new();
    for champ in fournisseur.champs() {
        let mut valeur = saisis.get(champ.cle).map_or("", |v| v.trim()).to_owned();
        if valeur.is_empty() {
            valeur = champ.defaut.unwrap_or("").to_owned();
        }
        let probleme = if valeur.is_empty() {
            Some(format!("{} : obligatoire", champ.libelle))
        } else if !champ.choix.is_empty() {
            (!champ.choix.contains(&valeur.as_str())).then(|| format!("{} : valeur inconnue", champ.libelle))
        } else if fournisseur == Fournisseur::DuckDns && champ.cle == "jeton" {
            (!est_un_uuid(&valeur))
                .then(|| "le jeton DuckDNS doit ressembler à xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx".to_owned())
        } else {
            (!est_une_cle(&valeur)).then(|| {
                format!(
                    "{} : valeur invalide (vérifie le copier-coller, sans espace)",
                    champ.libelle
                )
            })
        };
        if let Some(message) = probleme {
            erreurs.insert(champ.cle.to_owned(), message);
        }
        propres.insert(champ.cle.to_owned(), valeur);
    }
    if erreurs.is_empty() {
        Ok(Identifiants { valeurs: propres })
    } else {
        Err(erreurs)
    }
}

/// Une étiquette de nom de domaine : lettres minuscules, chiffres et tirets, ni tiret au début ni à la fin.
fn est_une_etiquette(texte: &str) -> bool {
    let octets = texte.as_bytes();
    (1..=63).contains(&octets.len())
        && octets
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && octets.first() != Some(&b'-')
        && octets.last() != Some(&b'-')
}

/// Une extension (`fr`, `com`, `io`) ou un domaine international (`xn--…`).
fn est_une_extension(texte: &str) -> bool {
    let lettres = (2..=63).contains(&texte.len()) && texte.bytes().all(|c| c.is_ascii_lowercase());
    let international = texte
        .strip_prefix("xn--")
        .is_some_and(|reste| (1..=59).contains(&reste.len()) && est_une_etiquette(reste));
    lettres || international
}

/// Accepte `https://Vault.Exemple.fr/` comme `vault.exemple.fr`, et vérifie que le domaine convient au fournisseur.
///
/// # Errors
/// Le message à montrer : domaine vide, trop long, pas un nom complet, ou pas du domaine du fournisseur.
pub fn normaliser_domaine(fournisseur: Fournisseur, saisi: &str) -> Result<String, String> {
    let minuscules = saisi.trim().to_lowercase();
    let sans_schema = minuscules
        .strip_prefix("https://")
        .or_else(|| minuscules.strip_prefix("http://"))
        .unwrap_or(&minuscules);
    let domaine = sans_schema.trim_end_matches('/').trim_end_matches('.');
    if domaine.is_empty() {
        return Err("le domaine est obligatoire".to_owned());
    }
    if domaine.len() > 253 {
        return Err("domaine trop long".to_owned());
    }
    let exemple = fournisseur.exemple();
    let parties: Vec<&str> = domaine.split('.').collect();
    if !parties.iter().all(|p| est_une_etiquette(p)) {
        return Err(format!(
            "« {domaine} » n'est pas un nom de domaine valide (exemple : {exemple})"
        ));
    }
    if parties.len() < 2 || !parties.last().is_some_and(|e| est_une_extension(e)) {
        return Err(format!(
            "« {domaine} » n'est pas un nom de domaine complet (exemple : {exemple})"
        ));
    }
    if let Some(suffixe) = fournisseur.suffixe()
        && (!domaine.ends_with(suffixe) || parties.len() < 3)
    {
        return Err(format!(
            "« {domaine} » n'est pas un sous-domaine {} (exemple : {exemple})",
            fournisseur.nom()
        ));
    }
    Ok(domaine.to_owned())
}

/// L'enregistrement TXT posé, de quoi le retirer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pose {
    /// La zone DNS, ou ce qui en tient lieu chez le fournisseur.
    pub zone: String,
    /// De quoi retrouver l'enregistrement : son identifiant, ou son nom.
    pub id: String,
}

/// Ce que le certificat demande à un fournisseur DNS.
pub trait Dns: Send + Sync {
    /// Pose l'enregistrement `_acme-challenge.<domaine>` en TXT, avec cette valeur.
    ///
    /// # Errors
    /// Pas de réponse, jeton refusé, zone introuvable, réponse inattendue.
    fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns>;

    /// Retire l'enregistrement posé. Un enregistrement déjà absent n'est pas une erreur.
    ///
    /// # Errors
    /// Pas de réponse, jeton refusé, réponse inattendue.
    fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns>;

    /// L'adresse IPv4 de l'enregistrement A du domaine chez le fournisseur ; rien s'il n'y en a pas encore. Chez
    /// DuckDNS, rien non plus : son API ne lit pas sans modifier (voir `lecture_par_dns_public`).
    ///
    /// # Errors
    /// Pas de réponse, jeton refusé, zone introuvable, réponse inattendue.
    fn lire_a(&self, domaine: &str) -> Result<Option<Ipv4Addr>, ErreurDns>;

    /// Fait pointer le domaine vers cette adresse : remplace son enregistrement A, ou le crée.
    ///
    /// # Errors
    /// Pas de réponse, jeton refusé, zone introuvable, réponse inattendue.
    fn publier_a(&self, domaine: &str, ip: Ipv4Addr) -> Result<(), ErreurDns>;

    /// L'adresse publiée ne se lit pas par l'API du fournisseur mais par une requête DNS publique (DuckDNS).
    fn lecture_par_dns_public(&self) -> bool {
        false
    }
}

/// Pourquoi un fournisseur n'a pas fait ce qu'on lui demandait. Jamais de secret ni d'URL dedans.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurDns {
    #[error("{fournisseur} : {cause}")]
    Reseau {
        fournisseur: &'static str,
        cause: ErreurHttp,
    },
    #[error("{fournisseur} a refusé la demande (HTTP {statut}){detail}")]
    Refus {
        fournisseur: &'static str,
        statut: u16,
        /// ` : message du fournisseur`, expurgé ; vide s'il n'en a pas donné.
        detail: String,
    },
    #[error("{fournisseur} : zone DNS de {domaine} introuvable (le jeton a-t-il le droit de la lire ?)")]
    ZoneIntrouvable {
        fournisseur: &'static str,
        domaine: String,
    },
    #[error("{fournisseur} : réponse inattendue ({quoi})")]
    Reponse {
        fournisseur: &'static str,
        quoi: &'static str,
    },
}

/// Le client d'un fournisseur, avec ses identifiants validés.
pub fn client(fournisseur: Fournisseur, identifiants: &Identifiants, http: Arc<dyn Http>) -> Box<dyn Dns> {
    match fournisseur {
        Fournisseur::DuckDns => Box::new(duckdns::DuckDns::new(http, identifiants)),
        Fournisseur::Cloudflare => Box::new(cloudflare::Cloudflare::new(http, identifiants)),
        Fournisseur::Ovh => Box::new(ovh::Ovh::new(http, identifiants)),
        Fournisseur::Desec => Box::new(desec::Desec::new(http, identifiants)),
    }
}

/// Efface d'un texte les secrets connus, puis les valeurs qui suivent `token=`, `key=`, `secret=`, `Bearer ` ou
/// `Token ` : ce qui reste peut aller dans un journal.
pub fn expurger(texte: &str, secrets: &[&str]) -> String {
    let mut propre = texte.to_owned();
    for secret in secrets.iter().filter(|s| s.len() >= 4) {
        propre = propre.replace(secret, "***");
    }
    for marque in ["token=", "key=", "secret=", "bearer ", "token "] {
        let mut depart = 0;
        loop {
            // Les minuscules ASCII gardent les positions : on cherche dans la copie, on remplace dans le texte.
            let bas = propre.to_ascii_lowercase();
            let Some(trouve) = bas.get(depart..).and_then(|reste| reste.find(marque)) else {
                break;
            };
            let debut = depart + trouve + marque.len();
            let fin = propre[debut..]
                .find(|c: char| c.is_whitespace() || "&\"',])}".contains(c))
                .map_or(propre.len(), |i| debut + i);
            propre.replace_range(debut..fin, "***");
            depart = debut + 3;
        }
    }
    propre
}

/// Le message d'un refus : celui que le fournisseur a mis dans sa réponse JSON (`errors[0].message`, `detail`,
/// `message`), sinon le début du corps ; expurgé et borné. Vide si la réponse n'a rien d'utile.
fn detail_du_refus(corps: &str, secrets: &[&str]) -> String {
    let json: Option<Value> = serde_json::from_str(corps).ok();
    let message = json
        .as_ref()
        .and_then(|j| {
            j.pointer("/errors/0/message")
                .or_else(|| j.get("detail"))
                .or_else(|| j.get("message"))
        })
        .and_then(Value::as_str)
        .map_or_else(|| corps.trim().to_owned(), str::to_owned);
    let message: String = expurger(&message, secrets).chars().take(200).collect();
    if message.is_empty() {
        String::new()
    } else {
        format!(" : {message}")
    }
}

/// Un refus du fournisseur, à partir de sa réponse.
fn refus(fournisseur: &'static str, reponse: &Reponse, secrets: &[&str]) -> ErreurDns {
    ErreurDns::Refus {
        fournisseur,
        statut: reponse.statut,
        detail: detail_du_refus(&reponse.corps, secrets),
    }
}

/// Le nom du défi DNS-01 : `_acme-challenge.<domaine>`.
fn nom_du_defi(domaine: &str) -> String {
    format!("_acme-challenge.{domaine}")
}

/// Les zones où chercher un domaine, de la plus précise à la plus large : `a.b.fr` donne `a.b.fr`, `b.fr`.
fn zones_candidates(domaine: &str) -> Vec<String> {
    let etiquettes: Vec<&str> = domaine.split('.').collect();
    (0..etiquettes.len().saturating_sub(1))
        .map(|i| etiquettes[i..].join("."))
        .collect()
}

/// Le nom relatif à la zone : `_acme-challenge.vault` pour `_acme-challenge.vault.exemple.fr` dans `exemple.fr`.
fn relatif(nom: &str, zone: &str) -> String {
    nom.strip_suffix(zone)
        .map_or(nom, |reste| reste.trim_end_matches('.'))
        .to_owned()
}

/// Encode un texte pour une adresse : seuls les caractères sûrs restent tels quels.
fn encoder(texte: &str) -> String {
    texte
        .bytes()
        .map(|c| {
            if c.is_ascii_alphanumeric() || b"-._~".contains(&c) {
                char::from(c).to_string()
            } else {
                format!("%{c:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saisie(paires: &[(&str, &str)]) -> BTreeMap<String, String> {
        paires
            .iter()
            .map(|(c, v)| ((*c).to_owned(), (*v).to_owned()))
            .collect()
    }

    const UUID: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

    #[test]
    fn les_identifiants_des_fournisseurs_sont_ceux_de_la_0_8() {
        assert_eq!(
            Fournisseur::TOUS.map(Fournisseur::id),
            ["duckdns", "cloudflare", "ovh", "desec"]
        );
        for f in Fournisseur::TOUS {
            assert_eq!(Fournisseur::depuis_id(f.id()), Some(f));
        }
        assert_eq!(Fournisseur::depuis_id("route53"), None);
        let ovh: Vec<_> = Fournisseur::Ovh.champs().iter().map(|c| c.cle).collect();
        assert_eq!(
            ovh,
            ["endpoint", "applicationKey", "applicationSecret", "consumerKey"]
        );
    }

    #[test]
    fn un_jeton_duckdns_est_un_uuid() {
        let ok = valider(Fournisseur::DuckDns, &saisie(&[("jeton", UUID)])).unwrap();
        assert_eq!(ok.get("jeton"), UUID);
        for mauvais in [
            "",
            "abc",
            "0123abcd-4567-89ab-cdef-0123456789a",
            "0123abcd-4567-89ab-cdef-0123456789zz",
        ] {
            let erreurs = valider(Fournisseur::DuckDns, &saisie(&[("jeton", mauvais)])).unwrap_err();
            assert!(erreurs.contains_key("jeton"), "{mauvais}");
            assert!(!erreurs["jeton"].contains(mauvais) || mauvais.is_empty());
        }
    }

    #[test]
    fn la_validation_nettoie_les_espaces_et_ne_cite_jamais_la_valeur() {
        let ok = valider(
            Fournisseur::Cloudflare,
            &saisie(&[("jeton", "  abcdefgh12345678  ")]),
        )
        .unwrap();
        assert_eq!(ok.get("jeton"), "abcdefgh12345678");
        let erreurs = valider(
            Fournisseur::Cloudflare,
            &saisie(&[("jeton", "avec des espaces dedans")]),
        )
        .unwrap_err();
        assert_eq!(erreurs.len(), 1);
        assert!(!erreurs["jeton"].contains("espaces dedans"));
        assert!(valider(Fournisseur::Desec, &saisie(&[("jeton", "court")])).is_err());
    }

    #[test]
    fn ovh_veut_quatre_champs_et_une_region_connue() {
        let complet = saisie(&[
            ("applicationKey", "cleapplication"),
            ("applicationSecret", "secretapplication"),
            ("consumerKey", "cleconsommateur"),
        ]);
        let ok = valider(Fournisseur::Ovh, &complet).unwrap();
        assert_eq!(ok.get("endpoint"), "ovh-eu", "région par défaut");
        let mut autre = complet.clone();
        autre.insert("endpoint".to_owned(), "ovh-ca".to_owned());
        assert_eq!(
            valider(Fournisseur::Ovh, &autre).unwrap().get("endpoint"),
            "ovh-ca"
        );
        autre.insert("endpoint".to_owned(), "ovh-mars".to_owned());
        assert!(
            valider(Fournisseur::Ovh, &autre)
                .unwrap_err()
                .contains_key("endpoint")
        );
        let erreurs = valider(Fournisseur::Ovh, &saisie(&[])).unwrap_err();
        assert_eq!(
            erreurs.keys().map(String::as_str).collect::<Vec<_>>(),
            ["applicationKey", "applicationSecret", "consumerKey"]
        );
    }

    #[test]
    fn le_debug_des_identifiants_ne_montre_aucune_valeur() {
        let ids = valider(
            Fournisseur::Cloudflare,
            &saisie(&[("jeton", "valeur-secrete-1234")]),
        )
        .unwrap();
        let texte = format!("{ids:?}");
        assert!(
            texte.contains("jeton") && !texte.contains("valeur-secrete"),
            "{texte}"
        );
    }

    #[test]
    fn les_domaines_sont_normalises() {
        for (saisi, attendu) in [
            ("vault.exemple.fr", "vault.exemple.fr"),
            ("  https://Vault.Exemple.fr/  ", "vault.exemple.fr"),
            ("http://vault.exemple.fr./", "vault.exemple.fr"),
            ("a.b.exemple.com", "a.b.exemple.com"),
            ("coffre.xn--p1ai", "coffre.xn--p1ai"),
        ] {
            assert_eq!(
                normaliser_domaine(Fournisseur::Cloudflare, saisi).as_deref(),
                Ok(attendu),
                "{saisi}"
            );
        }
        for mauvais in [
            "",
            "   ",
            "localhost",
            "vault",
            "-a.exemple.fr",
            "a-.exemple.fr",
            "a_b.exemple.fr",
            "a..exemple.fr",
            "exemple.f",
            "exemple.123",
            "vault.exemple.fr:8443",
            "é.exemple.fr",
        ] {
            assert!(
                normaliser_domaine(Fournisseur::Cloudflare, mauvais).is_err(),
                "{mauvais:?}"
            );
        }
        assert!(normaliser_domaine(Fournisseur::Cloudflare, &format!("{}.fr", "a".repeat(64))).is_err());
        assert!(
            normaliser_domaine(
                Fournisseur::Cloudflare,
                &format!("{}.fr", vec!["a".repeat(60); 5].join("."))
            )
            .is_err()
        );
    }

    #[test]
    fn duckdns_n_accepte_que_ses_sous_domaines() {
        assert_eq!(
            normaliser_domaine(Fournisseur::DuckDns, "Exemple.DuckDNS.org").as_deref(),
            Ok("exemple.duckdns.org")
        );
        for mauvais in [
            "duckdns.org",
            "exemple.fr",
            "exemple.duckdns.org.evil.fr",
            "exempleduckdns.org",
        ] {
            let erreur = normaliser_domaine(Fournisseur::DuckDns, mauvais).unwrap_err();
            assert!(
                erreur.contains("DuckDNS") || erreur.contains("complet"),
                "{mauvais} : {erreur}"
            );
        }
    }

    #[test]
    fn les_secrets_connus_sont_effaces() {
        assert_eq!(
            expurger("erreur avec abcdefgh dedans", &["abcdefgh"]),
            "erreur avec *** dedans"
        );
        // Un secret trop court n'est pas cherché : il effacerait n'importe quoi.
        assert_eq!(expurger("un ab dans le texte", &["ab"]), "un ab dans le texte");
    }

    #[test]
    fn les_motifs_de_jeton_sont_effaces_meme_inconnus() {
        let url = "url: [https://www.duckdns.org/update?domains=x&token=0123abcd-4567&txt=zz&verbose=true]";
        let propre = expurger(url, &[]);
        assert!(!propre.contains("0123abcd"), "{propre}");
        assert!(propre.contains("token=***&txt=zz"), "{propre}");
        assert_eq!(
            expurger("Authorization: Bearer abc.def", &[]),
            "Authorization: Bearer ***"
        );
        assert_eq!(expurger("Token xyz123 refusé", &[]), "Token *** refusé");
        assert_eq!(expurger("TOKEN=Majuscule&b=1", &[]), "TOKEN=***&b=1");
        assert_eq!(
            expurger("deux token=a et token=b", &[]),
            "deux token=*** et token=***"
        );
    }

    #[test]
    fn le_detail_d_un_refus_vient_du_json_et_est_expurge() {
        let cloudflare = r#"{"success":false,"errors":[{"code":10000,"message":"Authentication error pour secretsecret"}]}"#;
        assert_eq!(
            detail_du_refus(cloudflare, &["secretsecret"]),
            " : Authentication error pour ***"
        );
        assert_eq!(
            detail_du_refus(r#"{"detail":"Invalid token."}"#, &[]),
            " : Invalid token."
        );
        assert_eq!(
            detail_du_refus(r#"{"message":"This call has not been granted"}"#, &[]),
            " : This call has not been granted"
        );
        assert_eq!(detail_du_refus("KO", &[]), " : KO");
        assert_eq!(detail_du_refus("   ", &[]), "");
        let long = "x".repeat(500);
        assert_eq!(detail_du_refus(&long, &[]).chars().count(), " : ".len() + 200);
    }

    #[test]
    fn les_noms_de_zones_vont_du_plus_precis_au_plus_large() {
        assert_eq!(
            zones_candidates("a.b.exemple.fr"),
            ["a.b.exemple.fr", "b.exemple.fr", "exemple.fr"]
        );
        assert_eq!(zones_candidates("exemple.fr"), ["exemple.fr"]);
        assert!(zones_candidates("fr").is_empty());
        assert_eq!(
            nom_du_defi("vault.exemple.fr"),
            "_acme-challenge.vault.exemple.fr"
        );
        assert_eq!(
            relatif("_acme-challenge.vault.exemple.fr", "exemple.fr"),
            "_acme-challenge.vault"
        );
        assert_eq!(
            relatif("_acme-challenge.exemple.fr", "exemple.fr"),
            "_acme-challenge"
        );
    }

    #[test]
    fn client_construit_chaque_fournisseur_avec_ses_identifiants() {
        use super::http::faux::{Faux, ok};
        // Pour chaque fournisseur : ses identifiants, un domaine, les réponses d'une pose réussie, et l'adresse que
        // la première requête doit viser.
        let ovh = saisie(&[
            ("applicationKey", "cleapplication"),
            ("applicationSecret", "secretapplication"),
            ("consumerKey", "cleconsommateur"),
        ]);
        let cas = [
            (
                Fournisseur::DuckDns,
                saisie(&[("jeton", UUID)]),
                "exemple.duckdns.org",
                vec![ok("OK")],
                "https://www.duckdns.org/",
            ),
            (
                Fournisseur::Cloudflare,
                saisie(&[("jeton", "jeton-cloudflare-1234")]),
                "vault.exemple.fr",
                vec![
                    ok(r#"{"result":[{"id":"z","name":"vault.exemple.fr"}]}"#),
                    ok(r#"{"result":{"id":"r"}}"#),
                ],
                "https://api.cloudflare.com/",
            ),
            (
                Fournisseur::Ovh,
                ovh,
                "vault.exemple.fr",
                vec![ok("1700000000"), ok("{}"), ok(r#"{"id":1}"#), ok("null")],
                "https://eu.api.ovh.com/",
            ),
            (
                Fournisseur::Desec,
                saisie(&[("jeton", "jeton-desec-12345")]),
                "vault.exemple.fr",
                vec![ok(r#"[{"name":"exemple.fr"}]"#), ok("[]")],
                "https://desec.io/",
            ),
        ];
        for (fournisseur, saisis, domaine, reponses, adresse) in cas {
            let ids = valider(fournisseur, &saisis).unwrap();
            let faux = Arc::new(Faux::new(reponses));
            let dns = client(fournisseur, &ids, faux.clone());
            let pose = dns
                .poser_txt(domaine, "valeur")
                .unwrap_or_else(|e| panic!("{} : {e}", fournisseur.id()));
            assert!(!pose.zone.is_empty(), "{}", fournisseur.id());
            assert!(
                faux.requetes()[0].url.starts_with(adresse),
                "{} : {}",
                fournisseur.id(),
                faux.requetes()[0].url
            );
        }
    }

    #[test]
    fn l_encodage_d_adresse_ne_laisse_que_les_caracteres_sans_danger() {
        assert_eq!(encoder("aZ09-._~"), "aZ09-._~");
        assert_eq!(encoder("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
    }

    #[test]
    fn une_erreur_dns_ne_dit_que_ce_qu_il_faut() {
        let reseau = ErreurDns::Reseau {
            fournisseur: "DuckDNS",
            cause: ErreurHttp::Delai,
        };
        assert_eq!(reseau.to_string(), "DuckDNS : délai dépassé");
        let refus = ErreurDns::Refus {
            fournisseur: "Cloudflare",
            statut: 403,
            detail: " : Authentication error".to_owned(),
        };
        assert_eq!(
            refus.to_string(),
            "Cloudflare a refusé la demande (HTTP 403) : Authentication error"
        );
    }
}
