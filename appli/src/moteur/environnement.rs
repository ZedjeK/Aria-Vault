//! La configuration de Vaultwarden, toute par l'environnement du processus : aucun `.env`, aucune variable de la
//! session de l'utilisateur. Seules les variables système de la liste blanche passent ; tout le reste de ce que
//! Vaultwarden lit vient des réglages d'Aria, qui en restent la seule source.
//!
//! Le panneau `/admin` reste fermé : ni `ADMIN_TOKEN` ni `DISABLE_ADMIN_TOKEN` ne sont jamais donnés, et
//! `ADMIN_TOKEN` n'est pas dans la liste blanche.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;

use super::Erreur;

/// Les variables système que Vaultwarden reçoit de la session, comparées sans tenir compte de la casse (Windows ne
/// la distingue pas).
const HERITEES: &[&str] = &[
    // Windows : sans SYSTEMROOT, Winsock refuse de démarrer.
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATH",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "COMPUTERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    // Autres systèmes (tests et compilation hors Windows).
    "HOME",
    "TMPDIR",
    "LANG",
    "TZ",
    // Proxy de sortie (icônes des sites, vérification des fuites de mots de passe).
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
];

/// Le nom d'expéditeur des e-mails de Vaultwarden.
const NOM_EXPEDITEUR: &str = "Aria Vault";

/// Ce qu'Aria règle dans Vaultwarden.
pub struct Options {
    /// Le nom de domaine du coffre (`vault.exemple.duckdns.org`), sans `https://`.
    pub domaine: String,
    /// Le port local, sur `127.0.0.1` uniquement.
    pub port: u16,
    /// Autorise la création de comptes.
    pub inscriptions: bool,
    /// Les organisations peuvent inviter de nouveaux comptes.
    pub invitations: bool,
    /// Les notifications push, ou rien.
    pub push: Option<Push>,
    /// L'envoi d'e-mails, ou rien.
    pub smtp: Option<Smtp>,
}

/// Le relais de notifications de Bitwarden.
pub struct Push {
    pub id: String,
    pub cle: String,
    /// Les adresses du relais et de l'identité d'une autre région ; `None` : la région par défaut (États-Unis).
    pub region: Option<RegionPush>,
}

/// Les adresses du relais d'une région.
pub struct RegionPush {
    pub relais: String,
    pub identite: String,
}

/// Le serveur d'envoi des e-mails.
pub struct Smtp {
    pub hote: String,
    pub port: u16,
    pub securite: String,
    /// Sans identifiant, Vaultwarden n'ouvre pas de session sur le serveur.
    pub utilisateur: Option<String>,
    pub mot_de_passe: Option<String>,
    pub de: String,
}

