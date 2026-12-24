use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};

use aria_coeur::secrets::{Coffre, Protection};
use aria_coeur::{Dossier, Reglages};

use super::*;
use crate::parametres::{Parametres, SECRET_PHRASE};

/// DPAPI remplacé par un ou exclusif : assez pour ranger et relire une phrase.
struct Imitation;

impl Protection for Imitation {
    fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
        Ok(clair.iter().map(|o| o ^ 0x5a).collect())
    }
    fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
        Ok(chiffre.iter().map(|o| o ^ 0x5a).collect())
    }
}

/// Un dossier de données avec un coffre dont la base contient `base`.
fn profil(base: &str) -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path().join("profil"));
    dossier.preparer().unwrap();
    let donnees = dossier_du_coffre(&dossier);
    fs::create_dir_all(donnees.join("attachments")).unwrap();
    fs::write(donnees.join("db.sqlite3"), base).unwrap();
    fs::write(donnees.join("attachments").join("piece"), "jointe").unwrap();
    (temp, dossier)
}

fn regler(dossier: &Dossier, parametres: &Parametres) {
    Reglages::modifier(dossier, |r| r.regler_l_appli(parametres).unwrap()).unwrap();
}

/// Lance avec cette version ; dit ce que le journal a reçu et si le lancement a eu lieu.
fn lancer(dossier: &Dossier, version: &str) -> (Result<(), String>, Vec<String>, bool) {
    let lance = Cell::new(false);
    let mut journal = Vec::new();
    let resultat = proteger_puis_lancer(
        dossier,
        &Imitation,
        version,
        &mut |ligne| journal.push(ligne.to_owned()),
        || {
            lance.set(true);
            Ok(())
        },
    );
    (resultat, journal, lance.get())
}

/// Les copies faites à côté du coffre.
fn copies_a_cote(dossier: &Dossier) -> Vec<PathBuf> {
    fs::read_dir(dossier.racine())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("data.avant-vaultwarden-"))
        })
        .collect()
}

fn lire(chemin: &Path) -> String {
    fs::read_to_string(chemin).unwrap()
}

#[test]
fn une_version_neuve_copie_le_coffre_avant_de_lancer() {
    let (_temp, dossier) = profil("ancienne base");
    let donnees = dossier_du_coffre(&dossier);
    let copie_au_lancement = Cell::new(false);
    proteger_puis_lancer(&dossier, &Imitation, "1.38.0", &mut |_| {}, || {
        // Vaultwarden transforme la base : la copie doit déjà exister.
        copie_au_lancement.set(copies_a_cote(&dossier).len() == 1);
        fs::write(donnees.join("db.sqlite3"), "base transformée").map_err(|e| e.to_string())
    })
    .unwrap();
    assert!(copie_au_lancement.get());
    let copie = copies_a_cote(&dossier).remove(0);
    assert!(copie.to_string_lossy().contains("data.avant-vaultwarden-1.38.0-"));
    assert_eq!(lire(&copie.join("db.sqlite3")), "ancienne base");
    assert_eq!(lire(&copie.join("attachments").join("piece")), "jointe");
    assert_eq!(lire(&donnees.join(MARQUE)), "1.38.0");
}

#[test]
fn la_meme_version_ne_copie_pas_une_seconde_fois() {
    let (_temp, dossier) = profil("base");
    lancer(&dossier, "1.38.0").0.unwrap();
    let (resultat, journal, lance) = lancer(&dossier, "1.38.0");
    assert!(resultat.is_ok() && lance);
    assert!(journal.is_empty(), "{journal:?}");
    assert_eq!(copies_a_cote(&dossier).len(), 1);
}

#[test]
fn un_lancement_rate_puis_retente_ne_recopie_pas() {
    let (_temp, dossier) = profil("base");
    let rate: Result<(), String> = proteger_puis_lancer(&dossier, &Imitation, "1.38.0", &mut |_| {}, || {
        Err("le moteur ne répond pas".to_owned())
    });
    assert!(rate.is_err());
    lancer(&dossier, "1.38.0").0.unwrap();
    assert_eq!(copies_a_cote(&dossier).len(), 1);
}

#[test]
fn sans_base_rien_n_est_copie_et_la_version_est_notee() {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path().join("profil"));
    dossier.preparer().unwrap();
    let (resultat, journal, lance) = lancer(&dossier, "1.38.0");
    assert!(resultat.is_ok() && lance);
    assert!(journal.is_empty(), "{journal:?}");
    assert!(copies_a_cote(&dossier).is_empty());
    assert_eq!(lire(&dossier_du_coffre(&dossier).join(MARQUE)), "1.38.0");
}

#[test]
fn avec_un_dossier_de_sauvegardes_la_copie_y_va() {
    let (temp, dossier) = profil("base");
    let sauvegardes = temp.path().join("sauvegardes");
    regler(
        &dossier,
        &Parametres {
            dossier_sauvegarde: sauvegardes.to_string_lossy().into_owned(),
            ..Parametres::default()
        },
    );
    lancer(&dossier, "1.38.0").0.unwrap();
    let liste = sauvegarde::lister(&sauvegardes).unwrap();
    assert_eq!(liste.len(), 1);
    assert!(!liste[0].chiffree);
    assert!(copies_a_cote(&dossier).is_empty());
    let parametres: Parametres = Reglages::charger(&dossier).de_l_appli();
    assert!(parametres.derniere_sauvegarde.is_some());
}

