//! Les tests des réglages d'e-mails : un dossier jetable et une imitation de DPAPI, jamais le vrai dossier de données.
//! Le mot de passe ne doit atterrir ni dans les réglages, ni dans ce que l'interface reçoit, ni dans un message.

use std::fs;
use std::io;

use super::*;

struct Imitation;

impl Protection for Imitation {
    fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
        Ok(clair.iter().map(|o| o ^ 0x5a).collect())
    }
    fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
        Ok(chiffre.iter().map(|o| o ^ 0x5a).collect())
    }
}

const MOT_DE_PASSE: &str = "Zq8-mot-de-passe-0123456789";

fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path());
    dossier.preparer().unwrap();
    (temp, dossier)
}

/// Une saisie valide pour un serveur ordinaire, que chaque test modifie.
fn saisie() -> SaisieDuSmtp {
    SaisieDuSmtp {
        hote: "smtp.exemple.org".to_owned(),
        port: 0,
        securite: "starttls".to_owned(),
        utilisateur: "moi@exemple.org".to_owned(),
        mot_de_passe: MOT_DE_PASSE.to_owned(),
        de: "moi@exemple.org".to_owned(),
    }
}

fn parametres(dossier: &Dossier) -> Parametres {
    Reglages::charger(dossier).de_l_appli()
}

fn secret(dossier: &Dossier) -> Option<String> {
    Coffre::du_dossier(dossier, &Imitation).lire(SECRET_SMTP).unwrap()
}

fn cles(erreurs: &ErreursDeSaisie) -> Vec<&str> {
    erreurs.keys().map(String::as_str).collect()
}

/// Tout ce que le dossier contient, en texte : pour chercher ce qui ne doit s'y trouver nulle part.
fn tout_le_dossier(dossier: &Dossier) -> String {
    fn parcourir(chemin: &std::path::Path, sortie: &mut String) {
        let Ok(entrees) = fs::read_dir(chemin) else {
            return;
        };
        for entree in entrees.flatten() {
            let chemin = entree.path();
            if chemin.is_dir() {
                parcourir(&chemin, sortie);
            } else if let Ok(octets) = fs::read(&chemin) {
                sortie.push_str(&String::from_utf8_lossy(&octets));
            }
        }
    }
    let mut sortie = String::new();
    parcourir(dossier.racine(), &mut sortie);
    sortie
}

#[test]
fn un_nom_de_serveur_est_des_noms_de_minuscules_et_une_fin_de_lettres() {
    for bon in [
        "smtp.gmail.com",
        "mail.exemple.fr",
        "a.bc",
        "smtp-1.mon-site.exemple.org",
        "smtp.exemple.museum",
    ] {
        assert!(hote_plausible(bon), "accepté : {bon}");
    }
    for mauvais in [
        "",
        "localhost",
        "smtp",
        ".exemple.org",
        "smtp..exemple.org",
        "smtp.exemple.o",
        "smtp.exemple.o1",
        "-smtp.exemple.org",
        "smtp-.exemple.org",
        "SMTP.exemple.org",
        "smtp exemple.org",
        "smtp.exemple.org:587",
        "smtp.exemple.org.",
        "smtp_1.exemple.org",
        &format!("{}.exemple.org", "a".repeat(64)),
    ] {
        assert!(!hote_plausible(mauvais), "refusé : {mauvais}");
    }
}

#[test]
fn un_serveur_valide_est_range_son_mot_de_passe_chiffre_a_part() {
    let (_temp, dossier) = dossier_jetable();
    let rendu = ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    let smtp = rendu.smtp.as_ref().unwrap();
    assert_eq!(
        (
            smtp.hote.as_str(),
            smtp.port,
            smtp.securite.as_str(),
            smtp.utilisateur.as_str(),
            smtp.de.as_str()
        ),
        (
            "smtp.exemple.org",
            587,
            "starttls",
            "moi@exemple.org",
            "moi@exemple.org"
        )
    );
    assert_eq!(
        parametres(&dossier),
        rendu,
        "ce qui est rendu est ce qui est écrit"
    );
    assert_eq!(secret(&dossier).as_deref(), Some(MOT_DE_PASSE));
    // Le mot de passe n'est ni dans ce que l'interface reçoit, ni dans `reglages.json`, ni en clair sur le disque.
    assert!(!serde_json::to_string(&rendu).unwrap().contains(MOT_DE_PASSE));
    assert!(
        !fs::read_to_string(dossier.racine().join("reglages.json"))
            .unwrap()
            .contains(MOT_DE_PASSE)
    );
    assert!(!tout_le_dossier(&dossier).contains(MOT_DE_PASSE));
}

