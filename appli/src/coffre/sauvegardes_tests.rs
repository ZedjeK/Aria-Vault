//! Les tests de ce qui entoure les sauvegardes : le dossier choisi, la phrase, le chiffrement, ce que la page voit,
//! quand la sauvegarde quotidienne est due. Des dossiers jetables et une imitation de DPAPI.

use std::fs;
use std::io;

use time::macros::datetime;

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

const PHRASE: &str = "phrase de passe des sauvegardes";

fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path());
    dossier.preparer().unwrap();
    (temp, dossier)
}

fn parametres(dossier: &Dossier) -> Parametres {
    Reglages::charger(dossier).de_l_appli()
}

fn sans_environnement(_: &str) -> Option<String> {
    None
}

// ---------------------------------------------------------------------------------------------------------------
// Le dossier
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn un_dossier_complet_est_cree_et_range() {
    let (temp, dossier) = dossier_jetable();
    let choisi = temp.path().join("ailleurs").join("sauvegardes");
    let rendu = ranger_le_dossier(&dossier, choisi.to_str().unwrap()).unwrap();
    assert!(choisi.is_dir(), "le dossier est créé");
    assert_eq!(rendu.dossier_sauvegarde, choisi.to_string_lossy());
    assert_eq!(parametres(&dossier), rendu, "écrit, pas seulement rendu");
}

#[test]
fn des_guillemets_et_des_espaces_autour_du_chemin_sont_retires() {
    let (temp, dossier) = dossier_jetable();
    let choisi = temp.path().join("copie de sauvegarde");
    let colle = format!("  \"{}\"  ", choisi.display());
    let rendu = ranger_le_dossier(&dossier, &colle).unwrap();
    assert_eq!(rendu.dossier_sauvegarde, choisi.to_string_lossy());
}

#[test]
fn un_dossier_vide_ou_relatif_est_refuse_et_rien_n_est_ecrit() {
    let (_temp, dossier) = dossier_jetable();
    for mauvais in ["", "   ", "\"\"", "sauvegardes", "..\\sauvegardes", ".\\x"] {
        let erreurs = ranger_le_dossier(&dossier, mauvais).unwrap_err();
        assert!(erreurs.contains_key("general"), "{mauvais:?}");
    }
    assert_eq!(parametres(&dossier).dossier_sauvegarde, "");
}

#[test]
fn le_dossier_du_coffre_et_ses_enfants_sont_refuses() {
    let (_temp, dossier) = dossier_jetable();
    let coffre = dossier_du_coffre(&dossier);
    for mauvais in [
        coffre.clone(),
        coffre.join("sauvegardes"),
        PathBuf::from(coffre.to_string_lossy().to_uppercase()),
        PathBuf::from(format!("{}\\", coffre.display())),
    ] {
        let erreurs = ranger_le_dossier(&dossier, mauvais.to_str().unwrap()).unwrap_err();
        assert!(
            erreurs["general"].contains("dans celui du coffre"),
            "{} : {erreurs:?}",
            mauvais.display()
        );
    }
    assert!(
        !coffre.join("sauvegardes").exists(),
        "rien n'a été créé dans le coffre"
    );
    // Un dossier voisin dont le nom commence pareil n'est pas dans le coffre.
    let voisin = dossier.racine().join("data-sauvegardes");
    ranger_le_dossier(&dossier, voisin.to_str().unwrap()).unwrap();
}

#[test]
fn un_dossier_qui_ne_se_cree_pas_est_dit() {
    let (temp, dossier) = dossier_jetable();
    let fichier = temp.path().join("un-fichier");
    fs::write(&fichier, "x").unwrap();
    // Un dossier à créer dans un fichier : impossible.
    let erreurs = ranger_le_dossier(&dossier, fichier.join("dedans").to_str().unwrap()).unwrap_err();
    assert!(
        erreurs["general"].contains("ne peut pas être créé"),
        "{erreurs:?}"
    );
    assert_eq!(parametres(&dossier).dossier_sauvegarde, "");
}