#[test]
fn des_sauvegardes_chiffrees_donnent_une_copie_chiffree() {
    let (temp, dossier) = profil("base");
    let sauvegardes = temp.path().join("sauvegardes");
    Coffre::du_dossier(&dossier, &Imitation)
        .enregistrer(SECRET_PHRASE, "une phrase assez longue pour chiffrer")
        .unwrap();
    regler(
        &dossier,
        &Parametres {
            dossier_sauvegarde: sauvegardes.to_string_lossy().into_owned(),
            sauvegardes_chiffrees: true,
            ..Parametres::default()
        },
    );
    lancer(&dossier, "1.38.0").0.unwrap();
    let liste = sauvegarde::lister(&sauvegardes).unwrap();
    assert!(liste.len() == 1 && liste[0].chiffree);
}

#[test]
fn chiffrement_sans_phrase_rien_en_clair_dans_le_dossier_choisi() {
    let (temp, dossier) = profil("base");
    let sauvegardes = temp.path().join("sauvegardes");
    regler(
        &dossier,
        &Parametres {
            dossier_sauvegarde: sauvegardes.to_string_lossy().into_owned(),
            sauvegardes_chiffrees: true,
            ..Parametres::default()
        },
    );
    lancer(&dossier, "1.38.0").0.unwrap();
    assert!(sauvegarde::lister(&sauvegardes).unwrap().is_empty());
    assert_eq!(copies_a_cote(&dossier).len(), 1);
}

#[test]
fn un_dossier_de_sauvegardes_injoignable_donne_une_copie_a_cote() {
    let (temp, dossier) = profil("base");
    let fichier = temp.path().join("un-fichier");
    fs::write(&fichier, "pas un dossier").unwrap();
    regler(
        &dossier,
        &Parametres {
            dossier_sauvegarde: fichier.join("dessous").to_string_lossy().into_owned(),
            ..Parametres::default()
        },
    );
    let (resultat, _, lance) = lancer(&dossier, "1.38.0");
    assert!(resultat.is_ok() && lance);
    assert_eq!(copies_a_cote(&dossier).len(), 1);
}

#[test]
fn un_coffre_repris_d_une_copie_ne_garde_pas_la_marque() {
    // Sinon, revenir à une copie puis remonter de version ne recopierait rien.
    let (_temp, dossier) = profil("base");
    let donnees = dossier_du_coffre(&dossier);
    lancer(&dossier, "1.38.0").0.unwrap();
    let copie = copies_a_cote(&dossier).remove(0);
    sauvegarde::importer(&copie, &donnees, time::macros::datetime!(2026-12-23 12:00)).unwrap();
    assert!(!donnees.join(MARQUE).exists());
}

#[test]
fn une_marque_etrangere_ou_illisible_fait_recopier() {
    let (_temp, dossier) = profil("base");
    let marque = dossier_du_coffre(&dossier).join(MARQUE);
    fs::write(&marque, [0xff, 0xfe, 0x00]).unwrap();
    lancer(&dossier, "1.38.0").0.unwrap();
    assert_eq!(copies_a_cote(&dossier).len(), 1);
    assert_eq!(lire(&marque), "1.38.0");

    // Un dossier à la place de la marque : elle ne se lit ni ne s'écrit, la copie se fait et le coffre démarre.
    let (_temp, dossier) = profil("base");
    fs::create_dir_all(dossier_du_coffre(&dossier).join(MARQUE)).unwrap();
    let (resultat, journal, lance) = lancer(&dossier, "1.38.0");
    assert!(resultat.is_ok() && lance);
    assert_eq!(copies_a_cote(&dossier).len(), 1);
    assert!(
        journal.iter().any(|l| l.contains("n'a pas pu être notée")),
        "{journal:?}"
    );
}

#[cfg(windows)]
#[test]
fn sans_copie_possible_vaultwarden_n_est_pas_lance() {
    use std::os::windows::fs::OpenOptionsExt;

    let (_temp, dossier) = profil("base");
    let donnees = dossier_du_coffre(&dossier);
    // Une base tenue sans partage : ni le zip ni la copie ne peuvent la lire.
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(donnees.join("db.sqlite3"))
        .unwrap();
    let (resultat, _, lance) = lancer(&dossier, "1.38.0");
    drop(verrou);
    assert!(!lance, "la base ne doit pas migrer sans copie");
    let message = resultat.unwrap_err();
    assert!(message.contains("n'est pas démarré"), "{message}");
    assert!(!donnees.join(MARQUE).exists(), "la copie reste à faire");
    assert!(copies_a_cote(&dossier).is_empty());
}

#[test]
fn le_demarrage_est_long_tant_que_la_base_n_est_pas_passee_a_cette_version() {
    let (_temp, dossier) = profil("base");
    assert!(change_de_moteur(&dossier, "1.38.0"), "jamais confié");
    lancer(&dossier, "1.38.0").0.unwrap();
    assert!(!change_de_moteur(&dossier, "1.38.0"), "démarrage ordinaire");
    assert!(change_de_moteur(&dossier, "1.39.0"), "version suivante");
}

#[test]
fn un_coffre_neuf_n_a_pas_de_base_a_transformer() {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path().join("profil"));
    dossier.preparer().unwrap();
    assert!(!change_de_moteur(&dossier, "1.38.0"));
}