#[test]
fn le_port_vide_prend_celui_de_la_securite_choisie() {
    for (securite, port) in [("starttls", 587), ("force_tls", 465)] {
        let (_temp, dossier) = dossier_jetable();
        let rendu = ranger_le_smtp(
            &dossier,
            &Imitation,
            &SaisieDuSmtp {
                securite: securite.to_owned(),
                ..saisie()
            },
        )
        .unwrap();
        assert_eq!(rendu.smtp.unwrap().port, port, "{securite}");
    }
    let (_temp, dossier) = dossier_jetable();
    let sans_identifiant = SaisieDuSmtp {
        securite: "off".to_owned(),
        utilisateur: String::new(),
        mot_de_passe: String::new(),
        ..saisie()
    };
    assert_eq!(
        ranger_le_smtp(&dossier, &Imitation, &sans_identifiant)
            .unwrap()
            .smtp
            .unwrap()
            .port,
        25
    );
}

#[test]
fn un_port_donne_est_garde_et_borne() {
    let (_temp, dossier) = dossier_jetable();
    let rendu = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            port: 2525,
            ..saisie()
        },
    )
    .unwrap();
    assert_eq!(rendu.smtp.unwrap().port, 2525);
    for mauvais in [-1, 65_536, 1_000_000, i64::MAX] {
        let erreurs = ranger_le_smtp(
            &dossier,
            &Imitation,
            &SaisieDuSmtp {
                port: mauvais,
                ..saisie()
            },
        )
        .unwrap_err();
        assert_eq!(erreurs["port"], "port invalide", "{mauvais}");
    }
    assert_eq!(
        parametres(&dossier).smtp.unwrap().port,
        2525,
        "un refus ne change rien"
    );
}

#[test]
fn une_saisie_refusee_ne_range_rien_et_dit_quel_champ() {
    let (_temp, dossier) = dossier_jetable();
    let saisie = SaisieDuSmtp {
        hote: "pas un nom".to_owned(),
        securite: "ssl".to_owned(),
        de: "pas-une-adresse".to_owned(),
        mot_de_passe: String::new(),
        ..saisie()
    };
    let erreurs = ranger_le_smtp(&dossier, &Imitation, &saisie).unwrap_err();
    assert_eq!(cles(&erreurs), ["de", "hote", "motDePasse", "securite"]);
    assert_eq!(parametres(&dossier).smtp, None);
    assert_eq!(secret(&dossier), None);
    let message = erreurs.values().cloned().collect::<String>();
    assert!(
        !message.contains("pas un nom") && !message.contains("pas-une-adresse"),
        "{message}"
    );
}

#[test]
fn sans_chiffrement_un_identifiant_est_refuse() {
    let (_temp, dossier) = dossier_jetable();
    let erreurs = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            securite: "off".to_owned(),
            ..saisie()
        },
    )
    .unwrap_err();
    assert_eq!(cles(&erreurs), ["securite"]);
    assert!(erreurs["securite"].contains("en clair"));
    assert_eq!(secret(&dossier), None, "le mot de passe n'a pas été rangé");
}

#[test]
fn sans_identifiant_il_n_y_a_pas_de_mot_de_passe_meme_saisi() {
    let (_temp, dossier) = dossier_jetable();
    let relais_local = SaisieDuSmtp {
        utilisateur: "  ".to_owned(),
        securite: "off".to_owned(),
        ..saisie()
    };
    let rendu = ranger_le_smtp(&dossier, &Imitation, &relais_local).unwrap();
    assert_eq!(rendu.smtp.unwrap().utilisateur, "");
    assert_eq!(
        secret(&dossier),
        None,
        "un mot de passe sans identifiant ne se range pas"
    );
}

