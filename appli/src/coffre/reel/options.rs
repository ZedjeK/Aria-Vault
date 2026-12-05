//! Les options de Vaultwarden, tirées des réglages de l'appli (`reglages.json`, clé `appli`) et de ses secrets.
//!
//! Un secret qui ne se relit pas (enregistré par un autre compte Windows, fichier abîmé) ne bloque pas le
//! démarrage : démarrer Vaultwarden compte plus qu'une option. La fonction rend alors l'option absente **et le
//! dit** dans les avertissements, que le service écrit au journal ; l'utilisateur la ressaisit.

use aria_coeur::secrets::{Coffre, Protection};
use aria_coeur::{Dossier, Reglages};

use crate::moteur::environnement::{Options, Push, RegionPush, Smtp};
use crate::parametres::{Parametres, ParametresSmtp, SECRET_PUSH, SECRET_SMTP};

/// Le port local de Vaultwarden (`docs/PORTS.md`), sur `127.0.0.1` seulement.
pub const PORT_DU_MOTEUR: u16 = 8000;

/// Les adresses du relais de notifications de la région : rien pour les États-Unis (le défaut de Vaultwarden), celles
/// de l'Union européenne pour `eu`.
fn region_du_push(region: &str) -> Option<RegionPush> {
    (region == "eu").then(|| RegionPush {
        relais: "https://api.bitwarden.eu".to_owned(),
        identite: "https://identity.bitwarden.eu".to_owned(),
    })
}

/// Le port d'un serveur d'e-mails : celui qui est réglé, sinon celui de la sécurité choisie (comme la 0.8.x).
const fn port_smtp(smtp: &ParametresSmtp) -> u16 {
    if smtp.port != 0 {
        return smtp.port;
    }
    // `force_tls` : TLS dès la connexion ; `off` : sans chiffrement ; sinon STARTTLS.
    match smtp.securite.as_bytes() {
        b"force_tls" => 465,
        b"off" => 25,
        _ => 587,
    }
}

/// Les options du moteur et ce qu'il faut dire à l'utilisateur.
pub struct OptionsDuMoteur {
    pub options: Options,
    pub avertissements: Vec<String>,
}

