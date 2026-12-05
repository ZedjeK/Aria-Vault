//! Les tests des services du coffre : un dossier jetable et une imitation de DPAPI, jamais le vrai dossier de données.
//! La clé du push ne doit atterrir ni dans les réglages, ni dans ce que l'interface reçoit, ni dans un message.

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

const UUID: &str = "0123abcd-4567-89ab-cdef-0123456789ab";
const CLE: &str = "Zx9-cle-d-installation-0123456789";

fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path());
    dossier.preparer().unwrap();
    (temp, dossier)
}

fn saisie(region: &str, id: &str, cle: &str) -> SaisieDuPush {
    SaisieDuPush {
        region: region.to_owned(),
        id: id.to_owned(),
        cle: cle.to_owned(),
    }
}

fn parametres(dossier: &Dossier) -> Parametres {
    Reglages::charger(dossier).de_l_appli()
}

fn cle_rangee(dossier: &Dossier) -> Option<String> {
    Coffre::du_dossier(dossier, &Imitation).lire(SECRET_PUSH).unwrap()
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
fn un_identifiant_d_installation_est_un_uuid_en_minuscules() {
    assert!(identifiant_plausible(UUID));
    for refuse in [
        "",
        "0123abcd-4567-89ab-cdef-0123456789a",
        "0123abcd-4567-89ab-cdef-0123456789abc",
        "0123ABCD-4567-89ab-cdef-0123456789ab",
        "0123abcd_4567_89ab_cdef_0123456789ab",
        "0123abcd-4567-89ab-cdef-0123456789ag",
        "0123abcd-4567-89ab-cdef-0123456789a-",
        "0123abcd4567-89ab-cdef-0123456789ab-",
    ] {
        assert!(!identifiant_plausible(refuse), "refusé : {refuse:?}");
    }
}

#[test]
fn une_cle_d_installation_est_imprimable_sans_espace_et_de_bonne_taille() {
    assert!(cle_plausible(CLE));
    assert!(cle_plausible(&"a".repeat(8)));
    assert!(cle_plausible(&"a".repeat(200)));
    assert!(!cle_plausible(&"a".repeat(7)));
    assert!(!cle_plausible(&"a".repeat(201)));
    assert!(!cle_plausible("avec un espace dedans"));
    assert!(!cle_plausible("avec-un-accent-é-dedans"));
    assert!(!cle_plausible("avec\ttabulation"));
}

#[test]
fn le_push_est_range_la_cle_chiffree_a_part_et_jamais_dans_les_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let rendu = ranger_le_push(&dossier, &Imitation, &saisie("eu", UUID, CLE)).unwrap();
    let push = rendu.push.as_ref().unwrap();
    assert_eq!((push.region.as_str(), push.id.as_str()), ("eu", UUID));
    assert_eq!(
        parametres(&dossier),
        rendu,
        "ce qui est rendu est ce qui est écrit"
    );
    assert_eq!(cle_rangee(&dossier).as_deref(), Some(CLE));
    // La clé n'est ni dans ce que l'interface reçoit, ni dans `reglages.json`, ni en clair dans le dossier.
    assert!(!serde_json::to_string(&rendu).unwrap().contains(CLE));
    assert!(
        !fs::read_to_string(dossier.racine().join("reglages.json"))
            .unwrap()
            .contains(CLE)
    );
    assert!(
        !tout_le_dossier(&dossier).contains(CLE),
        "la clé est chiffrée sur le disque"
    );
}

#[test]
fn la_region_et_l_identifiant_sont_ranges_en_minuscules() {
    let (_temp, dossier) = dossier_jetable();
    let majuscules = UUID.to_uppercase();
    let rendu = ranger_le_push(
        &dossier,
        &Imitation,
        &saisie("  EU ", &format!(" {majuscules} "), CLE),
    )
    .unwrap();
    let push = rendu.push.unwrap();
    assert_eq!((push.region.as_str(), push.id.as_str()), ("eu", UUID));
}

#[test]
fn une_saisie_refusee_ne_range_rien_et_dit_quel_champ() {
    let (_temp, dossier) = dossier_jetable();
    let erreurs = ranger_le_push(&dossier, &Imitation, &saisie("asie", "pas-un-uuid", "court")).unwrap_err();
    assert_eq!(
        erreurs.keys().map(String::as_str).collect::<Vec<_>>(),
        ["cle", "id", "region"]
    );
    assert_eq!(parametres(&dossier).push, None);
    assert_eq!(cle_rangee(&dossier), None);
    // Une valeur refusée n'est jamais recopiée dans le message qui la refuse.
    let message = erreurs.values().cloned().collect::<String>();
    assert!(!message.contains("pas-un-uuid") && !message.contains("court"));
}

#[test]
fn une_cle_refusee_n_est_jamais_citee_dans_le_message() {
    let (_temp, dossier) = dossier_jetable();
    let secrete = "avec un espace-secret-1234";
    let erreurs = ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, secrete)).unwrap_err();
    assert_eq!(erreurs.keys().map(String::as_str).collect::<Vec<_>>(), ["cle"]);
    assert!(!erreurs["cle"].contains("secret-1234"));
    assert_eq!(cle_rangee(&dossier), None);
}

