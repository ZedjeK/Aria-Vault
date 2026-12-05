//! Les tests des réglages du coffre : un dossier jetable et une imitation de DPAPI, jamais le vrai dossier de
//! données. Un secret ne doit atterrir ni dans les réglages, ni dans ce que l'interface reçoit, ni dans un message.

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

fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path());
    dossier.preparer().unwrap();
    (temp, dossier)
}

fn saisie(domaine: &str, fournisseur: &str, email: &str) -> SaisieDuDomaine {
    SaisieDuDomaine {
        domaine: domaine.to_owned(),
        fournisseur: fournisseur.to_owned(),
        email: email.to_owned(),
        certificat_de_test: false,
    }
}

fn valeurs(paires: &[(&str, &str)]) -> BTreeMap<String, String> {
    paires
        .iter()
        .map(|(c, v)| ((*c).to_owned(), (*v).to_owned()))
        .collect()
}

fn cles(erreurs: &ErreursDeSaisie) -> Vec<&str> {
    erreurs.keys().map(String::as_str).collect()
}

#[test]
fn la_liste_des_fournisseurs_vient_du_rust_avec_les_champs_de_chacun() {
    let liste = fournisseurs();
    assert_eq!(
        liste.iter().map(|f| f.id).collect::<Vec<_>>(),
        ["duckdns", "cloudflare", "ovh", "desec"]
    );
    let duckdns = &liste[0];
    assert_eq!(duckdns.suffixe, Some(".duckdns.org"));
    assert_eq!(duckdns.champs.len(), 1);
    assert!(duckdns.champs[0].secret, "le jeton se saisit masqué");
    let ovh = &liste[2];
    assert_eq!(
        ovh.champs.iter().map(|c| c.cle).collect::<Vec<_>>(),
        ["endpoint", "applicationKey", "applicationSecret", "consumerKey"]
    );
    assert_eq!(ovh.champs[0].choix, ["ovh-eu", "ovh-ca", "ovh-us"]);
    assert_eq!(ovh.champs[0].defaut, Some("ovh-eu"));
    assert!(!ovh.champs[1].secret && ovh.champs[2].secret && ovh.champs[3].secret);
}

#[test]
fn la_liste_se_serialise_comme_l_interface_la_lira() {
    let json = serde_json::to_value(fournisseurs()).unwrap();
    assert_eq!(json[0]["id"], "duckdns");
    assert_eq!(json[0]["suffixe"], ".duckdns.org");
    assert_eq!(json[1]["suffixe"], serde_json::Value::Null);
    assert_eq!(json[2]["champs"][0]["choix"][0], "ovh-eu");
    assert!(json[0]["champs"][0].get("cle").is_some());
}

#[test]
fn sans_rien_d_enregistre_les_reglages_sont_ceux_par_defaut() {
    let (_t, dossier) = dossier_jetable();
    let vus = lire(&dossier, &Imitation);
    assert_eq!(vus.parametres, Parametres::default());
    assert!(!vus.identifiants_dns_valides);
}