/// Construit les options.
///
/// # Errors
/// Le domaine n'est pas réglé : sans lui, Vaultwarden ne sait pas à quelle adresse il répond.
pub fn options_du_moteur(dossier: &Dossier, protection: &impl Protection) -> Result<OptionsDuMoteur, String> {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    if parametres.domaine.trim().is_empty() {
        return Err("le domaine du coffre n'est pas réglé".to_owned());
    }
    let coffre = Coffre::du_dossier(dossier, protection);
    let mut avertissements = Vec::new();
    // Un secret absent ou illisible : l'option est laissée de côté, et dite.
    let mut secret = |nom: &str, libelle: &str| -> Option<String> {
        let lu = coffre.lire(nom).ok().flatten();
        if lu.is_none() {
            avertissements.push(format!(
                "{libelle} : à ressaisir ; l'option est désactivée en attendant"
            ));
        }
        lu
    };
    let push = parametres.push.as_ref().and_then(|p| {
        secret(SECRET_PUSH, "clé de la synchronisation des téléphones").map(|cle| Push {
            id: p.id.clone(),
            cle,
            region: region_du_push(&p.region),
        })
    });
    let smtp = parametres.smtp.as_ref().and_then(|s| {
        // Un serveur d'e-mails sans mot de passe est permis (réseau de confiance) : seul un mot de passe réglé et
        // illisible est un problème. Le réglage dit s'il y en a un par la présence du nom d'utilisateur.
        let mot_de_passe = if s.utilisateur.is_empty() {
            None
        } else {
            secret(SECRET_SMTP, "mot de passe du serveur d'e-mails")
        };
        if !s.utilisateur.is_empty() && mot_de_passe.is_none() {
            return None;
        }
        Some(Smtp {
            hote: s.hote.clone(),
            port: port_smtp(s),
            securite: s.securite.clone(),
            utilisateur: (!s.utilisateur.is_empty()).then(|| s.utilisateur.clone()),
            mot_de_passe,
            de: s.de.clone(),
        })
    });
    Ok(OptionsDuMoteur {
        options: Options {
            domaine: parametres.domaine.trim().to_owned(),
            port: PORT_DU_MOTEUR,
            inscriptions: parametres.inscriptions,
            invitations: parametres.invitations,
            push,
            smtp,
        },
        avertissements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parametres::{ParametresPush, ParametresSmtp};
    use std::io;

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

    /// Un dossier de données avec ces réglages et ces secrets.
    fn dossier_avec(parametres: &Parametres, secrets: &[(&str, &str)]) -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        let mut reglages = Reglages::default();
        reglages.regler_l_appli(parametres).unwrap();
        reglages.enregistrer(&dossier).unwrap();
        let coffre = Coffre::du_dossier(&dossier, &NORMALE);
        for (nom, valeur) in secrets {
            coffre.enregistrer(nom, valeur).unwrap();
        }
        (temp, dossier)
    }

    fn base() -> Parametres {
        Parametres {
            domaine: "vault.exemple.fr".to_owned(),
            ..Parametres::default()
        }
    }

    #[test]
    fn les_options_de_base_viennent_des_reglages() {
        let parametres = Parametres {
            inscriptions: true,
            invitations: true,
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres, &[]);
        let resultat = options_du_moteur(&dossier, &NORMALE).unwrap();
        let o = &resultat.options;
        assert_eq!(o.domaine, "vault.exemple.fr");
        assert_eq!(o.port, 8000);
        assert!(o.inscriptions && o.invitations);
        assert!(o.push.is_none() && o.smtp.is_none());
        assert!(resultat.avertissements.is_empty());
    }

    #[test]
    fn sans_domaine_le_moteur_ne_demarre_pas() {
        for domaine in ["", "   "] {
            let parametres = Parametres {
                domaine: domaine.to_owned(),
                ..Parametres::default()
            };
            let (_temp, dossier) = dossier_avec(&parametres, &[]);
            let erreur = options_du_moteur(&dossier, &NORMALE).err().expect("sans domaine");
            assert_eq!(erreur, "le domaine du coffre n'est pas réglé");
        }
        // Et sans aucun réglage enregistré.
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        assert!(options_du_moteur(&dossier, &NORMALE).is_err());
    }

    #[test]
    fn la_synchronisation_des_telephones_prend_sa_cle_dans_les_secrets_et_sa_region() {
        let parametres = |region: &str| Parametres {
            push: Some(ParametresPush {
                region: region.to_owned(),
                id: "id-installation".to_owned(),
            }),
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres("eu"), &[(SECRET_PUSH, "cle-d-installation")]);
        let push = options_du_moteur(&dossier, &NORMALE)
            .unwrap()
            .options
            .push
            .unwrap();
        assert_eq!(push.id, "id-installation");
        assert_eq!(push.cle, "cle-d-installation");
        let region = push.region.expect("l'Union européenne a ses adresses");
        assert_eq!(region.relais, "https://api.bitwarden.eu");
        assert_eq!(region.identite, "https://identity.bitwarden.eu");
        // Les États-Unis : les adresses par défaut de Vaultwarden, donc rien.
        let (_temp, dossier) = dossier_avec(&parametres("us"), &[(SECRET_PUSH, "cle-d-installation")]);
        assert!(
            options_du_moteur(&dossier, &NORMALE)
                .unwrap()
                .options
                .push
                .unwrap()
                .region
                .is_none()
        );
    }

    #[test]
    fn un_serveur_d_e_mails_complet_prend_son_mot_de_passe_dans_les_secrets() {
        let parametres = Parametres {
            smtp: Some(ParametresSmtp {
                hote: "smtp.exemple.org".to_owned(),
                port: 2525,
                securite: "starttls".to_owned(),
                utilisateur: "moi".to_owned(),
                de: "coffre@exemple.org".to_owned(),
            }),
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres, &[(SECRET_SMTP, "mdp-du-serveur")]);
        let smtp = options_du_moteur(&dossier, &NORMALE)
            .unwrap()
            .options
            .smtp
            .unwrap();
        assert_eq!(
            (smtp.hote.as_str(), smtp.port, smtp.securite.as_str()),
            ("smtp.exemple.org", 2525, "starttls")
        );
        assert_eq!(smtp.utilisateur.as_deref(), Some("moi"));
        assert_eq!(smtp.mot_de_passe.as_deref(), Some("mdp-du-serveur"));
        assert_eq!(smtp.de, "coffre@exemple.org");
    }

    #[test]
    fn le_port_par_defaut_suit_la_securite() {
        let avec = |securite: &str, port: u16| ParametresSmtp {
            hote: "h".to_owned(),
            port,
            securite: securite.to_owned(),
            utilisateur: String::new(),
            de: "d@e.fr".to_owned(),
        };
        assert_eq!(port_smtp(&avec("starttls", 0)), 587);
        assert_eq!(port_smtp(&avec("force_tls", 0)), 465);
        assert_eq!(port_smtp(&avec("off", 0)), 25);
        assert_eq!(port_smtp(&avec("inconnu", 0)), 587);
        assert_eq!(
            port_smtp(&avec("force_tls", 2465)),
            2465,
            "un port réglé l'emporte"
        );
    }

    #[test]
    fn un_serveur_d_e_mails_sans_utilisateur_n_a_pas_de_mot_de_passe() {
        let parametres = Parametres {
            smtp: Some(ParametresSmtp {
                hote: "relais.local".to_owned(),
                port: 0,
                securite: "off".to_owned(),
                utilisateur: String::new(),
                de: "coffre@exemple.org".to_owned(),
            }),
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres, &[]);
        let resultat = options_du_moteur(&dossier, &NORMALE).unwrap();
        let smtp = resultat.options.smtp.unwrap();
        assert!(smtp.utilisateur.is_none() && smtp.mot_de_passe.is_none());
        assert_eq!(smtp.port, 25);
        assert!(resultat.avertissements.is_empty(), "rien à ressaisir");
    }

    #[test]
    fn un_secret_illisible_laisse_l_option_de_cote_et_le_dit_sans_bloquer() {
        let parametres = Parametres {
            push: Some(ParametresPush {
                region: "us".to_owned(),
                id: "id".to_owned(),
            }),
            smtp: Some(ParametresSmtp {
                hote: "smtp.exemple.org".to_owned(),
                port: 587,
                securite: "starttls".to_owned(),
                utilisateur: "moi".to_owned(),
                de: "coffre@exemple.org".to_owned(),
            }),
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres, &[(SECRET_PUSH, "cle"), (SECRET_SMTP, "mdp")]);
        // Un autre compte Windows : aucun secret ne se relit.
        let resultat = options_du_moteur(&dossier, &Imitation { autre_compte: true }).unwrap();
        assert!(resultat.options.push.is_none(), "pas de push sans sa clé");
        assert!(
            resultat.options.smtp.is_none(),
            "pas d'e-mails sans leur mot de passe"
        );
        assert_eq!(resultat.avertissements.len(), 2);
        assert!(resultat.avertissements.iter().all(|a| a.contains("à ressaisir")));
        // Le reste est réglé : le coffre démarre quand même.
        assert_eq!(resultat.options.domaine, "vault.exemple.fr");
    }

    #[test]
    fn un_secret_qui_manque_est_dit_de_meme() {
        let parametres = Parametres {
            push: Some(ParametresPush {
                region: "eu".to_owned(),
                id: "id".to_owned(),
            }),
            ..base()
        };
        let (_temp, dossier) = dossier_avec(&parametres, &[]);
        let resultat = options_du_moteur(&dossier, &NORMALE).unwrap();
        assert!(resultat.options.push.is_none());
        assert_eq!(resultat.avertissements.len(), 1);
    }

    #[test]
    fn le_domaine_est_rogne() {
        let (_temp, dossier) = dossier_avec(
            &Parametres {
                domaine: "  vault.exemple.fr  ".to_owned(),
                ..Parametres::default()
            },
            &[],
        );
        assert_eq!(
            options_du_moteur(&dossier, &NORMALE).unwrap().options.domaine,
            "vault.exemple.fr"
        );
    }
}