#[test]
fn un_mot_de_passe_vide_est_refuse_avec_un_identifiant_s_il_n_y_a_rien_a_garder() {
    let (_temp, dossier) = dossier_jetable();
    let erreurs = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            mot_de_passe: String::new(),
            ..saisie()
        },
    )
    .unwrap_err();
    assert_eq!(
        erreurs["motDePasse"],
        "le mot de passe est obligatoire avec un identifiant"
    );
}

#[test]
fn un_mot_de_passe_vide_garde_celui_qui_est_range_tant_que_le_serveur_et_l_identifiant_restent() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    let rendu = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            mot_de_passe: String::new(),
            securite: "force_tls".to_owned(),
            de: "autre@exemple.org".to_owned(),
            ..saisie()
        },
    )
    .unwrap();
    let smtp = rendu.smtp.unwrap();
    assert_eq!(
        (smtp.securite.as_str(), smtp.port, smtp.de.as_str()),
        ("force_tls", 465, "autre@exemple.org")
    );
    assert_eq!(
        secret(&dossier).as_deref(),
        Some(MOT_DE_PASSE),
        "le mot de passe n'a pas bougé"
    );
}

#[test]
fn changer_de_serveur_ou_d_identifiant_ne_garde_pas_l_ancien_mot_de_passe() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    for change in [
        SaisieDuSmtp {
            hote: "smtp.autre.org".to_owned(),
            mot_de_passe: String::new(),
            ..saisie()
        },
        SaisieDuSmtp {
            utilisateur: "autre@exemple.org".to_owned(),
            mot_de_passe: String::new(),
            ..saisie()
        },
    ] {
        let erreurs = ranger_le_smtp(&dossier, &Imitation, &change).unwrap_err();
        assert_eq!(cles(&erreurs), ["motDePasse"]);
    }
    assert_eq!(secret(&dossier).as_deref(), Some(MOT_DE_PASSE));
}

#[test]
fn un_mot_de_passe_range_qui_a_disparu_n_est_pas_garde() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    Coffre::du_dossier(&dossier, &Imitation)
        .supprimer(SECRET_SMTP)
        .unwrap();
    let erreurs = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            mot_de_passe: String::new(),
            ..saisie()
        },
    )
    .unwrap_err();
    assert_eq!(cles(&erreurs), ["motDePasse"]);
}

#[test]
fn un_nouveau_mot_de_passe_remplace_l_ancien() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            mot_de_passe: "un-tout-autre-mot-de-passe".to_owned(),
            ..saisie()
        },
    )
    .unwrap();
    assert_eq!(secret(&dossier).as_deref(), Some("un-tout-autre-mot-de-passe"));
}

#[test]
fn passer_a_un_envoi_sans_identifiant_efface_le_mot_de_passe() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    let relais_local = SaisieDuSmtp {
        utilisateur: String::new(),
        mot_de_passe: String::new(),
        ..saisie()
    };
    ranger_le_smtp(&dossier, &Imitation, &relais_local).unwrap();
    assert_eq!(secret(&dossier), None);
}

#[test]
fn chez_gmail_les_espaces_du_mot_de_passe_d_application_sont_retires() {
    let (_temp, dossier) = dossier_jetable();
    let gmail = SaisieDuSmtp {
        hote: "smtp.gmail.com".to_owned(),
        mot_de_passe: "abcd efgh\u{a0}ijkl mnop".to_owned(),
        ..saisie()
    };
    ranger_le_smtp(&dossier, &Imitation, &gmail).unwrap();
    assert_eq!(secret(&dossier).as_deref(), Some("abcdefghijklmnop"));
    // Ailleurs, un mot de passe est pris tel quel, espaces compris.
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            mot_de_passe: "a b c d e f g h".to_owned(),
            ..saisie()
        },
    )
    .unwrap();
    assert_eq!(secret(&dossier).as_deref(), Some("a b c d e f g h"));
}

