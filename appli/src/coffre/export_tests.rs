//! Les tests de l'export et de l'import des réglages : deux dossiers jetables, une imitation de DPAPI. Ce qui compte :
//! rien n'est lisible dans le fichier, un fichier à moitié bon ne change rien, un fichier plus ancien n'efface pas ce qui
//! est déjà réglé, et les fichiers de la 0.8.x se lisent (deux vecteurs produits par une implémentation indépendante).

use std::fs;
use std::io;

use super::super::reglages::{SaisieDuDomaine, ranger_le_domaine, ranger_les_identifiants_dns};
use super::super::services::{Interrupteur, ranger_le_push, regler_un_interrupteur};
use super::super::smtp::ranger_le_smtp;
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

const PHRASE: &str = "phrase de passe du fichier";
const JETON: &str = "cf-jeton-0123456789abcdef0123456789";
const CLE_PUSH: &str = "Zx9-cle-d-installation-0123456789";
const MOT_DE_PASSE: &str = "Zq8-mot-de-passe-0123456789";
const UUID: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

fn dossier_jetable() -> (tempfile::TempDir, Dossier) {
    let temp = tempfile::tempdir().unwrap();
    let dossier = Dossier::a(temp.path());
    dossier.preparer().unwrap();
    (temp, dossier)
}

fn parametres(dossier: &Dossier) -> Parametres {
    Reglages::charger(dossier).de_l_appli()
}

fn secret(dossier: &Dossier, nom: &str) -> Option<String> {
    Coffre::du_dossier(dossier, &Imitation).lire(nom).unwrap()
}

fn valeurs(paires: &[(&str, &str)]) -> BTreeMap<String, String> {
    paires
        .iter()
        .map(|(c, v)| ((*c).to_owned(), (*v).to_owned()))
        .collect()
}

/// Un coffre entièrement réglé : Cloudflare, push, e-mails, invitations.
fn complet() -> (tempfile::TempDir, Dossier) {
    let (temp, dossier) = dossier_jetable();
    ranger_le_domaine(
        &dossier,
        &SaisieDuDomaine {
            domaine: "vault.exemple.fr".to_owned(),
            fournisseur: "cloudflare".to_owned(),
            email: "moi@exemple.org".to_owned(),
            certificat_de_test: false,
        },
    )
    .unwrap();
    ranger_les_identifiants_dns(&dossier, &Imitation, &valeurs(&[("jeton", JETON)])).unwrap();
    ranger_le_push(
        &dossier,
        &Imitation,
        &SaisieDuPush {
            region: "eu".to_owned(),
            id: UUID.to_owned(),
            cle: CLE_PUSH.to_owned(),
        },
    )
    .unwrap();
    ranger_le_smtp(
        &dossier,
        &Imitation,
        &SaisieDuSmtp {
            hote: "smtp.exemple.org".to_owned(),
            port: 0,
            securite: "starttls".to_owned(),
            utilisateur: "moi@exemple.org".to_owned(),
            mot_de_passe: MOT_DE_PASSE.to_owned(),
            de: "moi@exemple.org".to_owned(),
        },
    )
    .unwrap();
    regler_un_interrupteur(&dossier, Interrupteur::Invitations, true).unwrap();
    (temp, dossier)
}

/// Un contenu JSON scellé comme le ferait un export, pour fabriquer des fichiers que l'application n'écrirait pas.
fn scelle(json: &str) -> Vec<u8> {
    chiffre::sceller(PHRASE, MAGIE_REGLAGES, json.as_bytes()).unwrap()
}

/// Les noms des fichiers de `dossier`, récursivement : de quoi voir qu'un import refusé n'a rien écrit.
fn tout(dossier: &Dossier) -> Vec<(String, Vec<u8>)> {
    fn parcourir(chemin: &Path, base: &Path, sortie: &mut Vec<(String, Vec<u8>)>) {
        let Ok(entrees) = fs::read_dir(chemin) else {
            return;
        };
        for entree in entrees.flatten() {
            let chemin = entree.path();
            if chemin.is_dir() {
                parcourir(&chemin, base, sortie);
            } else if let Ok(octets) = fs::read(&chemin) {
                let nom = chemin
                    .strip_prefix(base)
                    .unwrap_or(&chemin)
                    .to_string_lossy()
                    .into_owned();
                sortie.push((nom, octets));
            }
        }
    }
    let mut sortie = Vec::new();
    parcourir(dossier.racine(), dossier.racine(), &mut sortie);
    sortie.sort();
    sortie
}