/// L'environnement de Vaultwarden : les variables système de la liste blanche prises dans `systeme` (en général
/// `std::env::vars_os()`), puis les réglages d'Aria. `donnees` est le dossier du coffre (`DATA_FOLDER`), `interface`
/// celui de l'interface web.
///
/// # Errors
/// Un domaine qui n'en est pas un, un port nul, ou une valeur qui contient un caractère nul ou un saut de ligne.
pub fn construire(
    donnees: &Path,
    interface: &Path,
    options: &Options,
    systeme: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Vec<(OsString, OsString)>, Erreur> {
    verifier_domaine(&options.domaine)?;
    if options.port == 0 {
        return Err(Erreur::Reglage("le port local ne peut pas être 0".to_owned()));
    }

    let mut regles: BTreeMap<&'static str, String> = BTreeMap::new();
    regles.insert("DATA_FOLDER", chemin(donnees)?);
    regles.insert("WEB_VAULT_FOLDER", chemin(interface)?);
    regles.insert("WEB_VAULT_ENABLED", "true".to_owned());
    regles.insert("ROCKET_ADDRESS", "127.0.0.1".to_owned());
    regles.insert("ROCKET_PORT", options.port.to_string());
    // L'IP du client vient du relais HTTPS, qui écrase `X-Real-IP` ; Vaultwarden ne la croit que de lui. Sans cette
    // règle, il l'accepte de toute adresse non publique (`IP_HEADER_TRUSTED_PROXIES=local`, son défaut).
    regles.insert("IP_HEADER", "X-Real-IP".to_owned());
    regles.insert("IP_HEADER_TRUSTED_PROXIES", "127.0.0.1".to_owned());
    regles.insert("DOMAIN", format!("https://{}", options.domaine));
    regles.insert("SIGNUPS_ALLOWED", options.inscriptions.to_string());
    regles.insert("INVITATIONS_ALLOWED", options.invitations.to_string());
    regles.insert("LOG_FILE", chemin(&donnees.join("vaultwarden.log"))?);
    regles.insert("LOG_LEVEL", "info".to_owned());
    regles.insert("EXTENDED_LOGGING", "true".to_owned());
    if let Some(push) = &options.push {
        regles.insert("PUSH_ENABLED", "true".to_owned());
        regles.insert("PUSH_INSTALLATION_ID", push.id.clone());
        regles.insert("PUSH_INSTALLATION_KEY", push.cle.clone());
        if let Some(region) = &push.region {
            regles.insert("PUSH_RELAY_URI", region.relais.clone());
            regles.insert("PUSH_IDENTITY_URI", region.identite.clone());
        }
    }
    if let Some(smtp) = &options.smtp {
        if smtp.hote.is_empty() {
            return Err(Erreur::Reglage(
                "le serveur d'e-mails n'a pas d'adresse".to_owned(),
            ));
        }
        regles.insert("SMTP_HOST", smtp.hote.clone());
        regles.insert("SMTP_PORT", smtp.port.to_string());
        regles.insert("SMTP_SECURITY", smtp.securite.clone());
        regles.insert("SMTP_FROM", smtp.de.clone());
        regles.insert("SMTP_FROM_NAME", NOM_EXPEDITEUR.to_owned());
        if let Some(utilisateur) = smtp.utilisateur.as_ref().filter(|u| !u.is_empty()) {
            regles.insert("SMTP_USERNAME", utilisateur.clone());
            regles.insert("SMTP_PASSWORD", smtp.mot_de_passe.clone().unwrap_or_default());
        }
    }
    for (nom, valeur) in &regles {
        if valeur.chars().any(|c| matches!(c, '\0' | '\n' | '\r')) {
            // Le nom seul : la valeur peut être un secret.
            return Err(Erreur::Reglage(format!(
                "{nom} contient un caractère nul ou un saut de ligne"
            )));
        }
    }

    let mut environnement: Vec<(OsString, OsString)> =
        systeme.into_iter().filter(|(nom, _)| herite(nom)).collect();
    environnement.extend(
        regles
            .into_iter()
            .map(|(nom, valeur)| (nom.into(), valeur.into())),
    );
    Ok(environnement)
}

fn herite(nom: &OsStr) -> bool {
    let nom = nom.to_string_lossy().to_ascii_uppercase();
    HERITEES.contains(&nom.as_str())
}

fn chemin(chemin: &Path) -> Result<String, Erreur> {
    chemin
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| Erreur::Reglage(format!("chemin sans équivalent texte : {}", chemin.display())))
}