// ---------------------------------------------------------------------------------------------------------------
// Le chiffrement
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn le_chiffrement_range_la_phrase_chiffree_a_part_et_jamais_dans_les_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let rendu = ranger_le_chiffrement(&dossier, &Imitation, true, PHRASE).unwrap();
    assert!(rendu.sauvegardes_chiffrees);
    assert_eq!(phrase_rangee(&dossier, &Imitation).as_deref(), Some(PHRASE));
    assert!(!serde_json::to_string(&rendu).unwrap().contains(PHRASE));
    assert!(
        !fs::read_to_string(dossier.racine().join("reglages.json"))
            .unwrap()
            .contains(PHRASE)
    );
}

#[test]
fn une_phrase_trop_courte_ne_change_rien() {
    let (_temp, dossier) = dossier_jetable();
    let erreurs = ranger_le_chiffrement(&dossier, &Imitation, true, "courte").unwrap_err();
    assert_eq!(
        erreurs["general"],
        "la phrase de passe doit faire au moins 8 caractères"
    );
    assert!(!parametres(&dossier).sauvegardes_chiffrees);
    assert_eq!(phrase_rangee(&dossier, &Imitation), None);
}

#[test]
fn desactiver_le_chiffrement_efface_la_phrase() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_chiffrement(&dossier, &Imitation, true, PHRASE).unwrap();
    let rendu = ranger_le_chiffrement(&dossier, &Imitation, false, "").unwrap();
    assert!(!rendu.sauvegardes_chiffrees);
    assert_eq!(phrase_rangee(&dossier, &Imitation), None);
    // Désactiver ce qui ne l'est pas ne casse rien.
    assert!(
        !ranger_le_chiffrement(&dossier, &Imitation, false, "")
            .unwrap()
            .sauvegardes_chiffrees
    );
}

#[test]
fn le_chiffrement_ne_touche_pas_aux_autres_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let mut reglages = Reglages::charger(&dossier);
    let avant = Parametres {
        domaine: "vault.exemple.fr".to_owned(),
        dossier_sauvegarde: "D:\\sauvegardes".to_owned(),
        invitations: true,
        ..Parametres::default()
    };
    reglages.regler_l_appli(&avant).unwrap();
    reglages.enregistrer(&dossier).unwrap();
    let apres = ranger_le_chiffrement(&dossier, &Imitation, true, PHRASE).unwrap();
    assert_eq!(
        Parametres {
            sauvegardes_chiffrees: false,
            ..apres
        },
        avant
    );
}

#[test]
fn une_phrase_vide_n_est_pas_une_phrase_rangee() {
    let (_temp, dossier) = dossier_jetable();
    Coffre::du_dossier(&dossier, &Imitation)
        .enregistrer(SECRET_PHRASE, "")
        .unwrap();
    assert_eq!(phrase_rangee(&dossier, &Imitation), None);
}

// ---------------------------------------------------------------------------------------------------------------
// Ce que la page voit
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn sans_dossier_choisi_la_page_est_vide_mais_dit_les_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let v = vue(&dossier, sans_environnement);
    assert_eq!(v.dossier, "");
    assert!(v.liste.is_empty() && v.erreur.is_none() && !v.meme_disque);
    assert!(v.auto, "active d'office, comme la 0.8.x");
    assert!(!v.chiffrees);
    assert_eq!(v.garder, 10);
    assert_eq!(v.derniere, None);
}

#[test]
fn la_page_liste_les_sauvegardes_du_dossier_choisi() {
    let (temp, dossier) = dossier_jetable();
    let choisi = temp.path().join("sauvegardes");
    fs::create_dir_all(&choisi).unwrap();
    fs::write(choisi.join("aria-vault-2026-10-10_030000.zip"), "ancienne").unwrap();
    fs::write(choisi.join("aria-vault-2026-10-12_030000.zip.chiffre"), "récente").unwrap();
    fs::write(choisi.join("autre.txt"), "pas à Aria").unwrap();
    ranger_le_dossier(&dossier, choisi.to_str().unwrap()).unwrap();
    let v = vue(&dossier, sans_environnement);
    assert_eq!(
        v.liste.iter().map(|i| i.nom.as_str()).collect::<Vec<_>>(),
        [
            "aria-vault-2026-10-12_030000.zip.chiffre",
            "aria-vault-2026-10-10_030000.zip"
        ]
    );
    assert!(v.liste[0].chiffree && !v.liste[1].chiffree);
    // Le chemin d'une sauvegarde n'est pas renvoyé à l'interface : elle ne connaît que son nom.
    assert!(!serde_json::to_string(&v).unwrap().contains("chemin"));
}