// ---------------------------------------------------------------------------------------------------------------
// L'export
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn le_fichier_exporte_ne_montre_rien_sans_la_phrase() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    assert!(fichier.starts_with(b"ARIAVLT2"));
    let texte = String::from_utf8_lossy(&fichier);
    for secret in [
        "vault.exemple.fr",
        "moi@exemple.org",
        JETON,
        CLE_PUSH,
        MOT_DE_PASSE,
        UUID,
        "cloudflare",
        "smtp.exemple.org",
    ] {
        assert!(!texte.contains(secret), "{secret} lisible dans le fichier");
    }
}

#[test]
fn le_contenu_porte_les_noms_de_champs_de_la_0_8() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    let clair = chiffre::ouvrir(PHRASE, MAGIE_REGLAGES, &fichier).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&clair).unwrap();
    assert_eq!(json["domaine"], "vault.exemple.fr");
    assert_eq!(json["email"], "moi@exemple.org");
    assert_eq!(json["fournisseur"], "cloudflare");
    assert_eq!(json["identifiants"]["jeton"], JETON);
    assert_eq!(
        json["push"],
        serde_json::json!({ "region": "eu", "id": UUID, "cle": CLE_PUSH })
    );
    assert_eq!(
        json["smtp"],
        serde_json::json!({
            "hote": "smtp.exemple.org", "port": 587, "securite": "starttls",
            "utilisateur": "moi@exemple.org", "motDePasse": MOT_DE_PASSE, "de": "moi@exemple.org"
        })
    );
    assert_eq!(json["invitations"], true);
    assert!(
        json.get("jeton").is_none(),
        "le jeton d'avant la 0.6 ne sert que pour DuckDNS"
    );
}

#[test]
fn chez_duckdns_le_jeton_est_aussi_ecrit_pour_les_versions_d_avant_la_0_6() {
    let (_temp, dossier) = dossier_jetable();
    ranger_le_domaine(
        &dossier,
        &SaisieDuDomaine {
            domaine: "exemple.duckdns.org".to_owned(),
            fournisseur: "duckdns".to_owned(),
            email: String::new(),
            certificat_de_test: false,
        },
    )
    .unwrap();
    ranger_les_identifiants_dns(
        &dossier,
        &Imitation,
        &valeurs(&[("jeton", "abcdef01-2345-6789-abcd-ef0123456789")]),
    )
    .unwrap();
    let fichier = exporter(&dossier, &Imitation, PHRASE).unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&chiffre::ouvrir(PHRASE, MAGIE_REGLAGES, &fichier).unwrap()).unwrap();
    assert_eq!(json["jeton"], "abcdef01-2345-6789-abcd-ef0123456789");
    assert_eq!(
        json["identifiants"]["jeton"],
        "abcdef01-2345-6789-abcd-ef0123456789"
    );
    assert!(
        json.get("push").is_none() && json.get("smtp").is_none() && json.get("invitations").is_none(),
        "ce qui n'est pas réglé n'est pas écrit"
    );
    assert!(json.get("email").is_none(), "un e-mail vide n'est pas écrit");
}

#[test]
fn l_export_refuse_une_phrase_courte_et_des_reglages_incomplets() {
    let (_temp, source) = complet();
    assert_eq!(
        exporter(&source, &Imitation, "court").unwrap_err(),
        "la phrase de passe doit faire au moins 8 caractères"
    );
    let (_temp, vide) = dossier_jetable();
    let sans_domaine = exporter(&vide, &Imitation, PHRASE).unwrap_err();
    assert!(sans_domaine.contains("domaine"), "{sans_domaine}");
    // Un domaine mais pas d'identifiants.
    ranger_le_domaine(
        &vide,
        &SaisieDuDomaine {
            domaine: "exemple.duckdns.org".to_owned(),
            fournisseur: "duckdns".to_owned(),
            email: String::new(),
            certificat_de_test: false,
        },
    )
    .unwrap();
    assert_eq!(
        exporter(&vide, &Imitation, PHRASE).unwrap_err(),
        "identifiants DNS incomplets : complète la page HTTPS"
    );
}