/// Un nom de domaine : au moins deux étiquettes de lettres, chiffres et tirets (pas de tiret au bord), de 63
/// caractères au plus chacune, 253 au plus en tout. Ni `https://`, ni port, ni chemin.
fn verifier_domaine(domaine: &str) -> Result<(), Erreur> {
    let valide = !domaine.is_empty()
        && domaine.len() <= 253
        && domaine.contains('.')
        && domaine.split('.').all(|etiquette| {
            !etiquette.is_empty()
                && etiquette.len() <= 63
                && !etiquette.starts_with('-')
                && !etiquette.ends_with('-')
                && etiquette.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        });
    if valide {
        Ok(())
    } else {
        Err(Erreur::Reglage(format!(
            "« {domaine} » n'est pas un nom de domaine (par exemple vault.exemple.duckdns.org, sans https:// ni port)"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn options() -> Options {
        Options {
            domaine: "vault.exemple.duckdns.org".to_owned(),
            port: 8000,
            inscriptions: false,
            invitations: false,
            push: None,
            smtp: None,
        }
    }

    fn systeme(paires: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        paires
            .iter()
            .map(|(c, v)| (OsString::from(c), OsString::from(v)))
            .collect()
    }

    fn valeur(environnement: &[(OsString, OsString)], nom: &str) -> Option<String> {
        environnement
            .iter()
            .rev()
            .find(|(c, _)| c == nom)
            .map(|(_, v)| v.to_string_lossy().into_owned())
    }

    fn construire_avec(options: &Options, systeme: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
        construire(&PathBuf::from("coffre"), &PathBuf::from("web"), options, systeme).unwrap()
    }

    #[test]
    fn les_reglages_par_defaut_ecoutent_la_boucle_locale_et_ferment_les_inscriptions() {
        let env = construire_avec(&options(), vec![]);
        assert_eq!(valeur(&env, "ROCKET_ADDRESS").as_deref(), Some("127.0.0.1"));
        assert_eq!(valeur(&env, "ROCKET_PORT").as_deref(), Some("8000"));
        assert_eq!(
            valeur(&env, "DOMAIN").as_deref(),
            Some("https://vault.exemple.duckdns.org")
        );
        assert_eq!(valeur(&env, "SIGNUPS_ALLOWED").as_deref(), Some("false"));
        assert_eq!(valeur(&env, "INVITATIONS_ALLOWED").as_deref(), Some("false"));
        assert_eq!(valeur(&env, "DATA_FOLDER").as_deref(), Some("coffre"));
        assert_eq!(valeur(&env, "WEB_VAULT_FOLDER").as_deref(), Some("web"));
        assert_eq!(valeur(&env, "WEB_VAULT_ENABLED").as_deref(), Some("true"));
        let journal = PathBuf::from("coffre").join("vaultwarden.log");
        assert_eq!(valeur(&env, "LOG_FILE").as_deref(), journal.to_str());
    }

    #[test]
    fn vaultwarden_ne_croit_l_ip_du_client_que_du_relais() {
        let env = construire_avec(&options(), vec![]);
        assert_eq!(valeur(&env, "IP_HEADER").as_deref(), Some("X-Real-IP"));
        assert_eq!(
            valeur(&env, "IP_HEADER_TRUSTED_PROXIES").as_deref(),
            Some("127.0.0.1")
        );
        // Une variable de la session de l'utilisateur ne peut ni relâcher la confiance ni changer l'en-tête.
        let session = systeme(&[
            ("IP_HEADER", "X-Forwarded-For"),
            ("IP_HEADER_TRUSTED_PROXIES", "all"),
            ("ip_header_trusted_proxies", "all"),
        ]);
        let env = construire_avec(&options(), session);
        assert_eq!(valeur(&env, "IP_HEADER").as_deref(), Some("X-Real-IP"));
        assert_eq!(
            valeur(&env, "IP_HEADER_TRUSTED_PROXIES").as_deref(),
            Some("127.0.0.1")
        );
        let confiance = env
            .iter()
            .filter(|(nom, _)| {
                nom.to_string_lossy()
                    .eq_ignore_ascii_case("IP_HEADER_TRUSTED_PROXIES")
            })
            .count();
        assert_eq!(confiance, 1, "une seule valeur, la nôtre");
    }

    #[test]
    fn le_panneau_admin_n_est_jamais_ouvert() {
        let session = systeme(&[
            ("ADMIN_TOKEN", "secret"),
            ("admin_token", "secret"),
            ("DISABLE_ADMIN_TOKEN", "true"),
        ]);
        let env = construire_avec(&options(), session);
        for (nom, _) in &env {
            let nom = nom.to_string_lossy().to_ascii_uppercase();
            assert!(
                !nom.contains("ADMIN"),
                "{nom} ne devrait pas être donné à Vaultwarden"
            );
        }
    }

    #[test]
    fn seules_les_variables_systeme_de_la_liste_blanche_passent() {
        let session = systeme(&[
            ("SystemRoot", r"C:\Windows"),
            ("path", "C:\\Windows;C:\\Windows\\System32"),
            ("HTTPS_PROXY", "http://proxy:3128"),
            ("DATABASE_URL", "postgres://autre"),
            ("ROCKET_PORT", "9999"),
            ("DATA_FOLDER", "ailleurs"),
            ("SIGNUPS_ALLOWED", "true"),
            ("RUST_LOG", "trace"),
        ]);
        let env = construire_avec(&options(), session);
        assert_eq!(valeur(&env, "SystemRoot").as_deref(), Some(r"C:\Windows"));
        assert!(valeur(&env, "path").is_some());
        assert_eq!(valeur(&env, "HTTPS_PROXY").as_deref(), Some("http://proxy:3128"));
        assert_eq!(valeur(&env, "DATABASE_URL"), None);
        assert_eq!(valeur(&env, "RUST_LOG"), None);
        // Les réglages d'Aria priment : la valeur de la session n'est même pas transmise.
        assert_eq!(valeur(&env, "ROCKET_PORT").as_deref(), Some("8000"));
        assert_eq!(valeur(&env, "DATA_FOLDER").as_deref(), Some("coffre"));
        assert_eq!(valeur(&env, "SIGNUPS_ALLOWED").as_deref(), Some("false"));
        assert_eq!(env.iter().filter(|(c, _)| c == "DATA_FOLDER").count(), 1);
    }

    #[test]
    fn les_inscriptions_et_invitations_suivent_les_reglages() {
        let o = Options {
            inscriptions: true,
            invitations: true,
            ..options()
        };
        let env = construire_avec(&o, vec![]);
        assert_eq!(valeur(&env, "SIGNUPS_ALLOWED").as_deref(), Some("true"));
        assert_eq!(valeur(&env, "INVITATIONS_ALLOWED").as_deref(), Some("true"));
    }

    #[test]
    fn sans_push_ni_smtp_aucune_variable_de_ces_services() {
        let env = construire_avec(&options(), vec![]);
        for (nom, _) in &env {
            let nom = nom.to_string_lossy();
            assert!(!nom.starts_with("PUSH_") && !nom.starts_with("SMTP_"), "{nom}");
        }
    }

    #[test]
    fn le_push_donne_son_identite_et_sa_region_si_elle_est_autre() {
        let defaut = Options {
            push: Some(Push {
                id: "id-1".to_owned(),
                cle: "cle-1".to_owned(),
                region: None,
            }),
            ..options()
        };
        let env = construire_avec(&defaut, vec![]);
        assert_eq!(valeur(&env, "PUSH_ENABLED").as_deref(), Some("true"));
        assert_eq!(valeur(&env, "PUSH_INSTALLATION_ID").as_deref(), Some("id-1"));
        assert_eq!(valeur(&env, "PUSH_INSTALLATION_KEY").as_deref(), Some("cle-1"));
        assert_eq!(valeur(&env, "PUSH_RELAY_URI"), None);

        let europe = Options {
            push: Some(Push {
                id: "id-1".to_owned(),
                cle: "cle-1".to_owned(),
                region: Some(RegionPush {
                    relais: "https://push.bitwarden.eu".to_owned(),
                    identite: "https://identity.bitwarden.eu".to_owned(),
                }),
            }),
            ..options()
        };
        let env = construire_avec(&europe, vec![]);
        assert_eq!(
            valeur(&env, "PUSH_RELAY_URI").as_deref(),
            Some("https://push.bitwarden.eu")
        );
        assert_eq!(
            valeur(&env, "PUSH_IDENTITY_URI").as_deref(),
            Some("https://identity.bitwarden.eu")
        );
    }

    fn smtp(utilisateur: Option<&str>) -> Smtp {
        Smtp {
            hote: "smtp.exemple.fr".to_owned(),
            port: 587,
            securite: "starttls".to_owned(),
            utilisateur: utilisateur.map(str::to_owned),
            mot_de_passe: utilisateur.map(|_| "mdp".to_owned()),
            de: "coffre@exemple.fr".to_owned(),
        }
    }

    #[test]
    fn le_smtp_avec_identifiant_donne_l_utilisateur_et_le_mot_de_passe() {
        let o = Options {
            smtp: Some(smtp(Some("moi"))),
            ..options()
        };
        let env = construire_avec(&o, vec![]);
        assert_eq!(valeur(&env, "SMTP_HOST").as_deref(), Some("smtp.exemple.fr"));
        assert_eq!(valeur(&env, "SMTP_PORT").as_deref(), Some("587"));
        assert_eq!(valeur(&env, "SMTP_SECURITY").as_deref(), Some("starttls"));
        assert_eq!(valeur(&env, "SMTP_FROM").as_deref(), Some("coffre@exemple.fr"));
        assert_eq!(valeur(&env, "SMTP_FROM_NAME").as_deref(), Some("Aria Vault"));
        assert_eq!(valeur(&env, "SMTP_USERNAME").as_deref(), Some("moi"));
        assert_eq!(valeur(&env, "SMTP_PASSWORD").as_deref(), Some("mdp"));
    }

    #[test]
    fn le_smtp_sans_identifiant_n_ouvre_pas_de_session() {
        for utilisateur in [None, Some("")] {
            let mut s = smtp(None);
            s.utilisateur = utilisateur.map(str::to_owned);
            let o = Options {
                smtp: Some(s),
                ..options()
            };
            let env = construire_avec(&o, vec![]);
            assert_eq!(valeur(&env, "SMTP_USERNAME"), None);
            assert_eq!(valeur(&env, "SMTP_PASSWORD"), None);
        }
    }

    #[test]
    fn un_smtp_sans_adresse_est_refuse() {
        let mut s = smtp(None);
        s.hote = String::new();
        let o = Options {
            smtp: Some(s),
            ..options()
        };
        assert!(matches!(
            construire(Path::new("c"), Path::new("w"), &o, vec![]),
            Err(Erreur::Reglage(_))
        ));
    }

    #[test]
    fn les_domaines_qui_n_en_sont_pas_sont_refuses() {
        for domaine in [
            "",
            "vault",
            "https://vault.exemple.org",
            "vault.exemple.org:443",
            "vault.exemple.org/chemin",
            "vault exemple.org",
            "-vault.exemple.org",
            "vault-.exemple.org",
            "vault..exemple.org",
            ".exemple.org",
            "exemple.org.",
            "vault.exemple.org\nSIGNUPS_ALLOWED=true",
            "vault.exé.org",
        ] {
            let o = Options {
                domaine: domaine.to_owned(),
                ..options()
            };
            assert!(
                matches!(
                    construire(Path::new("c"), Path::new("w"), &o, vec![]),
                    Err(Erreur::Reglage(_))
                ),
                "{domaine:?} aurait dû être refusé"
            );
        }
    }

    #[test]
    fn des_domaines_ordinaires_passent() {
        for domaine in [
            "vault.exemple.duckdns.org",
            "a.b",
            "mon-coffre.example.com",
            "Vault.Exemple.ORG",
            "1.2.fr",
        ] {
            assert!(verifier_domaine(domaine).is_ok(), "{domaine}");
        }
    }

    #[test]
    fn un_port_nul_est_refuse() {
        let o = Options { port: 0, ..options() };
        assert!(matches!(
            construire(Path::new("c"), Path::new("w"), &o, vec![]),
            Err(Erreur::Reglage(_))
        ));
    }

    #[test]
    fn une_valeur_avec_nul_ou_saut_de_ligne_est_refusee_sans_citer_la_valeur() {
        let mut s = smtp(Some("moi"));
        s.mot_de_passe = Some("mdp\nSMTP_HOST=ailleurs".to_owned());
        let o = Options {
            smtp: Some(s),
            ..options()
        };
        let erreur = construire(Path::new("c"), Path::new("w"), &o, vec![])
            .err()
            .map(|e| e.to_string());
        let erreur = erreur.unwrap();
        assert!(erreur.contains("SMTP_PASSWORD"), "{erreur}");
        assert!(!erreur.contains("mdp"), "{erreur}");
    }
}
