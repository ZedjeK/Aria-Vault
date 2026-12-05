//! Les tests des sauvegardes : des dossiers jetables, jamais le vrai dossier de données. Ce qui compte : la copie est
//! relue, une restauration ne supprime rien, une archive dangereuse n'écrit rien, un remplacement interrompu se répare.

use std::fs;
use std::io::Read as _;

use time::macros::datetime;

use super::*;

const PHRASE: &str = "phrase de passe des sauvegardes";
const QUAND: PrimitiveDateTime = datetime!(2026-10-12 21:30:00);

struct Monde {
    _temp: tempfile::TempDir,
    /// `<racine>\data`, le coffre.
    donnees: PathBuf,
    /// `<racine>\sauvegardes`, là où vont les sauvegardes.
    dest: PathBuf,
    racine: PathBuf,
}

/// Un coffre factice : ce qui se sauvegarde, et ce qui ne doit pas l'être.
fn monde() -> Monde {
    let temp = tempfile::tempdir().unwrap();
    let racine = temp.path().to_path_buf();
    let donnees = racine.join("data");
    for (nom, contenu) in [
        ("db.sqlite3", "la base du coffre"),
        ("db.sqlite3-wal", "le journal de la base"),
        ("db.sqlite3-shm", "la mémoire partagée"),
        ("config.json", "{\"reglage\":1}"),
        ("rsa_key.pem", "clé privée"),
        ("rsa_key.pub.pem", "clé publique"),
        ("attachments/aa/bb/pièce.bin", "une pièce jointe"),
        ("sends/xx/envoi.bin", "un send"),
        // Ce qui reste de côté.
        ("icon_cache/icone.png", "cache d'icônes"),
        ("tmp/fichier.tmp", "temporaire"),
        ("vaultwarden.log", "journal"),
    ] {
        let chemin = donnees.join(nom);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, contenu).unwrap();
    }
    Monde {
        dest: racine.join("sauvegardes"),
        donnees,
        racine,
        _temp: temp,
    }
}

fn noms_du_zip(chemin: &Path) -> Vec<String> {
    let mut zip = ZipArchive::new(File::open(chemin).unwrap()).unwrap();
    let mut noms: Vec<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    noms.sort();
    noms
}