#[test]
fn l_export_dit_un_secret_qui_ne_se_relit_pas_sans_le_deviner() {
    let (_temp, source) = complet();
    Coffre::du_dossier(&source, &Imitation)
        .supprimer(SECRET_PUSH)
        .unwrap();
    let erreur = exporter(&source, &Imitation, PHRASE).unwrap_err();
    assert!(erreur.contains("ne se relit pas"), "{erreur}");
    assert!(!erreur.contains(CLE_PUSH));
}

// ---------------------------------------------------------------------------------------------------------------
// L'aller-retour
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn les_reglages_exportes_se_retrouvent_tels_quels_sur_un_autre_pc() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    let (_temp2, cible) = dossier_jetable();
    let importe = lire_l_export(&fichier, PHRASE).unwrap();
    assert_eq!(importe.domaine(), "vault.exemple.fr");
    let appliques = appliquer(&cible, &Imitation, &importe).unwrap();
    assert_eq!(parametres(&cible), appliques, "écrit, pas seulement rendu");
    let (a, b) = (parametres(&source), parametres(&cible));
    assert_eq!(
        (&a.domaine, &a.email, &a.fournisseur),
        (&b.domaine, &b.email, &b.fournisseur)
    );
    assert_eq!(
        (&a.push, &a.smtp, a.invitations),
        (&b.push, &b.smtp, b.invitations)
    );
    for nom in [SECRET_DNS, SECRET_PUSH, SECRET_SMTP] {
        assert_eq!(secret(&source, nom), secret(&cible, nom), "secret {nom}");
        assert!(secret(&cible, nom).is_some());
    }
}

#[test]
fn les_secrets_importes_sont_chiffres_sur_le_disque_et_pas_dans_les_reglages() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    let (_temp2, cible) = dossier_jetable();
    appliquer(&cible, &Imitation, &lire_l_export(&fichier, PHRASE).unwrap()).unwrap();
    let reglages = fs::read_to_string(cible.racine().join("reglages.json")).unwrap();
    for secret in [JETON, CLE_PUSH, MOT_DE_PASSE] {
        assert!(!reglages.contains(secret), "{secret} dans reglages.json");
        assert!(
            !tout(&cible)
                .iter()
                .any(|(_, o)| String::from_utf8_lossy(o).contains(secret)),
            "{secret} en clair sur le disque"
        );
    }
}

#[test]
fn importer_ne_touche_pas_aux_reglages_que_le_fichier_ne_porte_pas() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    let (_temp2, cible) = dossier_jetable();
    regler_un_interrupteur(&cible, Interrupteur::Inscriptions, true).unwrap();
    regler_un_interrupteur(&cible, Interrupteur::Veille, true).unwrap();
    appliquer(&cible, &Imitation, &lire_l_export(&fichier, PHRASE).unwrap()).unwrap();
    let p = parametres(&cible);
    assert!(
        p.inscriptions && p.empecher_veille,
        "les inscriptions et la veille n'ont rien à voir avec le fichier"
    );
    assert!(p.sauvegarde_auto, "ni la sauvegarde quotidienne");
}