#[test]
fn sans_push_une_cle_vide_est_refusee() {
    let (_temp, dossier) = dossier_jetable();
    let erreurs = ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, "   ")).unwrap_err();
    assert_eq!(erreurs["cle"], "l'Installation Key est obligatoire");
}

#[test]
fn une_cle_vide_garde_celle_qui_est_rangee_et_change_le_reste() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, CLE)).unwrap();
    let autre = "ffffffff-4567-89ab-cdef-0123456789ab";
    let rendu = ranger_le_push(&dossier, &Imitation, &saisie("eu", autre, "")).unwrap();
    let push = rendu.push.unwrap();
    assert_eq!((push.region.as_str(), push.id.as_str()), ("eu", autre));
    assert_eq!(cle_rangee(&dossier).as_deref(), Some(CLE), "la clé n'a pas bougé");
}

#[test]
fn une_cle_vide_ne_garde_rien_si_la_cle_rangee_a_disparu() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, CLE)).unwrap();
    Coffre::du_dossier(&dossier, &Imitation)
        .supprimer(SECRET_PUSH)
        .unwrap();
    let erreurs = ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, "")).unwrap_err();
    assert_eq!(erreurs["cle"], "l'Installation Key est obligatoire");
}

#[test]
fn une_nouvelle_cle_remplace_l_ancienne() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_push(&dossier, &Imitation, &saisie("us", UUID, CLE)).unwrap();
    ranger_le_push(
        &dossier,
        &Imitation,
        &saisie("us", UUID, "une-autre-cle-9876543210"),
    )
    .unwrap();
    assert_eq!(cle_rangee(&dossier).as_deref(), Some("une-autre-cle-9876543210"));
}

#[test]
fn le_push_ne_touche_pas_aux_autres_reglages() {
    let (_temp, dossier) = dossier_jetable();
    let mut reglages = Reglages::charger(&dossier);
    let avant = Parametres {
        domaine: "vault.exemple.fr".to_owned(),
        invitations: true,
        ..Parametres::default()
    };
    reglages.regler_l_appli(&avant).unwrap();
    reglages.enregistrer(&dossier).unwrap();
    let apres = ranger_le_push(&dossier, &Imitation, &saisie("eu", UUID, CLE)).unwrap();
    assert_eq!(Parametres { push: None, ..apres }, avant);
}

#[test]
fn desactiver_le_push_retire_le_reglage_et_efface_la_cle() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_push(&dossier, &Imitation, &saisie("eu", UUID, CLE)).unwrap();
    let rendu = retirer_le_push(&dossier, &Imitation).unwrap();
    assert_eq!(rendu.push, None);
    assert_eq!(parametres(&dossier).push, None);
    assert_eq!(cle_rangee(&dossier), None);
    assert!(!tout_le_dossier(&dossier).contains(&CLE.chars().rev().collect::<String>()));
    // Désactiver ce qui n'est pas actif ne casse rien.
    assert_eq!(retirer_le_push(&dossier, &Imitation).unwrap().push, None);
}

#[test]
fn chaque_interrupteur_ne_change_que_son_reglage() {
    let (_temp, dossier) = dossier_jetable();
    let depart = parametres(&dossier);
    assert!(!depart.inscriptions && !depart.invitations && !depart.empecher_veille);

    let p = regler_un_interrupteur(&dossier, Interrupteur::Inscriptions, true).unwrap();
    assert_eq!(
        p,
        Parametres {
            inscriptions: true,
            ..depart.clone()
        }
    );
    let p = regler_un_interrupteur(&dossier, Interrupteur::Invitations, true).unwrap();
    assert!(p.inscriptions && p.invitations && !p.empecher_veille);
    let p = regler_un_interrupteur(&dossier, Interrupteur::Veille, true).unwrap();
    assert!(p.inscriptions && p.invitations && p.empecher_veille);
    assert_eq!(parametres(&dossier), p, "écrit, pas seulement rendu");

    let p = regler_un_interrupteur(&dossier, Interrupteur::Inscriptions, false).unwrap();
    assert!(!p.inscriptions && p.invitations && p.empecher_veille);
    // La sauvegarde quotidienne est active d'office (comme la 0.8.x) : la décocher ne touche pas aux autres.
    assert!(p.sauvegarde_auto);
    let p = regler_un_interrupteur(&dossier, Interrupteur::SauvegardeAuto, false).unwrap();
    assert!(!p.sauvegarde_auto && p.invitations && p.empecher_veille && !p.inscriptions);
}

#[test]
fn les_interrupteurs_se_lisent_en_camel_case() {
    let lu: Interrupteur = serde_json::from_str("\"veille\"").unwrap();
    assert_eq!(lu, Interrupteur::Veille);
    let lu: Interrupteur = serde_json::from_str("\"inscriptions\"").unwrap();
    assert_eq!(lu, Interrupteur::Inscriptions);
    let lu: Interrupteur = serde_json::from_str("\"sauvegardeAuto\"").unwrap();
    assert_eq!(lu, Interrupteur::SauvegardeAuto);
    assert!(serde_json::from_str::<Interrupteur>("\"autre\"").is_err());
}

#[test]
fn la_saisie_du_push_ne_montre_pas_sa_cle_quand_on_la_formate() {
    let formate = format!("{:?}", saisie("eu", UUID, CLE));
    assert!(formate.contains(UUID));
    assert!(!formate.contains(CLE));
}