#[test]
fn un_domaine_valide_est_normalise_et_range_sans_toucher_aux_reglages_voisins() {
    let (_t, dossier) = dossier_jetable();
    let rendu = ranger_le_domaine(
        &dossier,
        &saisie("  https://Vault.Exemple.FR/ ", "cloudflare", " moi@exemple.org "),
    )
    .unwrap();
    assert_eq!(rendu.domaine, "vault.exemple.fr");
    assert_eq!(rendu.fournisseur, "cloudflare");
    assert_eq!(rendu.email, "moi@exemple.org");
    assert_eq!(lire(&dossier, &Imitation).parametres, rendu, "relu tel que rangé");
    let mut reglages = Reglages::charger(&dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.inscriptions = true;
    reglages.regler_l_appli(&parametres).unwrap();
    reglages.enregistrer(&dossier).unwrap();
    ranger_le_domaine(&dossier, &saisie("autre.exemple.fr", "cloudflare", "")).unwrap();
    let relu = lire(&dossier, &Imitation).parametres;
    assert!(relu.inscriptions, "un réglage voisin a été écrasé");
    assert_eq!(relu.email, "", "un e-mail vide l'efface");
}

#[test]
fn le_choix_du_certificat_de_test_est_range() {
    let (_t, dossier) = dossier_jetable();
    let mut s = saisie("vault.exemple.fr", "ovh", "");
    s.certificat_de_test = true;
    assert!(ranger_le_domaine(&dossier, &s).unwrap().certificat_de_test);
    assert!(lire(&dossier, &Imitation).parametres.certificat_de_test);
}

#[test]
fn une_saisie_refusee_n_ecrit_rien_et_dit_quels_champs() {
    let (_t, dossier) = dossier_jetable();
    let erreurs =
        ranger_le_domaine(&dossier, &saisie("pas un domaine", "route53", "pas un email")).unwrap_err();
    assert_eq!(cles(&erreurs), ["email", "fournisseur"]);
    // Avec un fournisseur connu, le domaine est jugé aussi.
    let erreurs = ranger_le_domaine(&dossier, &saisie("pas un domaine", "cloudflare", "")).unwrap_err();
    assert_eq!(cles(&erreurs), ["domaine"]);
    assert!(!dossier.reglages().exists(), "rien n'a été écrit");
}

#[test]
fn duckdns_n_accepte_que_ses_sous_domaines() {
    let (_t, dossier) = dossier_jetable();
    assert!(
        ranger_le_domaine(&dossier, &saisie("exemple.fr", "duckdns", ""))
            .unwrap_err()
            .contains_key("domaine")
    );
    let rendu = ranger_le_domaine(&dossier, &saisie("Exemple.DuckDNS.org", "duckdns", "")).unwrap();
    assert_eq!(rendu.domaine, "exemple.duckdns.org");
}

#[test]
fn les_adresses_e_mail_plausibles() {
    for bonne in ["moi@exemple.org", "a.b+c@sous.exemple.fr", "x@y.co"] {
        assert!(email_plausible(bonne), "{bonne}");
    }
    for mauvaise in [
        "",
        "moi",
        "@exemple.org",
        "moi@",
        "moi@exemple",
        "moi@.org",
        "moi@exemple.",
        "a@b@c.fr",
        "moi @exemple.org",
        "moi@exemple.org\n",
    ] {
        assert!(!email_plausible(mauvaise), "{mauvaise:?}");
    }
    assert!(!email_plausible(&format!("{}@exemple.org", "a".repeat(250))));
}

#[test]
fn les_identifiants_se_rangent_chiffres_et_ne_se_revoient_jamais() {
    let (_t, dossier) = dossier_jetable();
    ranger_le_domaine(&dossier, &saisie("exemple.duckdns.org", "duckdns", "")).unwrap();
    assert!(
        !lire(&dossier, &Imitation).identifiants_dns_valides,
        "pas encore rangés"
    );
    ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", UUID)])).unwrap();
    let vus = lire(&dossier, &Imitation);
    assert!(vus.identifiants_dns_valides);
    // Ni dans ce que l'interface reçoit, ni dans reglages.json, ni en clair dans son fichier.
    assert!(
        !serde_json::to_string(&vus).unwrap().contains(UUID),
        "le secret est dans ce que l'interface reçoit"
    );
    assert!(
        !fs::read_to_string(dossier.reglages()).unwrap().contains(UUID),
        "le secret est dans reglages.json"
    );
    let fichier = fs::read(dossier.secrets().join("dns-identifiants.dpapi")).unwrap();
    assert!(
        !fichier.windows(UUID.len()).any(|f| f == UUID.as_bytes()),
        "le secret est en clair dans son fichier"
    );
}

#[test]
fn des_identifiants_refuses_n_ecrasent_pas_les_bons_et_ne_sont_pas_cites() {
    let (_t, dossier) = dossier_jetable();
    ranger_le_domaine(&dossier, &saisie("exemple.duckdns.org", "duckdns", "")).unwrap();
    ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", UUID)])).unwrap();
    let erreurs = ranger_les_identifiants_dns(
        &dossier,
        &Imitation,
        &valeurs(&[("jeton", "pas-un-uuid-du-tout")]),
    )
    .unwrap_err();
    assert!(erreurs.contains_key("jeton"));
    assert!(
        !erreurs.values().any(|m| m.contains("pas-un-uuid")),
        "un message recopie la saisie"
    );
    assert!(
        lire(&dossier, &Imitation).identifiants_dns_valides,
        "les bons identifiants sont restés"
    );
}

#[test]
fn sans_reglage_le_fournisseur_est_duckdns_comme_dans_la_0_8() {
    let (_t, dossier) = dossier_jetable();
    ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", UUID)])).unwrap();
    assert!(lire(&dossier, &Imitation).identifiants_dns_valides);
}

#[test]
fn un_fournisseur_inconnu_dans_les_reglages_refuse_les_identifiants_avec_un_message_general() {
    // Un `reglages.json` modifié à la main : l'interface ne peut pas produire un fournisseur inconnu.
    let (_t, dossier) = dossier_jetable();
    let mut reglages = Reglages::charger(&dossier);
    let parametres = Parametres {
        fournisseur: "route53".to_owned(),
        ..Parametres::default()
    };
    reglages.regler_l_appli(&parametres).unwrap();
    reglages.enregistrer(&dossier).unwrap();
    let erreurs =
        ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", UUID)])).unwrap_err();
    assert_eq!(cles(&erreurs), ["general"]);
    assert!(!lire(&dossier, &Imitation).identifiants_dns_valides);
}

#[test]
fn changer_de_fournisseur_invalide_les_identifiants_de_l_ancien() {
    let (_t, dossier) = dossier_jetable();
    ranger_le_domaine(&dossier, &saisie("exemple.duckdns.org", "duckdns", "")).unwrap();
    ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", UUID)])).unwrap();
    assert!(lire(&dossier, &Imitation).identifiants_dns_valides);
    // OVHcloud veut quatre champs : un jeton DuckDNS ne lui sert à rien.
    ranger_le_domaine(&dossier, &saisie("vault.exemple.fr", "ovh", "")).unwrap();
    assert!(
        !lire(&dossier, &Imitation).identifiants_dns_valides,
        "des identifiants DuckDNS ne servent pas à OVHcloud"
    );
}

#[test]
fn des_identifiants_illisibles_ne_comptent_pas_comme_valides() {
    let (_t, dossier) = dossier_jetable();
    ranger_le_domaine(&dossier, &saisie("exemple.duckdns.org", "duckdns", "")).unwrap();
    Coffre::du_dossier(&dossier, &Imitation)
        .enregistrer(SECRET_DNS, "pas du json")
        .unwrap();
    assert!(!lire(&dossier, &Imitation).identifiants_dns_valides);
}