// ---------------------------------------------------------------------------------------------------------------
// Un fichier refusé ne change rien
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn une_mauvaise_phrase_ou_un_autre_fichier_est_refuse() {
    let (_temp, source) = complet();
    let fichier = exporter(&source, &Imitation, PHRASE).unwrap();
    assert_eq!(
        lire_l_export(&fichier, "").err().unwrap(),
        "la phrase de passe du fichier est obligatoire"
    );
    assert_eq!(
        lire_l_export(&fichier, "une autre phrase de passe")
            .err()
            .unwrap(),
        "phrase de passe incorrecte (ou fichier modifié)"
    );
    for pas_un_fichier in [
        &b""[..],
        b"du texte quelconque, assez long pour avoir un en-tete complet de fichier",
        b"PK\x03\x04",
    ] {
        assert_eq!(
            lire_l_export(pas_un_fichier, PHRASE).err().unwrap(),
            "ce n'est pas un fichier de réglages Aria Vault (.ariavault)"
        );
    }
    // Une sauvegarde chiffrée n'est pas un fichier de réglages.
    let mut sauvegarde = Vec::new();
    chiffre::chiffrer(
        &mut sauvegarde,
        &mut &b"zip"[..],
        PHRASE,
        chiffre::MAGIE_SAUVEGARDE,
    )
    .unwrap();
    assert!(lire_l_export(&sauvegarde, PHRASE).is_err());
}