#[test]
fn le_meme_disque_est_signale_sauf_sur_onedrive() {
    let (temp, dossier) = dossier_jetable();
    let choisi = temp.path().join("sauvegardes");
    ranger_le_dossier(&dossier, choisi.to_str().unwrap()).unwrap();
    assert!(
        vue(&dossier, sans_environnement).meme_disque,
        "même lecteur que le coffre : une panne emporte les deux"
    );
    let onedrive = temp.path().to_string_lossy().into_owned();
    let v = vue(&dossier, |nom| (nom == "OneDrive").then(|| onedrive.clone()));
    assert!(!v.meme_disque, "OneDrive en garde une copie ailleurs");
}

#[test]
fn un_lecteur_se_compare_sans_tenir_compte_de_la_casse() {
    assert!(meme_disque(Path::new("C:\\a"), Path::new("c:\\b\\c")));
    assert!(!meme_disque(Path::new("C:\\a"), Path::new("D:\\a")));
    assert!(!meme_disque(Path::new("relatif"), Path::new("C:\\a")));
    assert!(!meme_disque(
        Path::new("\\\\serveur\\partage\\a"),
        Path::new("C:\\a")
    ));
    assert!(meme_disque(
        Path::new("\\\\serveur\\partage\\a"),
        Path::new("\\\\SERVEUR\\partage\\b")
    ));
}