#[test]
fn l_hote_et_les_adresses_sont_ranges_nettoyes() {
    let (_temp, dossier) = dossier_jetable();
    let rendu = ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            hote: "  SMTP.Exemple.ORG ".to_owned(),
            utilisateur: " moi@exemple.org ".to_owned(),
            de: " moi@exemple.org ".to_owned(),
            ..saisie()
        },
    )
    .unwrap();
    let smtp = rendu.smtp.unwrap();
    assert_eq!(
        (smtp.hote.as_str(), smtp.utilisateur.as_str(), smtp.de.as_str()),
        ("smtp.exemple.org", "moi@exemple.org", "moi@exemple.org")
    );
}

#[test]
fn le_smtp_ne_touche_pas_aux_autres_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let mut reglages = Reglages::charger(&dossier);
    let avant = Parametres {
        domaine: "vault.exemple.fr".to_owned(),
        invitations: true,
        ..Parametres::default()
    };
    reglages.regler_l_appli(&avant).unwrap();
    reglages.enregistrer(&dossier).unwrap();
    let apres = ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    assert_eq!(Parametres { smtp: None, ..apres }, avant);
}

#[test]
fn desactiver_les_e_mails_retire_le_reglage_et_efface_le_mot_de_passe() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    let rendu = retirer_le_smtp(&dossier, &Imitation).unwrap();
    assert_eq!(rendu.smtp, None);
    assert_eq!(parametres(&dossier).smtp, None);
    assert_eq!(secret(&dossier), None);
    assert_eq!(
        retirer_le_smtp(&dossier, &Imitation).unwrap().smtp,
        None,
        "désactiver ce qui ne l'est pas ne casse rien"
    );
}

#[test]
fn le_serveur_range_rassemble_les_reglages_et_le_secret() {
    let (_temp, dossier) = dossier_jetable();
    assert_eq!(
        serveur_range(&dossier, &Imitation).unwrap_err(),
        "enregistre d'abord le serveur d'e-mails"
    );
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    let serveur = serveur_range(&dossier, &Imitation).unwrap();
    assert_eq!(
        (serveur.hote.as_str(), serveur.port, serveur.securite),
        ("smtp.exemple.org", 587, Securite::Starttls)
    );
    assert_eq!(serveur.utilisateur.as_deref(), Some("moi@exemple.org"));
    assert_eq!(serveur.mot_de_passe.as_deref(), Some(MOT_DE_PASSE));
    assert_eq!(serveur.de, "moi@exemple.org");
}

#[test]
fn le_serveur_range_sans_identifiant_n_a_pas_de_mot_de_passe() {
    let (_temp, dossier) = dossier_jetable();
    let relais_local = SaisieDuSmtp {
        utilisateur: String::new(),
        mot_de_passe: String::new(),
        securite: "off".to_owned(),
        ..saisie()
    };
    ranger_le_smtp(&dossier, &Imitation, &relais_local).unwrap();
    let serveur = serveur_range(&dossier, &Imitation).unwrap();
    assert_eq!((serveur.utilisateur, serveur.mot_de_passe), (None, None));
    assert_eq!(serveur.port, 25);
}

#[test]
fn un_mot_de_passe_qui_ne_se_relit_pas_est_dit_sans_etre_devine() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_smtp(&dossier, &Imitation, &saisie()).unwrap();
    Coffre::du_dossier(&dossier, &Imitation)
        .supprimer(SECRET_SMTP)
        .unwrap();
    let message = serveur_range(&dossier, &Imitation).unwrap_err();
    assert!(message.contains("ne se relit pas"), "{message}");
    assert!(!message.contains(MOT_DE_PASSE));
}

#[test]
fn la_saisie_ne_montre_pas_son_mot_de_passe_quand_on_la_formate() {
    let formate = format!("{:?}", saisie());
    assert!(formate.contains("smtp.exemple.org"));
    assert!(!formate.contains(MOT_DE_PASSE));
}