/// Les noms des entrées d'un dossier, triés.
fn contenu(dossier: &Path) -> Vec<String> {
    let mut noms: Vec<String> = fs::read_dir(dossier)
        .map(|e| {
            e.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    noms.sort();
    noms
}

/// Un zip construit à la main, avec les entrées données (nom, contenu).
fn zip_a_la_main(chemin: &Path, entrees: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(chemin).unwrap());
    for (nom, texte) in entrees {
        zip.start_file(*nom, SimpleFileOptions::default()).unwrap();
        zip.write_all(texte.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

// ---------------------------------------------------------------------------------------------------------------
// Les noms et les dates
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn le_nom_porte_l_heure_locale_comme_celui_de_la_0_8() {
    assert_eq!(
        nom_de_la_sauvegarde(QUAND, false),
        "aria-vault-2026-10-12_213000.zip"
    );
    assert_eq!(
        nom_de_la_sauvegarde(QUAND, true),
        "aria-vault-2026-10-12_213000.zip.chiffre"
    );
    assert_eq!(
        nom_de_la_sauvegarde(datetime!(2027-01-02 03:04:05), false),
        "aria-vault-2027-01-02_030405.zip"
    );
    assert_eq!(date_iso(QUAND), "2026-10-12T21:30:00");
}

#[test]
fn la_date_se_relit_dans_le_nom_et_seulement_dans_un_vrai_nom() {
    assert_eq!(date_du_nom("aria-vault-2026-10-12_213000.zip"), Some(QUAND));
    assert_eq!(
        date_du_nom("aria-vault-2026-10-12_213000.zip.chiffre"),
        Some(QUAND)
    );
    for pas_une_sauvegarde in [
        "",
        "aria-vault-2026-10-12_213000",
        "aria-vault-2026-10-12_213000.zip.tmp",
        "aria-vault-2026-10-12_213000.tar",
        "autre-2026-10-12_213000.zip",
        "aria-vault-2026-13-12_213000.zip",
        "aria-vault-2026-02-30_213000.zip",
        "aria-vault-2026-10-12_253000.zip",
        "aria-vault-2026-10-12_216000.zip",
        "aria-vault-2026-10-12_213099.zip",
        "aria-vault-2026-10-12-213000.zip",
        "aria-vault-+026-10-12_213000.zip",
        "aria-vault-2026-10-12_2130.zip",
        "aria-vault-2026-10-12_2130000.zip",
        "aria-vault- 026-10-12_213000.zip",
        "../aria-vault-2026-10-12_213000.zip",
        "dossier/aria-vault-2026-10-12_213000.zip",
        "dossier\\aria-vault-2026-10-12_213000.zip",
        "aria-vault-2026-10-12_213000.zip.chiffre.zip",
    ] {
        assert_eq!(date_du_nom(pas_une_sauvegarde), None, "{pas_une_sauvegarde:?}");
    }
    assert!(est_chiffree("aria-vault-2026-10-12_213000.zip.chiffre"));
    assert!(!est_chiffree("aria-vault-2026-10-12_213000.zip"));
}

#[test]
fn un_nom_d_archive_n_est_sur_que_s_il_reste_dans_le_dossier() {
    for bon in [
        "db.sqlite3",
        "config.json",
        "rsa_key.pem",
        "attachments/aa/bb/fichier.bin",
        "sends/x/y",
        "attachments/dossier/",
        "pièce.bin",
    ] {
        assert!(chemin_sur(bon), "accepté : {bon}");
    }
    for mauvais in [
        "",
        "/etc/passwd",
        "../evil",
        "a/../../evil",
        "a/./b",
        "a//b",
        "..",
        ".",
        "a\\b",
        "..\\evil",
        "C:/evil",
        "c:evil",
        "a:b",
        "NUL",
        "nul.txt",
        "attachments/COM1",
        "attachments/lpt9.bin",
        "fichier ",
        "fichier.",
        "a/b ",
        "avec\0nul",
        "avec\ncontrole",
        "a<b",
        "a|b",
        "a?b",
        "a*b",
        "a\"b",
    ] {
        assert!(!chemin_sur(mauvais), "refusé : {mauvais:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Créer
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn une_sauvegarde_garde_l_essentiel_et_laisse_le_reste() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    assert_eq!(info.nom, "aria-vault-2026-10-12_213000.zip");
    assert_eq!(info.date, "2026-10-12T21:30:00");
    assert!(!info.chiffree);
    assert_eq!(info.chemin, m.dest.join(&info.nom));
    assert_eq!(info.taille, fs::metadata(&info.chemin).unwrap().len());
    assert_eq!(
        noms_du_zip(&info.chemin),
        [
            "aria-vault.json",
            "attachments/aa/bb/pièce.bin",
            "config.json",
            "db.sqlite3",
            "db.sqlite3-shm",
            "db.sqlite3-wal",
            "rsa_key.pem",
            "rsa_key.pub.pem",
            "sends/xx/envoi.bin"
        ]
    );
    assert_eq!(
        contenu(&m.dest),
        std::slice::from_ref(&info.nom),
        "aucun fichier temporaire ne reste"
    );
    verifier(&info.chemin, None, &m.racine).unwrap();
}

#[test]
fn le_manifeste_dit_le_format_la_date_et_le_nombre_de_fichiers() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    let mut zip = ZipArchive::new(File::open(&info.chemin).unwrap()).unwrap();
    let mut texte = String::new();
    zip.by_name("aria-vault.json")
        .unwrap()
        .read_to_string(&mut texte)
        .unwrap();
    let manifeste: serde_json::Value = serde_json::from_str(&texte).unwrap();
    assert_eq!(manifeste["format"], "aria-vault-sauvegarde");
    assert_eq!(manifeste["version"], 1);
    assert_eq!(manifeste["date"], "2026-10-12T21:30:00");
    assert_eq!(manifeste["fichiers"], 8);
}

#[test]
fn sans_coffre_rien_n_est_cree() {
    let m = monde();
    fs::remove_file(m.donnees.join("db.sqlite3")).unwrap();
    assert!(matches!(
        creer(&m.donnees, &m.dest, QUAND, None),
        Err(ErreurSauvegarde::PasDeCoffre)
    ));
    assert!(!m.dest.exists(), "le dossier des sauvegardes n'est même pas créé");
}

#[test]
fn une_phrase_trop_courte_refuse_avant_toute_ecriture() {
    let m = monde();
    let erreur = creer(&m.donnees, &m.dest, QUAND, Some("courte")).unwrap_err();
    assert!(
        matches!(erreur, ErreurSauvegarde::Chiffre(ErreurChiffre::PhraseTropCourte)),
        "{erreur}"
    );
    assert!(!m.dest.exists());
}

#[test]
fn une_sauvegarde_chiffree_ne_laisse_aucun_zip_en_clair_et_se_restaure_avec_sa_phrase() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, Some(PHRASE)).unwrap();
    assert_eq!(info.nom, "aria-vault-2026-10-12_213000.zip.chiffre");
    assert!(info.chiffree);
    assert_eq!(
        contenu(&m.dest),
        std::slice::from_ref(&info.nom),
        "rien d'autre que le fichier chiffré dans le dossier des sauvegardes"
    );
    assert!(
        !m.racine.join("sauvegarde-en-cours.zip").exists(),
        "le zip en clair est effacé"
    );
    let octets = fs::read(&info.chemin).unwrap();
    assert!(octets.starts_with(b"ARIABAK1"));
    assert!(
        !String::from_utf8_lossy(&octets).contains("la base du coffre"),
        "rien de lisible dans le fichier"
    );
    verifier(&info.chemin, Some(PHRASE), &m.racine).unwrap();
    assert!(!m.racine.join("restauration-en-cours.zip").exists());
}

#[test]
fn le_zip_en_clair_vit_a_cote_du_coffre_jamais_dans_les_sauvegardes_ni_dans_temp() {
    let m = monde();
    let clair = zip_en_clair_du_chiffrement(&m.donnees);
    assert_eq!(
        clair,
        m.racine.join("sauvegarde-en-cours.zip"),
        "dans le dossier de l'appli, à côté de data"
    );
    assert_ne!(
        clair.parent(),
        Some(m.dest.as_path()),
        "pas dans le dossier des sauvegardes"
    );
    assert!(!clair.starts_with(std::env::temp_dir()) || m.racine.starts_with(std::env::temp_dir()));
    // Et pendant toute la copie, il n'y a que le fichier final dans le dossier des sauvegardes (vérifié à la fin).
    let _ = creer(&m.donnees, &m.dest, QUAND, Some(PHRASE)).unwrap();
    assert_eq!(contenu(&m.dest).len(), 1);
}

#[test]
fn une_sauvegarde_chiffree_avec_une_mauvaise_phrase_ne_se_verifie_pas() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, Some(PHRASE)).unwrap();
    let erreur = verifier(&info.chemin, Some("une autre phrase de passe"), &m.racine).unwrap_err();
    assert!(
        matches!(erreur, ErreurSauvegarde::Chiffre(ErreurChiffre::Phrase)),
        "{erreur}"
    );
    let erreur = verifier(&info.chemin, None, &m.racine).unwrap_err();
    assert!(
        matches!(erreur, ErreurSauvegarde::Chiffre(ErreurChiffre::PhraseAbsente)),
        "{erreur}"
    );
    assert!(
        !m.racine.join("restauration-en-cours.zip").exists(),
        "pas de zip en clair laissé après un échec"
    );
}

#[test]
fn un_fichier_qui_n_est_pas_une_sauvegarde_chiffree_est_dit() {
    let m = monde();
    fs::create_dir_all(&m.dest).unwrap();
    let faux = m.dest.join("aria-vault-2026-10-12_213000.zip.chiffre");
    fs::write(
        &faux,
        "du texte qui n'a rien d'une sauvegarde, assez long pour avoir un en-tête",
    )
    .unwrap();
    let erreur = verifier(&faux, Some(PHRASE), &m.racine).unwrap_err();
    assert!(matches!(erreur, ErreurSauvegarde::PasChiffree), "{erreur}");
    assert_eq!(
        erreur.to_string(),
        "ce n'est pas une sauvegarde chiffrée d'Aria Vault"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Vérifier
// ---------------------------------------------------------------------------------------------------------------

/// Le début des données du premier fichier d'un zip : après l'en-tête local de 30 octets, son nom et son champ libre.
fn debut_des_donnees(zip: &[u8]) -> usize {
    let u16_a = |i: usize| usize::from(u16::from_le_bytes([zip[i], zip[i + 1]]));
    assert_eq!(&zip[..4], b"PK", "un en-tête local au début");
    30 + u16_a(26) + u16_a(28)
}

#[test]
fn une_archive_tronquee_ou_abimee_est_refusee() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    let octets = fs::read(&info.chemin).unwrap();
    let tronque = m.racine.join("tronque.zip");
    fs::write(&tronque, &octets[..octets.len() / 2]).unwrap();
    assert!(matches!(
        verifier(&tronque, None, &m.racine),
        Err(ErreurSauvegarde::Archive(_))
    ));
    // Les données d'un fichier changées : le CRC ou la décompression le dit.
    let debut = debut_des_donnees(&octets);
    let abime = m.racine.join("abime.zip");
    let mut change = octets.clone();
    change[debut] ^= 0xff;
    fs::write(&abime, &change).unwrap();
    assert!(
        verifier(&abime, None, &m.racine).is_err(),
        "données changées : acceptées"
    );
    // Un zip qui coupe au milieu de ses données.
    fs::write(&abime, &octets[..debut + 3]).unwrap();
    assert!(verifier(&abime, None, &m.racine).is_err());
    let vide = m.racine.join("vide.zip");
    fs::write(&vide, b"").unwrap();
    assert!(verifier(&vide, None, &m.racine).is_err());
}

#[test]
fn un_contenu_change_sans_toucher_a_la_structure_est_attrape_par_le_crc() {
    // En « stocké », le contenu est lisible dans le zip : on en change une lettre, rien d'autre.
    let m = monde();
    let chemin = m.racine.join("stocke.zip");
    let mut zip = ZipWriter::new(File::create(&chemin).unwrap());
    zip.start_file(
        "db.sqlite3",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(b"le contenu de la base du coffre").unwrap();
    zip.finish().unwrap();
    verifier(&chemin, None, &m.racine).unwrap();
    let mut octets = fs::read(&chemin).unwrap();
    let place = octets.windows(9).position(|w| w == b"la base d").unwrap();
    octets[place] = b'L';
    fs::write(&chemin, &octets).unwrap();
    let erreur = verifier(&chemin, None, &m.racine).unwrap_err();
    assert!(matches!(erreur, ErreurSauvegarde::Archive(_)), "{erreur}");
}

#[test]
fn une_archive_sans_base_n_est_pas_une_sauvegarde() {
    let m = monde();
    let chemin = m.racine.join("sans-base.zip");
    zip_a_la_main(&chemin, &[("config.json", "{}")]);
    assert!(matches!(
        verifier(&chemin, None, &m.racine),
        Err(ErreurSauvegarde::SansBase)
    ));
}

#[test]
fn une_archive_aux_chemins_dangereux_est_refusee_a_la_verification() {
    let m = monde();
    for nom in [
        "../evil",
        "a/../../evil",
        "/absolu",
        "C:/evil",
        "dossier\\evil",
        "NUL",
    ] {
        let chemin = m.racine.join("piege.zip");
        zip_a_la_main(&chemin, &[("db.sqlite3", "base"), (nom, "mauvais")]);
        let erreur = verifier(&chemin, None, &m.racine).unwrap_err();
        assert!(
            matches!(erreur, ErreurSauvegarde::CheminRefuse(_)),
            "{nom:?} : {erreur}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Lister, purger
// ---------------------------------------------------------------------------------------------------------------

fn poser(dest: &Path, noms: &[&str]) {
    fs::create_dir_all(dest).unwrap();
    for nom in noms {
        fs::write(dest.join(nom), "contenu").unwrap();
    }
}

#[test]
fn la_liste_va_de_la_plus_recente_a_la_plus_ancienne_et_ignore_le_reste() {
    let m = monde();
    poser(
        &m.dest,
        &[
            "aria-vault-2026-10-10_080000.zip",
            "aria-vault-2026-10-12_213000.zip.chiffre",
            "aria-vault-2026-10-11_120000.zip",
            "aria-vault-2026-10-12_213000.zip.tmp",
            "notes.txt",
            "aria-vault-2026-13-01_000000.zip",
            "reglages.ariavault",
        ],
    );
    fs::create_dir(m.dest.join("aria-vault-2026-10-13_000000.zip")).unwrap();
    let liste = lister(&m.dest).unwrap();
    assert_eq!(
        liste.iter().map(|i| i.nom.as_str()).collect::<Vec<_>>(),
        [
            "aria-vault-2026-10-12_213000.zip.chiffre",
            "aria-vault-2026-10-11_120000.zip",
            "aria-vault-2026-10-10_080000.zip"
        ],
        "un dossier ou un fichier mal nommé n'est pas une sauvegarde"
    );
    assert_eq!(
        liste.iter().map(|i| i.chiffree).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(liste[0].date, "2026-10-12T21:30:00");
    assert_eq!(liste[0].taille, 7);
}

#[test]
fn un_dossier_absent_n_a_pas_de_sauvegarde() {
    let m = monde();
    assert!(lister(&m.dest).unwrap().is_empty());
    assert!(purger(&m.dest, 10).unwrap().is_empty());
}

#[test]
fn la_rotation_ne_garde_que_les_plus_recentes_et_ne_touche_qu_aux_noms_d_aria() {
    let m = monde();
    let noms: Vec<String> = (1..=13)
        .map(|j| format!("aria-vault-2026-10-{j:02}_030000.zip"))
        .collect();
    poser(&m.dest, &noms.iter().map(String::as_str).collect::<Vec<_>>());
    poser(
        &m.dest,
        &[
            "important.docx",
            "aria-vault-notes.txt",
            "aria-vault-2026-10-01_030000.zip.tmp",
        ],
    );
    let supprimees = purger(&m.dest, GARDER).unwrap();
    assert_eq!(
        supprimees,
        [
            "aria-vault-2026-10-03_030000.zip",
            "aria-vault-2026-10-02_030000.zip",
            "aria-vault-2026-10-01_030000.zip"
        ]
    );
    let restants = contenu(&m.dest);
    assert_eq!(restants.iter().filter(|n| date_du_nom(n).is_some()).count(), 10);
    for intact in [
        "important.docx",
        "aria-vault-notes.txt",
        "aria-vault-2026-10-01_030000.zip.tmp",
    ] {
        assert!(
            restants.contains(&intact.to_owned()),
            "{intact} n'est pas à Aria : intact"
        );
    }
    assert!(
        restants.contains(&"aria-vault-2026-10-13_030000.zip".to_owned()),
        "la plus récente est gardée"
    );
    assert!(
        purger(&m.dest, GARDER).unwrap().is_empty(),
        "une seconde passe n'a plus rien à faire"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Restaurer
// ---------------------------------------------------------------------------------------------------------------

/// Le coffre change après la sauvegarde : de quoi voir que la restauration le remet comme il était.
fn changer_le_coffre(m: &Monde) {
    fs::write(m.donnees.join("db.sqlite3"), "la base APRÈS la sauvegarde").unwrap();
    fs::write(m.donnees.join("nouveau.bin"), "un fichier arrivé depuis").unwrap();
    fs::remove_file(m.donnees.join("config.json")).unwrap();
}

#[test]
fn restaurer_remet_le_coffre_et_met_l_ancien_de_cote_sans_rien_supprimer() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    changer_le_coffre(&m);
    let quand = datetime!(2026-10-13 08:00:00);
    let de_cote = restaurer(&info.chemin, &m.donnees, quand, None).unwrap().unwrap();
    assert_eq!(
        de_cote,
        m.racine.join("data.avant-restauration-2026-10-13_080000")
    );
    // Le coffre est celui de la sauvegarde.
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
    assert_eq!(
        fs::read_to_string(m.donnees.join("config.json")).unwrap(),
        "{\"reglage\":1}"
    );
    assert_eq!(
        fs::read_to_string(m.donnees.join("attachments/aa/bb/pièce.bin")).unwrap(),
        "une pièce jointe"
    );
    assert!(!m.donnees.join("nouveau.bin").exists());
    assert!(
        !m.donnees.join("aria-vault.json").exists(),
        "le manifeste n'est pas du coffre"
    );
    assert!(
        !m.donnees.join("icon_cache").exists(),
        "ce qui n'est pas sauvegardé n'est pas restauré"
    );
    // L'ancien coffre est intact, à côté.
    assert_eq!(
        fs::read_to_string(de_cote.join("db.sqlite3")).unwrap(),
        "la base APRÈS la sauvegarde"
    );
    assert_eq!(
        fs::read_to_string(de_cote.join("nouveau.bin")).unwrap(),
        "un fichier arrivé depuis"
    );
    assert!(
        !m.racine.join("data.restauration").exists(),
        "pas de dossier de travail laissé"
    );
}

#[test]
fn restaurer_une_sauvegarde_chiffree_demande_la_bonne_phrase() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, Some(PHRASE)).unwrap();
    changer_le_coffre(&m);
    let apres = fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap();
    let quand = datetime!(2026-10-13 08:00:00);
    // Une mauvaise phrase, ou pas de phrase : le coffre en place n'a pas bougé.
    for phrase in [Some("une autre phrase de passe"), None] {
        let erreur = restaurer(&info.chemin, &m.donnees, quand, phrase).unwrap_err();
        assert!(matches!(erreur, ErreurSauvegarde::Chiffre(_)), "{erreur}");
        assert_eq!(fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(), apres);
        assert!(!m.racine.join("restauration-en-cours.zip").exists());
        assert!(!m.racine.join("data.restauration").exists());
        assert_eq!(contenu(&m.racine), ["data", "sauvegardes"]);
    }
    restaurer(&info.chemin, &m.donnees, quand, Some(PHRASE)).unwrap();
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
    assert!(
        !m.racine.join("restauration-en-cours.zip").exists(),
        "le zip en clair est effacé"
    );
}

#[test]
fn une_archive_dangereuse_ne_touche_a_rien_et_n_ecrit_rien_dehors() {
    let m = monde();
    let piege = m.racine.join("piege.zip");
    zip_a_la_main(
        &piege,
        &[("db.sqlite3", "base du piège"), ("../evade.txt", "écrit dehors")],
    );
    let avant = fs::read(m.donnees.join("db.sqlite3")).unwrap();
    let erreur = restaurer(&piege, &m.donnees, QUAND, None).unwrap_err();
    assert!(matches!(erreur, ErreurSauvegarde::CheminRefuse(_)), "{erreur}");
    assert_eq!(fs::read(m.donnees.join("db.sqlite3")).unwrap(), avant);
    assert!(!m.racine.join("evade.txt").exists());
    assert!(!m.racine.parent().unwrap().join("evade.txt").exists());
    assert!(!m.racine.join("data.restauration").exists());
}

#[test]
fn une_archive_abimee_ne_remplace_pas_le_coffre() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    let mut octets = fs::read(&info.chemin).unwrap();
    let milieu = octets.len() / 2;
    octets[milieu] ^= 0xff;
    let abimee = m.dest.join("aria-vault-2026-10-13_000000.zip");
    fs::write(&abimee, octets).unwrap();
    changer_le_coffre(&m);
    let apres = fs::read(m.donnees.join("db.sqlite3")).unwrap();
    assert!(restaurer(&abimee, &m.donnees, QUAND, None).is_err());
    assert_eq!(fs::read(m.donnees.join("db.sqlite3")).unwrap(), apres);
    assert_eq!(contenu(&m.racine), ["data", "sauvegardes"]);
}

#[test]
fn restaurer_sans_coffre_en_place_le_cree_sans_rien_mettre_de_cote() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    fs::remove_dir_all(&m.donnees).unwrap();
    let de_cote = restaurer(&info.chemin, &m.donnees, QUAND, None).unwrap();
    assert_eq!(de_cote, None);
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
}

#[test]
fn un_reste_de_restauration_precedente_ne_gene_pas() {
    let m = monde();
    let info = creer(&m.donnees, &m.dest, QUAND, None).unwrap();
    let reste = m.racine.join("data.restauration");
    fs::create_dir_all(&reste).unwrap();
    fs::write(reste.join("vieux.bin"), "reste d'un plantage").unwrap();
    restaurer(&info.chemin, &m.donnees, datetime!(2026-10-13 08:00:00), None).unwrap();
    assert!(
        !m.donnees.join("vieux.bin").exists(),
        "le reste est effacé avant l'extraction"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Importer
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn importer_copie_l_essentiel_d_un_autre_dossier_et_met_le_coffre_de_cote() {
    let m = monde();
    let ancien = m.racine.join("ancien-vaultwarden");
    fs::create_dir_all(ancien.join("attachments")).unwrap();
    fs::write(ancien.join("db.sqlite3"), "base de l'ancien serveur").unwrap();
    fs::write(ancien.join("attachments/p.bin"), "pièce").unwrap();
    fs::write(ancien.join("rsa_key.pem"), "clé").unwrap();
    fs::write(ancien.join("vaultwarden.log"), "journal").unwrap();
    let de_cote = importer(&ancien, &m.donnees, datetime!(2026-10-13 08:00:00))
        .unwrap()
        .unwrap();
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "base de l'ancien serveur"
    );
    assert_eq!(
        fs::read_to_string(m.donnees.join("attachments/p.bin")).unwrap(),
        "pièce"
    );
    assert!(
        !m.donnees.join("vaultwarden.log").exists(),
        "seul l'essentiel est copié"
    );
    assert_eq!(
        fs::read_to_string(de_cote.join("db.sqlite3")).unwrap(),
        "la base du coffre",
        "le coffre précédent est à côté"
    );
    assert_eq!(
        fs::read_to_string(ancien.join("db.sqlite3")).unwrap(),
        "base de l'ancien serveur",
        "la source n'est pas touchée"
    );
    assert!(!m.racine.join("data.restauration").exists());
}

#[test]
fn importer_refuse_un_dossier_sans_coffre_et_le_coffre_lui_meme() {
    let m = monde();
    let vide = m.racine.join("vide");
    fs::create_dir_all(&vide).unwrap();
    assert!(matches!(
        importer(&vide, &m.donnees, QUAND),
        Err(ErreurSauvegarde::PasDeCoffre)
    ));
    assert!(matches!(
        importer(&m.donnees, &m.donnees, QUAND),
        Err(ErreurSauvegarde::DejaLeCoffre)
    ));
    // Même dossier écrit autrement : casse, barre finale.
    let autrement = PathBuf::from(format!("{}\\", m.donnees.to_string_lossy().to_uppercase()));
    assert!(matches!(
        importer(&autrement, &m.donnees, QUAND),
        Err(ErreurSauvegarde::DejaLeCoffre)
    ));
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Réparer
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn un_coffre_en_place_n_a_rien_a_reparer() {
    let m = monde();
    assert_eq!(reparer(&m.donnees).unwrap(), None);
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
}

#[test]
fn un_premier_lancement_sans_rien_n_a_rien_a_reparer() {
    let m = monde();
    fs::remove_dir_all(&m.donnees).unwrap();
    assert_eq!(reparer(&m.donnees).unwrap(), None);
    // Même avec un ancien coffre mis de côté mais aucun remplacement en cours : on n'y touche pas.
    let de_cote = m.racine.join("data.avant-restauration-2026-10-12_213000");
    fs::create_dir_all(&de_cote).unwrap();
    fs::write(de_cote.join("db.sqlite3"), "ancien").unwrap();
    assert_eq!(reparer(&m.donnees).unwrap(), None);
    assert!(!m.donnees.exists());
    assert!(de_cote.exists());
}

#[test]
fn une_coupure_apres_l_extraction_installe_le_nouveau_coffre() {
    let m = monde();
    let de_cote = m.racine.join("data.avant-restauration-2026-10-12_213000");
    fs::rename(&m.donnees, &de_cote).unwrap();
    let tmp = m.racine.join("data.restauration");
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("db.sqlite3"), "le coffre restauré").unwrap();
    let message = reparer(&m.donnees).unwrap().unwrap();
    assert_eq!(
        message,
        "Restauration interrompue lors du dernier lancement : terminée"
    );
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "le coffre restauré"
    );
    assert!(
        de_cote.exists(),
        "l'ancien coffre reste mis de côté : rien n'est supprimé"
    );
}

#[test]
fn une_coupure_en_pleine_extraction_remet_l_ancien_coffre() {
    let m = monde();
    let de_cote = m.racine.join("data.avant-restauration-2026-10-12_213000");
    fs::rename(&m.donnees, &de_cote).unwrap();
    // L'extraction n'était pas finie : pas de base dans le dossier de travail.
    let tmp = m.racine.join("data.restauration");
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("config.json"), "à moitié").unwrap();
    let message = reparer(&m.donnees).unwrap().unwrap();
    assert!(message.contains("coffre précédent remis en place"), "{message}");
    assert!(message.contains("data.avant-restauration-2026-10-12_213000"));
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "la base du coffre"
    );
    assert!(
        tmp.exists(),
        "rien n'est supprimé, pas même le travail à moitié fait"
    );
}

#[test]
fn plusieurs_anciens_coffres_le_plus_recent_reprend_sa_place() {
    let m = monde();
    for (date, contenu) in [
        ("2026-10-10_100000", "vieux"),
        ("2026-10-12_213000", "récent"),
        ("2026-10-11_090000", "milieu"),
    ] {
        let dossier = m.racine.join(format!("data.avant-restauration-{date}"));
        fs::create_dir_all(&dossier).unwrap();
        fs::write(dossier.join("db.sqlite3"), contenu).unwrap();
    }
    fs::remove_dir_all(&m.donnees).unwrap();
    fs::create_dir_all(m.racine.join("data.restauration")).unwrap();
    reparer(&m.donnees).unwrap().unwrap();
    assert_eq!(
        fs::read_to_string(m.donnees.join("db.sqlite3")).unwrap(),
        "récent"
    );
}