#[test]
fn onedrive_se_reconnait_par_ses_variables_et_par_dossiers_entiers() {
    let env = |nom: &str| match nom {
        "OneDrive" => Some("C:\\Users\\moi\\OneDrive".to_owned()),
        "OneDriveCommercial" => Some("C:\\Users\\moi\\OneDrive - Société".to_owned()),
        _ => None,
    };
    assert!(sur_onedrive(
        Path::new("C:\\Users\\moi\\OneDrive\\Sauvegardes"),
        env
    ));
    assert!(sur_onedrive(Path::new("c:\\users\\MOI\\onedrive"), env));
    assert!(sur_onedrive(Path::new("C:\\Users\\moi\\OneDrive\\"), env));
    assert!(sur_onedrive(
        Path::new("C:\\Users\\moi\\OneDrive - Société\\Aria"),
        env
    ));
    assert!(
        !sur_onedrive(Path::new("C:\\Users\\moi\\OneDrive2\\Sauvegardes"), env),
        "un dossier voisin n'est pas dedans"
    );
    assert!(!sur_onedrive(Path::new("D:\\Sauvegardes"), env));
    assert!(!sur_onedrive(Path::new("C:\\Users\\moi\\OneDrive\\x"), |_| None));
    assert!(
        !sur_onedrive(Path::new("C:\\x"), |_| Some("  ".to_owned())),
        "une variable vide ne veut rien dire"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// La sauvegarde quotidienne
// ---------------------------------------------------------------------------------------------------------------

fn prete() -> Parametres {
    Parametres {
        domaine: "vault.exemple.fr".to_owned(),
        dossier_sauvegarde: "D:\\sauvegardes".to_owned(),
        ..Parametres::default()
    }
}

const MAINTENANT: OffsetDateTime = datetime!(2026-10-12 21:30:00 UTC);

#[test]
fn la_premiere_sauvegarde_est_due_des_que_tout_est_pret() {
    assert!(est_due(&prete(), MAINTENANT, true));
}

#[test]
fn elle_n_est_due_qu_apres_vingt_quatre_heures() {
    let mut p = prete();
    p.derniere_sauvegarde = Some("2026-10-11T21:30:01Z".to_owned());
    assert!(!est_due(&p, MAINTENANT, true), "23 h 59 min 59 s");
    p.derniere_sauvegarde = Some("2026-10-11T21:30:00Z".to_owned());
    assert!(est_due(&p, MAINTENANT, true), "exactement 24 h");
    p.derniere_sauvegarde = Some("2026-10-12T21:00:00Z".to_owned());
    assert!(!est_due(&p, MAINTENANT, true));
    // Un fuseau différent ne change pas la durée écoulée.
    p.derniere_sauvegarde = Some("2026-10-12T00:00:00+02:00".to_owned());
    assert!(!est_due(&p, MAINTENANT, true), "21 h 30 min plus tôt, en UTC");
    p.derniere_sauvegarde = Some("2026-10-11T00:00:00+02:00".to_owned());
    assert!(est_due(&p, MAINTENANT, true));
}

#[test]
fn une_date_illisible_ou_dans_le_futur_se_traite_sans_planter() {
    let mut p = prete();
    p.derniere_sauvegarde = Some("hier soir".to_owned());
    assert!(
        est_due(&p, MAINTENANT, true),
        "illisible : comme si elle n'avait jamais eu lieu"
    );
    p.derniere_sauvegarde = Some("2030-01-01T00:00:00Z".to_owned());
    assert!(
        !est_due(&p, MAINTENANT, true),
        "dans le futur : pas de rafale de sauvegardes"
    );
}

#[test]
fn rien_n_est_du_sans_dossier_sans_domaine_sans_coffre_ou_si_elle_est_coupee() {
    let mut p = prete();
    p.sauvegarde_auto = false;
    assert!(!est_due(&p, MAINTENANT, true), "décochée");
    let mut p = prete();
    p.dossier_sauvegarde = String::new();
    assert!(!est_due(&p, MAINTENANT, true), "pas de dossier");
    let mut p = prete();
    p.domaine = "  ".to_owned();
    assert!(!est_due(&p, MAINTENANT, true), "le coffre n'est pas configuré");
    assert!(!est_due(&prete(), MAINTENANT, false), "pas encore de coffre");
}

// ---------------------------------------------------------------------------------------------------------------
// Les tailles, les issues
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn les_tailles_se_lisent_en_francais() {
    assert_eq!(taille_lisible(0), "0,0 Ko");
    assert_eq!(taille_lisible(812 * 1024), "812,0 Ko");
    assert_eq!(taille_lisible(1024 * 1024), "1,0 Mo");
    assert_eq!(taille_lisible(48 * 1024 * 1024 + 300_000), "48,3 Mo");
    assert_eq!(taille_lisible(3 * 1024 * 1024 * 1024), "3,0 Go");
}

#[test]
fn les_issues_d_une_restauration_se_serialisent_comme_l_interface_les_lit() {
    let faite = serde_json::to_value(IssueDeLaRestauration::Faite {
        ancien: Some("D:\\data.avant".to_owned()),
    })
    .unwrap();
    assert_eq!(
        faite,
        serde_json::json!({ "quoi": "faite", "ancien": "D:\\data.avant" })
    );
    let sans = serde_json::to_value(IssueDeLaRestauration::Faite { ancien: None }).unwrap();
    assert_eq!(sans, serde_json::json!({ "quoi": "faite", "ancien": null }));
    let phrase = serde_json::to_value(IssueDeLaRestauration::PhraseDemandee { message: None }).unwrap();
    assert_eq!(
        phrase,
        serde_json::json!({ "quoi": "phraseDemandee", "message": null })
    );
}

#[test]
fn ce_qui_attend_l_utilisateur_se_dit_en_une_phrase() {
    let ancienne = phrase_de_l_attente(&Attente::AncienneVersion {
        version: "0.8.1".to_owned(),
    });
    assert!(ancienne.contains("0.8.1") && ancienne.contains("tient le coffre"));
    assert!(phrase_de_l_attente(&Attente::Reprise).contains("0.8.x"));
}