#[test]
fn un_contenu_illisible_ou_au_domaine_invalide_est_refuse() {
    assert_eq!(
        lire_l_export(&scelle("pas du json"), PHRASE).err().unwrap(),
        "contenu du fichier illisible"
    );
    let sans_domaine = lire_l_export(
        &scelle(
            r#"{"fournisseur":"duckdns","identifiants":{"jeton":"abcdef01-2345-6789-abcd-ef0123456789"}}"#,
        ),
        PHRASE,
    );
    assert!(sans_domaine.err().unwrap().contains("domaine"));
    let inconnu = lire_l_export(
        &scelle(r#"{"domaine":"vault.exemple.fr","fournisseur":"ovhh"}"#),
        PHRASE,
    );
    assert_eq!(inconnu.err().unwrap(), "fournisseur DNS inconnu dans le fichier");
    let sans_ids = lire_l_export(
        &scelle(r#"{"domaine":"vault.exemple.fr","fournisseur":"cloudflare","identifiants":{}}"#),
        PHRASE,
    );
    assert_eq!(
        sans_ids.err().unwrap(),
        "identifiants DNS invalides dans le fichier"
    );
    let autre_domaine = lire_l_export(
        &scelle(
            r#"{"domaine":"vault.exemple.fr","fournisseur":"duckdns","identifiants":{"jeton":"abcdef01-2345-6789-abcd-ef0123456789"}}"#,
        ),
        PHRASE,
    );
    assert!(
        autre_domaine.err().unwrap().contains("duckdns.org"),
        "DuckDNS n'accepte que ses sous-domaines"
    );
}

#[test]
fn un_fichier_a_moitie_bon_ne_change_rien() {
    // Domaine et identifiants valides, mais une clé de push invalide : rien ne doit s'écrire, pas même les identifiants.
    let (_temp, cible) = dossier_jetable();
    let avant = tout(&cible);
    let fichier = scelle(
        &serde_json::json!({
            "domaine": "vault.exemple.fr", "fournisseur": "cloudflare",
            "identifiants": { "jeton": JETON },
            "push": { "region": "eu", "id": UUID, "cle": "avec des espaces" }
        })
        .to_string(),
    );
    let importe = lire_l_export(&fichier, PHRASE).unwrap();
    let erreur = appliquer(&cible, &Imitation, &importe).err().unwrap();
    assert_eq!(erreur, "synchronisation instantanée invalide dans le fichier");
    assert_eq!(tout(&cible), avant, "rien n'a été écrit");
    assert_eq!(secret(&cible, SECRET_DNS), None);
    // Pareil pour des e-mails invalides.
    let fichier = scelle(
        &serde_json::json!({
            "domaine": "vault.exemple.fr", "fournisseur": "cloudflare",
            "identifiants": { "jeton": JETON },
            "smtp": { "hote": "pas un nom", "port": 587, "securite": "starttls", "utilisateur": "", "motDePasse": "", "de": "moi@exemple.org" }
        })
        .to_string(),
    );
    let importe = lire_l_export(&fichier, PHRASE).unwrap();
    assert_eq!(
        appliquer(&cible, &Imitation, &importe).err().unwrap(),
        "réglages d'e-mails invalides dans le fichier"
    );
    assert_eq!(tout(&cible), avant, "rien n'a été écrit");
}

#[test]
fn des_e_mails_avec_identifiant_mais_sans_mot_de_passe_sont_refuses() {
    let (_temp, cible) = dossier_jetable();
    let fichier = scelle(
        &serde_json::json!({
            "domaine": "vault.exemple.fr", "fournisseur": "cloudflare",
            "identifiants": { "jeton": JETON },
            "smtp": { "hote": "smtp.exemple.org", "port": 587, "securite": "starttls", "utilisateur": "moi@exemple.org", "motDePasse": "", "de": "moi@exemple.org" }
        })
        .to_string(),
    );
    let importe = lire_l_export(&fichier, PHRASE).unwrap();
    assert!(appliquer(&cible, &Imitation, &importe).is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Les fichiers plus anciens
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn un_fichier_sans_push_ni_e_mails_n_efface_pas_ceux_qui_sont_regles() {
    let (_temp, cible) = complet();
    // Un fichier d'avant la 0.8 : domaine, fournisseur et identifiants seulement.
    let fichier = scelle(
        &serde_json::json!({
            "domaine": "autre.exemple.fr", "fournisseur": "cloudflare",
            "identifiants": { "jeton": "un-autre-jeton-0123456789abcdef012345" }
        })
        .to_string(),
    );
    appliquer(&cible, &Imitation, &lire_l_export(&fichier, PHRASE).unwrap()).unwrap();
    let p = parametres(&cible);
    assert_eq!(p.domaine, "autre.exemple.fr");
    assert!(
        p.push.is_some() && p.smtp.is_some(),
        "le push et les e-mails restent"
    );
    assert!(
        p.invitations,
        "les invitations aussi : elles suivent les e-mails du fichier, qui n'y sont pas"
    );
    assert_eq!(secret(&cible, SECRET_PUSH).as_deref(), Some(CLE_PUSH));
    assert_eq!(secret(&cible, SECRET_SMTP).as_deref(), Some(MOT_DE_PASSE));
    assert_eq!(
        secret(&cible, SECRET_DNS).unwrap(),
        r#"{"jeton":"un-autre-jeton-0123456789abcdef012345"}"#
    );
}

#[test]
fn les_invitations_suivent_les_e_mails_du_fichier() {
    let (_temp, cible) = dossier_jetable();
    let fichier = scelle(
        &serde_json::json!({
            "domaine": "vault.exemple.fr", "fournisseur": "cloudflare",
            "identifiants": { "jeton": JETON },
            "smtp": { "hote": "smtp.exemple.org", "port": 465, "securite": "force_tls", "utilisateur": "", "motDePasse": "", "de": "moi@exemple.org" },
            "invitations": true
        })
        .to_string(),
    );
    appliquer(&cible, &Imitation, &lire_l_export(&fichier, PHRASE).unwrap()).unwrap();
    let p = parametres(&cible);
    assert!(p.invitations);
    assert_eq!(p.smtp.unwrap().port, 465);
    assert_eq!(
        secret(&cible, SECRET_SMTP),
        None,
        "sans identifiant, pas de mot de passe"
    );
}

/// Un fichier d'avant la 0.6, tel que la 0.8.x l'écrivait : domaine, e-mail et `jeton` seulement. Scellé par une
/// implémentation indépendante (Python), paramètres de production, phrase `phrase de passe 123`.
const FICHIER_D_AVANT_LA_0_6: &str = "41524941564c5432110801000102030405060708090a0b0c0d0e0f6465666768696a6b6c6d6e6fc4835caebb2bd6805ac7c379c25d78bcd210cf9f0df0a6f56cc491dc9765151e352dde5a5b694d28b4aa6435bfe71b9a913407a97f71d885eca468606cba5ff450b20b3833129908f5c44760d99851d14c6a2aa024c122455efe44307480abc19154c1139880416da00e525ad49e7384b078ce13ed7fdf57a9119505";

/// Un fichier complet de la 0.8.x (Cloudflare, push, e-mails, invitations), scellé de même.
const FICHIER_COMPLET: &str = "41524941564c5432110801000102030405060708090a0b0c0d0e0f6465666768696a6b6c6d6e6fc4835caebb2bd6805ac7c379d14468bdd652cfc90ce8b5f26d848480da3b5059746ed25b183a0367e1e1043da8eb368f853444b66173d4c6bca5273732f65ce257b810682b0ada09facf57628fc51d911a7c33af7b927f1207f6403a71c3bad4835f8802c6d00335f6154a059b4cd0c2b50aad292d0b99f5a96082e83a3fb233cec2f54addbc8517e0139b04ba112d78181de76f656c96bf59cdf03b8aafa30f7a15d93925832b1b8bfe8bd3d7a64a17f63e600767a9bed1ddab22d3e6bd247922e45ba7fefa11949ec3a14f147bed350af3deb04306c5ac5b79e7d82f87f31081dbb2d2c477285008d894a3a30b937d3de2cb7682e53b960a0d2ee3b096b4931a4d63a686d64aac2c2cca17e275dff6e2c1da496365bd8ac381cda1c3bb0a66ea0a8714268619af2f4012b8bb76b1f8d70634f00071d266000b7b85719da2e1963908d7da5e06fdde972838c37dc3d7f25f10494292054a449212a97156d0566966f302d3f991d461e0e58b23edaefc424eeaadfeeab0df1d2340d6cde98e4f492c578c572961b6048d9c204245cba71e77e53b8a562a32c2ef651630e502a5d8cef835817acbb56ecc9ee6e41b93696170579db2ef817681ab64c1d80d7f1efebcbdcdabdbc906";

fn depuis_l_hexa(texte: &str) -> Vec<u8> {
    (0..texte.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&texte[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn un_fichier_d_avant_la_0_6_se_lit_comme_du_duckdns() {
    let importe = lire_l_export(&depuis_l_hexa(FICHIER_D_AVANT_LA_0_6), "phrase de passe 123").unwrap();
    assert_eq!(importe.domaine(), "exemple.duckdns.org");
    let (_temp, cible) = dossier_jetable();
    let p = appliquer(&cible, &Imitation, &importe).unwrap();
    assert_eq!(
        (p.fournisseur.as_str(), p.domaine.as_str()),
        ("duckdns", "exemple.duckdns.org")
    );
    assert_eq!(p.email, "moi@exemple.org", "l'e-mail est rogné");
    assert_eq!(
        secret(&cible, SECRET_DNS).unwrap(),
        r#"{"jeton":"abcdef01-2345-6789-abcd-ef0123456789"}"#
    );
    assert!(p.push.is_none() && p.smtp.is_none());
}

#[test]
fn un_fichier_complet_de_la_0_8_se_lit_et_s_applique() {
    let importe = lire_l_export(&depuis_l_hexa(FICHIER_COMPLET), "phrase de passe 123").unwrap();
    let (_temp, cible) = dossier_jetable();
    let p = appliquer(&cible, &Imitation, &importe).unwrap();
    assert_eq!(
        (p.fournisseur.as_str(), p.domaine.as_str()),
        ("cloudflare", "vault.exemple.fr")
    );
    let push = p.push.unwrap();
    assert_eq!((push.region.as_str(), push.id.as_str()), ("eu", UUID));
    let smtp = p.smtp.unwrap();
    assert_eq!(
        (smtp.hote.as_str(), smtp.port, smtp.securite.as_str()),
        ("smtp.exemple.org", 587, "starttls")
    );
    assert!(p.invitations);
    assert_eq!(secret(&cible, SECRET_PUSH).as_deref(), Some(CLE_PUSH));
    assert_eq!(secret(&cible, SECRET_SMTP).as_deref(), Some(MOT_DE_PASSE));
    assert_eq!(
        secret(&cible, SECRET_DNS).unwrap(),
        format!(r#"{{"jeton":"{JETON}"}}"#)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Les fichiers sur le disque
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn le_chemin_de_l_export_est_complet_se_complete_et_ne_remplace_rien() {
    let (temp, _) = dossier_jetable();
    let racine = temp.path();
    // Un dossier reçoit le nom par défaut.
    assert_eq!(
        chemin_de_l_export(racine.to_str().unwrap()).unwrap(),
        racine.join("reglages.ariavault")
    );
    assert_eq!(
        chemin_de_l_export(&format!("{}\\", racine.display())).unwrap(),
        racine.join("reglages.ariavault")
    );
    // L'extension manque : elle est ajoutée ; elle est là en majuscules : elle reste.
    assert_eq!(
        chemin_de_l_export(racine.join("mes-reglages").to_str().unwrap()).unwrap(),
        racine.join("mes-reglages.ariavault")
    );
    assert_eq!(
        chemin_de_l_export(racine.join("MES.ARIAVAULT").to_str().unwrap()).unwrap(),
        racine.join("MES.ARIAVAULT")
    );
    // Des guillemets et des espaces collés avec le chemin.
    let colle = format!("  \"{}\"  ", racine.join("colle.ariavault").display());
    assert_eq!(
        chemin_de_l_export(&colle).unwrap(),
        racine.join("colle.ariavault")
    );
    // Refus : vide, relatif, dossier parent absent, fichier déjà là.
    for refuse in ["", "   ", "reglages.ariavault", ".\\x.ariavault"] {
        assert!(chemin_de_l_export(refuse).is_err(), "{refuse:?}");
    }
    assert_eq!(
        chemin_de_l_export(racine.join("absent").join("x.ariavault").to_str().unwrap()).unwrap_err(),
        "le dossier de destination n'existe pas"
    );
    fs::write(racine.join("deja.ariavault"), "x").unwrap();
    assert_eq!(
        chemin_de_l_export(racine.join("deja.ariavault").to_str().unwrap()).unwrap_err(),
        "ce fichier existe déjà : choisis un autre nom, rien n'est écrasé"
    );
    // Avec l'extension ajoutée, un fichier qui existe déjà est aussi refusé.
    assert!(chemin_de_l_export(racine.join("deja").to_str().unwrap()).is_err());
}

#[test]
fn ecrire_ne_remplace_jamais_un_fichier() {
    let (temp, _) = dossier_jetable();
    let chemin = temp.path().join("reglages.ariavault");
    ecrire_l_export(&chemin, b"premier").unwrap();
    assert_eq!(fs::read(&chemin).unwrap(), b"premier");
    assert!(ecrire_l_export(&chemin, b"second").is_err());
    assert_eq!(fs::read(&chemin).unwrap(), b"premier", "le premier est intact");
}

#[test]
fn un_fichier_de_reglages_se_lit_a_condition_d_etre_complet_et_petit() {
    let (temp, _) = dossier_jetable();
    let racine = temp.path();
    let bon = racine.join("bon.ariavault");
    fs::write(&bon, b"contenu").unwrap();
    assert_eq!(lire_le_fichier(bon.to_str().unwrap()).unwrap(), b"contenu");
    assert_eq!(
        lire_le_fichier(&format!(" \"{}\" ", bon.display())).unwrap(),
        b"contenu"
    );
    for refuse in ["", "bon.ariavault", ".\\bon.ariavault"] {
        assert!(lire_le_fichier(refuse).is_err(), "{refuse:?}");
    }
    assert!(lire_le_fichier(racine.join("absent.ariavault").to_str().unwrap()).is_err());
    assert_eq!(
        lire_le_fichier(racine.to_str().unwrap()).unwrap_err(),
        "ce n'est pas un fichier"
    );
    let gros = racine.join("gros.ariavault");
    fs::write(&gros, vec![0u8; usize::try_from(TAILLE_MAX).unwrap() + 1]).unwrap();
    assert!(
        lire_le_fichier(gros.to_str().unwrap())
            .unwrap_err()
            .contains("trop gros")
    );
}

#[test]
fn un_export_ecrit_sur_le_disque_se_reimporte() {
    let (temp, source) = complet();
    let destination = chemin_de_l_export(temp.path().to_str().unwrap()).unwrap();
    ecrire_l_export(&destination, &exporter(&source, &Imitation, PHRASE).unwrap()).unwrap();
    let (_temp2, cible) = dossier_jetable();
    let donnees = lire_le_fichier(destination.to_str().unwrap()).unwrap();
    appliquer(&cible, &Imitation, &lire_l_export(&donnees, PHRASE).unwrap()).unwrap();
    assert_eq!(parametres(&cible).domaine, "vault.exemple.fr");
}
