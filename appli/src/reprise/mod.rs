//! La reprise des données de la 0.8.x (Go), sur place : le dossier `%USERPROFILE%\.Aria-Vault` reste le même, le
//! coffre `data\` ne bouge pas, et la version sur le socle y range ses propres fichiers à côté (`reglages.json`,
//! `secrets\`, `sauvegardes\`…). Aucun nom ne se recouvre.
//!
//! Ce qui se passe, dans cet ordre, et une seule fois :
//! 1. `config.json` est lu (illisible : on s'arrête, rien n'a été touché) ;
//! 2. `config.json`, `data\` et `certificats\` sont copiés dans `sauvegardes\reprise-<date>\`, et la copie est
//!    vérifiée (une base qui bouge pendant la copie la fait refuser) ;
//! 3. les secrets sont déchiffrés comme la 0.8.x les chiffrait (DPAPI sans entropie) puis rechiffrés par le socle,
//!    dans `secrets\` ; chacun est relu avant d'être compté comme repris ;
//! 4. les réglages sont écrits dans `reglages.json`, sous la clé `appli` ;
//! 5. le témoin `sauvegardes\reprise.json` est écrit **en dernier** : sans lui, la reprise est refaite au lancement
//!    suivant, sans rien casser (tout s'écrase par la même valeur).
//!
//! Ni `config.json` ni le contenu de `data\` ne sont jamais modifiés : revenir à la 0.8.x se fait donc en
//! remettant la copie de sécurité à la place de `data\`, la base de Vaultwarden ayant pu être migrée entre-temps.
//!
//! Un secret qui ne se déchiffre pas (autre compte Windows) n'arrête pas la reprise : il est dit dans le bilan, à
//! ressaisir. Aucun secret, ni sa valeur, ni un fragment, n'est jamais écrit dans le bilan, le journal ou un message.
//!
//! Le lancement de la reprise par l'appli viendra avec les pages ; d'ici là, `--essayer-reprise <dossier>
//! <rapport.json>` la joue sur un dossier désigné, jamais sur le dossier de données de l'utilisateur par défaut.

mod ancienne;
mod copie;
#[cfg(windows)]
pub mod dpapi_ancien;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aria_coeur::identite::Identite;
use aria_coeur::reprise::{Bilan, TEMOIN, bilan as bilan_fait};
use aria_coeur::secrets::{Coffre, Protection};
use aria_coeur::{Dossier, Reglages, donnees, journal};
use serde_json::{Value, json};

use crate::parametres::SECRETS;

/// L'argument qui joue la reprise sur un dossier désigné : `Aria-Vault.exe --essayer-reprise <dossier>
/// <rapport.json>`.
const ARGUMENT: &str = "--essayer-reprise";

/// Ce qui empêche la reprise. Dans tous les cas, `config.json` et `data\` sont intacts.
#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    #[error("config.json ne se lit pas : {0}. Rien n'a été touché.")]
    Illisible(String),
    #[error("{action} {chemin} : {source}")]
    Fichier {
        action: &'static str,
        chemin: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("la copie de sécurité de {} est incomplète", .0.display())]
    CopieIncomplete(PathBuf),
    #[error("{} a changé pendant la copie : l'ancienne version tourne-t-elle encore ?", .0.display())]
    SourceChangee(PathBuf),
    #[error("réglages : {0}")]
    Reglages(String),
    #[error(transparent)]
    Socle(#[from] aria_coeur::Erreur),
}

impl Erreur {
    fn fichier(action: &'static str, chemin: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Fichier {
            action,
            chemin: chemin.into(),
            source,
        }
    }
}

/// Les secondes depuis 1970 : le nom, trié dans l'ordre du temps, de la copie de sécurité.
fn horodatage() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Range un secret dans `secrets\` et le relit : il n'est compté comme repris que s'il se relit à l'identique.
fn ranger<P: Protection>(coffre: &Coffre<'_, P>, nom: &str, clair: &str) -> Result<(), String> {
    coffre.enregistrer(nom, clair).map_err(|e| e.to_string())?;
    match coffre.lire(nom) {
        Ok(Some(relu)) if relu == clair => Ok(()),
        _ => {
            // Ménage d'un secret mal écrit ; il est à ressaisir de toute façon.
            let _ = coffre.supprimer(nom);
            Err("la relecture ne redonne pas le secret".to_owned())
        }
    }
}

/// Le plus gros `aria.log` de la 0.8.x lu en entier.
const JOURNAL_MAX: u64 = 64 << 20;
/// En dessous de cette longueur, une valeur peut se trouver dans un texte par hasard : on ne la cherche pas.
const VALEUR_MIN: usize = 8;

/// Les valeurs à chercher pour un secret : pour des identifiants DNS (un objet JSON), chacune de leurs valeurs,
/// car un journal cite le jeton, pas l'objet.
fn valeurs_a_chercher(secret: &ancienne::Secret) -> Vec<String> {
    if secret.nom == crate::parametres::SECRET_DNS
        && let Ok(identifiants) =
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(&secret.clair)
    {
        return identifiants.into_values().collect();
    }
    vec![secret.clair.clone()]
}

/// Les secrets qui se lisent en clair dans l'`aria.log` de la 0.8.x : une erreur de certificat y a écrit plusieurs
/// fois l'adresse de mise à jour de DuckDNS, jeton compris. La reprise ne touche pas à ce fichier ; elle le dit.
/// Rend les libellés des secrets trouvés, jamais leur valeur.
fn secrets_dans_le_journal(racine: &Path, secrets: &[ancienne::Secret]) -> Vec<&'static str> {
    let chemin = racine.join("aria.log");
    let Ok(taille) = fs::metadata(&chemin).map(|m| m.len()) else {
        return Vec::new();
    };
    if taille > JOURNAL_MAX {
        return Vec::new();
    }
    let Ok(journal) = fs::read(&chemin) else {
        return Vec::new();
    };
    secrets
        .iter()
        .filter(|secret| {
            valeurs_a_chercher(secret)
                .iter()
                .filter(|valeur| valeur.len() >= VALEUR_MIN)
                .any(|valeur| {
                    journal
                        .windows(valeur.len())
                        .any(|fenetre| fenetre == valeur.as_bytes())
                })
        })
        .map(|secret| secret.libelle)
        .collect()
}

/// Écrit le témoin : sa présence dit que la reprise a eu lieu. Même forme que celui du socle.
fn ecrire_temoin(dossier: &Dossier, bilan: &Bilan) -> Result<(), Erreur> {
    let texte = serde_json::to_string_pretty(bilan).map_err(|e| Erreur::Reglages(e.to_string()))?;
    donnees::ecrire_entier(&dossier.sauvegardes().join(TEMOIN), texte.as_bytes())?;
    Ok(())
}

/// Reprend les données de la 0.8.x présentes dans le dossier de données. `ancienne` déchiffre ce que la 0.8.x a
/// chiffré, `nouvelle` chiffre pour la version sur le socle.
///
/// Rend `None` si la reprise a déjà eu lieu, et le bilan sinon (vide s'il n'y avait pas de `config.json`).
///
/// # Errors
/// `config.json` ne se lit pas, la copie de sécurité échoue ou n'est pas sûre, ou une écriture échoue. Rien n'est
/// compté comme fait : la reprise sera retentée au lancement suivant.
pub fn reprendre(
    dossier: &Dossier,
    ancienne: &impl Protection,
    nouvelle: &impl Protection,
) -> Result<Option<Bilan>, Erreur> {
    if bilan_fait(dossier).is_some() {
        return Ok(None);
    }
    dossier.preparer()?;
    let racine = dossier.racine();
    let config = racine.join("config.json");
    let mut bilan = Bilan {
        ancien: racine.display().to_string(),
        ..Bilan::default()
    };
    if !config.is_file() {
        ecrire_temoin(dossier, &bilan)?;
        journal::consigner(dossier, "reprise", "rien à reprendre (pas de config.json)");
        return Ok(Some(bilan));
    }
    let texte = fs::read_to_string(&config).map_err(|e| Erreur::fichier("lecture de", &config, e))?;
    let (lue, inconnus) = ancienne::lire(&texte).map_err(Erreur::Illisible)?;

    // La copie de sécurité d'abord : rien n'est écrit avant qu'elle soit vérifiée.
    let destination = dossier.sauvegardes().join(format!("reprise-{}", horodatage()));
    let copie = copie::copier(racine, &destination)?;
    copie.verifier()?;
    bilan.copie = destination.display().to_string();

    let converti = ancienne::convertir(&lue, ancienne);
    bilan.repris = converti.repris;
    bilan.non_repris = converti.non_repris;
    let coffre = Coffre::du_dossier(dossier, nouvelle);
    for secret in &converti.secrets {
        match ranger(&coffre, secret.nom, &secret.clair) {
            Ok(()) => bilan.repris.push(format!("{} (rechiffré)", secret.libelle)),
            Err(raison) => bilan
                .non_repris
                .push(format!("{} : {raison} ; à ressaisir", secret.libelle)),
        }
    }
    for libelle in secrets_dans_le_journal(racine, &converti.secrets) {
        bilan.non_repris.push(format!(
            "{libelle} : présent en clair dans aria.log (0.8.x), que la reprise ne touche pas ; à renouveler chez \
             ton fournisseur, puis supprime ce fichier"
        ));
    }
    for nom in inconnus {
        bilan.non_repris.push(format!(
            "champ « {nom} » de config.json : inconnu de cette version"
        ));
    }

    let mut reglages = Reglages::charger(dossier);
    reglages.chercher_mises_a_jour = converti.chercher_mises_a_jour;
    // Un coffre déjà réglé n'a pas besoin de l'assistant du premier lancement.
    reglages.assistant_vu = true;
    reglages
        .regler_l_appli(&converti.parametres)
        .map_err(Erreur::Reglages)?;
    reglages.enregistrer(dossier)?;

    // Le témoin en dernier : tout ce qui précède est écrit.
    ecrire_temoin(dossier, &bilan)?;
    journal::consigner(
        dossier,
        "reprise",
        &format!(
            "{} élément(s) repris, {} non repris ; copie de sécurité de {} fichier(s) ({} octets) dans {}",
            bilan.repris.len(),
            bilan.non_repris.len(),
            copie.nombre(),
            copie.octets(),
            bilan.copie
        ),
    );
    for ligne in &bilan.non_repris {
        journal::consigner(dossier, "reprise", &format!("non repris : {ligne}"));
    }
    Ok(Some(bilan))
}

/// Ce que le diagnostic écrit : le bilan, et quels secrets se relisent avec la protection du socle. Jamais une
/// valeur de secret.
fn rapport(
    dossier: &Dossier,
    resultat: &Result<Option<Bilan>, Erreur>,
    coffre_lisible: &dyn Fn(&str) -> bool,
) -> Value {
    let secrets: serde_json::Map<String, Value> = SECRETS
        .iter()
        .map(|nom| ((*nom).to_owned(), Value::Bool(coffre_lisible(nom))))
        .collect();
    let reglages = Reglages::charger(dossier);
    let mut base = json!({
        "ok": resultat.is_ok(),
        // Toujours présents, à null tant qu'ils ne servent pas : le rapport garde la même forme dans tous les cas.
        "dejaFaite": null,
        "bilan": null,
        "erreur": null,
        "secretsLisibles": secrets,
        "reglagesAppliPresents": !reglages.appli.is_empty(),
        "assistantVu": reglages.assistant_vu,
        "chercherMisesAJour": reglages.chercher_mises_a_jour,
    });
    if let Value::Object(objet) = &mut base {
        match resultat {
            Ok(Some(bilan)) => {
                objet.insert("dejaFaite".into(), Value::Bool(false));
                objet.insert("bilan".into(), serde_json::to_value(bilan).unwrap_or(Value::Null));
            }
            Ok(None) => {
                objet.insert("dejaFaite".into(), Value::Bool(true));
            }
            Err(erreur) => {
                objet.insert("erreur".into(), Value::String(erreur.to_string()));
            }
        }
    }
    base
}

/// Joue la reprise sur le dossier désigné, avec la vraie DPAPI, et écrit le rapport. Rend le code de sortie : 0 si
/// la reprise est faite (ou l'était déjà), 1 si elle échoue, 2 si le dossier n'existe pas, 3 si l'identité de
/// l'appli ne peut pas être posée (l'entropie de DPAPI en dépend : un secret chiffré avec une autre ne se relirait
/// plus).
#[cfg(windows)]
fn essayer(identite: Identite, dossier: &Path, fichier: &Path) -> i32 {
    use aria_coeur::secrets::Dpapi;

    use dpapi_ancien::DpapiAncien;

    // L'entropie de DPAPI est le nom de l'exe, tiré de l'identité que `fenetre::lancer` pose d'ordinaire. Déjà
    // posée, `definir` refuse : seul compte alors que ce soit la bonne.
    let _ = aria_coeur::identite::definir(identite);
    if aria_coeur::identite::nom_exe() != format!("Aria-{}", identite.nom) {
        return 3;
    }
    if !dossier.is_dir() {
        return 2;
    }
    let dossier = Dossier::a(dossier);
    let resultat = reprendre(&dossier, &DpapiAncien, &Dpapi);
    let coffre = Coffre::du_dossier(&dossier, &Dpapi);
    let texte = serde_json::to_string_pretty(&rapport(&dossier, &resultat, &|nom| {
        coffre.lire(nom).ok().flatten().is_some()
    }));
    let ecrit = texte
        .map_err(io::Error::other)
        .and_then(|texte| fs::write(fichier, texte));
    if ecrit.is_ok() && resultat.is_ok() { 0 } else { 1 }
}

/// La reprise n'existe que sous Windows : DPAPI y est la seule protection de l'ancien `config.json`.
#[cfg(not(windows))]
fn essayer(_identite: Identite, _dossier: &Path, _fichier: &Path) -> i32 {
    3
}

/// Si les arguments demandent `--essayer-reprise <dossier> <rapport.json>`, joue la reprise sur ce dossier et rend
/// le code de sortie (voir `essayer`) ; 2 s'il manque un argument. Sinon `None` : l'appli démarre normalement.
pub fn diagnostic(arguments: impl IntoIterator<Item = OsString>, identite: Identite) -> Option<i32> {
    let mut arguments = arguments.into_iter();
    if arguments.next()? != ARGUMENT {
        return None;
    }
    let (Some(dossier), Some(fichier)) = (arguments.next(), arguments.next()) else {
        return Some(2);
    };
    Some(essayer(identite, Path::new(&dossier), Path::new(&fichier)))
}

#[cfg(test)]
mod tests {
    use super::ancienne::tests::{AncienneImitation, bloc, bloc_d_un_autre_compte, config_complete};
    use super::*;

    /// La protection de la nouvelle version, imitée. `en_panne` : elle refuse de chiffrer.
    struct NouvelleImitation {
        en_panne: bool,
    }

    impl Protection for NouvelleImitation {
        fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
            if self.en_panne {
                return Err(io::Error::other("chiffrement impossible"));
            }
            Ok(clair.iter().map(|o| o ^ 0x5a).collect())
        }
        fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
            Ok(chiffre.iter().map(|o| o ^ 0x5a).collect())
        }
    }

    const NOUVELLE: NouvelleImitation = NouvelleImitation { en_panne: false };

    /// Un dossier de la 0.8.x : la config, le coffre, des certificats, des icônes.
    fn ancien_dossier(config: &str) -> (tempfile::TempDir, Dossier) {
        let temp = tempfile::tempdir().unwrap();
        let r = temp.path();
        fs::create_dir_all(r.join("data").join("icon_cache")).unwrap();
        fs::create_dir_all(r.join("certificats")).unwrap();
        fs::write(r.join("config.json"), config).unwrap();
        fs::write(r.join("aria.log"), "journal de la 0.8").unwrap();
        fs::write(r.join("data").join("db.sqlite3"), vec![42u8; 2048]).unwrap();
        fs::write(r.join("data").join("rsa_key.pem"), "cle rsa").unwrap();
        fs::write(r.join("data").join("icon_cache").join("a.png"), "icone").unwrap();
        fs::write(r.join("certificats").join("site.key"), "pem").unwrap();
        let dossier = Dossier::a(r);
        (temp, dossier)
    }

    fn fichiers(racine: &Path) -> Vec<PathBuf> {
        let mut tous = Vec::new();
        let mut a_voir = vec![racine.to_path_buf()];
        while let Some(dossier) = a_voir.pop() {
            for entree in fs::read_dir(dossier).unwrap() {
                let chemin = entree.unwrap().path();
                if chemin.is_dir() {
                    a_voir.push(chemin);
                } else {
                    tous.push(chemin);
                }
            }
        }
        tous.sort();
        tous
    }

    fn copies_de_reprise(dossier: &Dossier) -> Vec<PathBuf> {
        fs::read_dir(dossier.sauvegardes())
            .map(|lecture| {
                lecture
                    .map(|e| e.unwrap().path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn la_reprise_range_les_reglages_les_secrets_et_le_temoin() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert!(bilan.non_repris.is_empty(), "{:?}", bilan.non_repris);
        assert_eq!(aria_coeur::reprise::bilan(&dossier), Some(bilan.clone()));

        let reglages = Reglages::charger(&dossier);
        let parametres: crate::parametres::Parametres = reglages.de_l_appli();
        assert_eq!(parametres.domaine, "coffre.exemple.org");
        assert_eq!(parametres.fournisseur, "cloudflare");
        assert!(!reglages.chercher_mises_a_jour, "sansVerifMaj était vrai");
        assert!(reglages.assistant_vu);

        let coffre = Coffre::du_dossier(&dossier, &NOUVELLE);
        assert_eq!(
            coffre.lire("dns-identifiants").unwrap().as_deref(),
            Some(r#"{"jeton":"cf-secret","zone":"z1"}"#)
        );
        assert_eq!(
            coffre.lire("phrase-sauvegardes").unwrap().as_deref(),
            Some("phrase de sauvegarde secrete")
        );
        assert_eq!(
            coffre.lire("push-cle").unwrap().as_deref(),
            Some("cle-push-secrete")
        );
        assert_eq!(
            coffre.lire("smtp-mot-de-passe").unwrap().as_deref(),
            Some("mdp-smtp-secret")
        );
        assert!(
            bilan.repris.iter().any(|l| l == "identifiants DNS (rechiffré)"),
            "{:?}",
            bilan.repris
        );
    }

    #[test]
    fn la_copie_de_securite_est_la_et_l_ancien_dossier_n_a_pas_bouge() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        let r = dossier.racine().to_path_buf();
        let avant: Vec<(PathBuf, Vec<u8>)> = fichiers(&r)
            .into_iter()
            .map(|p| {
                let octets = fs::read(&p).unwrap();
                (p, octets)
            })
            .collect();
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        for (chemin, octets) in &avant {
            assert_eq!(&fs::read(chemin).unwrap(), octets, "{}", chemin.display());
        }
        let copie = PathBuf::from(&bilan.copie);
        assert!(copie.starts_with(dossier.sauvegardes()));
        assert_eq!(
            fs::read(copie.join("data").join("db.sqlite3")).unwrap(),
            vec![42u8; 2048]
        );
        assert_eq!(
            fs::read(copie.join("certificats").join("site.key")).unwrap(),
            b"pem"
        );
        assert_eq!(
            fs::read(copie.join("config.json")).unwrap(),
            config_complete().as_bytes()
        );
        assert!(!copie.join("data").join("icon_cache").exists());
    }

    #[test]
    fn aucun_secret_en_clair_nulle_part() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        reprendre(&dossier, &AncienneImitation, &NOUVELLE).unwrap();
        for chemin in fichiers(dossier.racine()) {
            let octets = fs::read(&chemin).unwrap();
            for clair in [
                "cf-secret",
                "phrase de sauvegarde",
                "cle-push-secrete",
                "mdp-smtp-secret",
            ] {
                assert!(
                    !octets.windows(clair.len()).any(|w| w == clair.as_bytes()),
                    "{clair} en clair dans {}",
                    chemin.display()
                );
            }
        }
    }

    #[test]
    fn la_reprise_ne_se_fait_qu_une_fois() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        let avant = fichiers(dossier.racine());
        let reglages = fs::read(dossier.reglages()).unwrap();
        let encore = reprendre(&dossier, &AncienneImitation, &NOUVELLE).unwrap();
        assert_eq!(encore, None);
        assert_eq!(fichiers(dossier.racine()), avant);
        assert_eq!(fs::read(dossier.reglages()).unwrap(), reglages);
        assert_eq!(copies_de_reprise(&dossier).len(), 1);
    }

    #[test]
    fn sans_config_json_il_n_y_a_rien_a_reprendre_mais_le_temoin_est_ecrit() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert!(bilan.copie.is_empty() && bilan.repris.is_empty());
        assert!(copies_de_reprise(&dossier).is_empty());
        assert_eq!(reprendre(&dossier, &AncienneImitation, &NOUVELLE).unwrap(), None);
    }

    #[test]
    fn un_config_json_illisible_arrete_tout_sans_rien_ecrire() {
        let (_temp, dossier) = ancien_dossier("{ pas du json");
        let erreur = reprendre(&dossier, &AncienneImitation, &NOUVELLE).unwrap_err();
        assert!(matches!(erreur, Erreur::Illisible(_)), "{erreur}");
        assert!(aria_coeur::reprise::bilan(&dossier).is_none());
        assert!(copies_de_reprise(&dossier).is_empty());
        assert!(!dossier.reglages().exists());
        assert_eq!(
            fs::read_to_string(dossier.racine().join("config.json")).unwrap(),
            "{ pas du json"
        );
    }

    #[test]
    fn un_secret_d_un_autre_compte_est_dit_et_le_reste_est_repris() {
        let config = serde_json::json!({
            "domaine": "a.exemple.org",
            "identifiants": bloc_d_un_autre_compte(),
            "phraseSauvegardes": bloc("ma phrase"),
        })
        .to_string();
        let (_temp, dossier) = ancien_dossier(&config);
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert_eq!(bilan.non_repris.len(), 1, "{:?}", bilan.non_repris);
        assert!(bilan.non_repris[0].starts_with("identifiants DNS"));
        let coffre = Coffre::du_dossier(&dossier, &NOUVELLE);
        assert_eq!(coffre.lire("dns-identifiants").unwrap(), None);
        assert_eq!(
            coffre.lire("phrase-sauvegardes").unwrap().as_deref(),
            Some("ma phrase")
        );
        assert!(aria_coeur::reprise::bilan(&dossier).is_some());
    }

    #[test]
    fn une_protection_en_panne_laisse_les_secrets_a_ressaisir() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        let en_panne = NouvelleImitation { en_panne: true };
        let bilan = reprendre(&dossier, &AncienneImitation, &en_panne)
            .unwrap()
            .unwrap();
        assert_eq!(bilan.non_repris.len(), 4, "{:?}", bilan.non_repris);
        assert!(bilan.non_repris.iter().all(|l| l.ends_with("à ressaisir")));
        assert!(!dossier.secrets().join("dns-identifiants.dpapi").exists());
        // Les réglages, eux, sont repris.
        let parametres: crate::parametres::Parametres = Reglages::charger(&dossier).de_l_appli();
        assert_eq!(parametres.domaine, "coffre.exemple.org");
    }

    #[test]
    fn un_champ_inconnu_est_dit_dans_le_bilan() {
        let (_temp, dossier) = ancien_dossier(r#"{"domaine": "a.exemple.org", "futur": 1}"#);
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert_eq!(
            bilan.non_repris,
            ["champ « futur » de config.json : inconnu de cette version"]
        );
    }

    #[test]
    fn un_jeton_ecrit_dans_aria_log_est_signale_sans_etre_cite_et_le_fichier_ne_bouge_pas() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        let fichier = dossier.racine().join("aria.log");
        // Comme l'erreur de certificat de la 0.8.x : l'adresse de mise à jour du fournisseur, jeton compris.
        let journal =
            "2026-10-12 03:12:39 [erreur] url: [https://dns.exemple.org/update?token=cf-secret&txt=x]\n";
        fs::write(&fichier, journal).unwrap();
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert_eq!(bilan.non_repris.len(), 1, "{:?}", bilan.non_repris);
        assert!(
            bilan.non_repris[0].starts_with("identifiants DNS : présent en clair dans aria.log"),
            "{:?}",
            bilan.non_repris
        );
        assert!(!bilan.non_repris[0].contains("cf-secret"));
        assert_eq!(fs::read_to_string(&fichier).unwrap(), journal);
        let operations = format!("{:?}", journal::lire(&dossier));
        assert!(!operations.contains("cf-secret"), "{operations}");
    }

    #[test]
    fn un_secret_trop_court_n_est_pas_cherche_dans_aria_log() {
        let config = serde_json::json!({
            "domaine": "a.exemple.org",
            "phraseSauvegardes": bloc("court"),
        })
        .to_string();
        let (_temp, dossier) = ancien_dossier(&config);
        fs::write(
            dossier.racine().join("aria.log"),
            "un texte court qui parle de court",
        )
        .unwrap();
        let bilan = reprendre(&dossier, &AncienneImitation, &NOUVELLE)
            .unwrap()
            .unwrap();
        assert!(bilan.non_repris.is_empty(), "{:?}", bilan.non_repris);
    }

    #[test]
    fn le_journal_dit_la_reprise_sans_secret() {
        let (_temp, dossier) = ancien_dossier(&config_complete());
        reprendre(&dossier, &AncienneImitation, &NOUVELLE).unwrap();
        let operations = journal::lire(&dossier);
        assert!(operations.iter().any(|o| o.genre == "reprise"), "{operations:?}");
    }

    #[test]
    fn le_diagnostic_sans_arguments_ou_avec_un_autre_laisse_l_appli_demarrer() {
        let identite = Identite {
            nom: "Vault",
            promesse: "essai",
            version: "0.0.0",
            en_fond: true,
        };
        assert_eq!(diagnostic(Vec::<OsString>::new(), identite), None);
        assert_eq!(diagnostic([OsString::from("--silencieux")], identite), None);
        assert_eq!(diagnostic([OsString::from(ARGUMENT)], identite), Some(2));
        assert_eq!(
            diagnostic([OsString::from(ARGUMENT), OsString::from("seul")], identite),
            Some(2)
        );
    }

    /// La reprise avec la vraie DPAPI : des blocs chiffrés comme la 0.8.x, relus puis rechiffrés par le socle.
    #[cfg(windows)]
    mod dpapi {
        use super::super::dpapi_ancien::DpapiAncien;
        use super::*;
        use aria_coeur::secrets::Dpapi;
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;

        fn bloc_reel(clair: &str) -> String {
            STANDARD.encode(DpapiAncien.proteger(clair.as_bytes()).unwrap())
        }

        #[test]
        fn des_secrets_de_la_0_8_passent_a_la_dpapi_du_socle() {
            let nom = "des_secrets_de_la_0_8_passent_a_la_dpapi_du_socle";
            crate::essais::avec_l_identite_de_l_appli(module_path!(), nom, || {
                let temp = tempfile::tempdir().unwrap();
                let r = temp.path();
                fs::create_dir_all(r.join("data")).unwrap();
                fs::write(r.join("data").join("db.sqlite3"), "base").unwrap();
                let config = json!({
                    "domaine": "coffre.exemple.org",
                    "jetonDuckDNS": bloc_reel("jeton-duck-reel"),
                    "phraseSauvegardes": bloc_reel("phrase réelle é"),
                })
                .to_string();
                fs::write(r.join("config.json"), config).unwrap();
                let dossier = Dossier::a(r);

                let bilan = reprendre(&dossier, &DpapiAncien, &Dpapi).unwrap().unwrap();
                assert!(bilan.non_repris.is_empty(), "{:?}", bilan.non_repris);
                let coffre = Coffre::du_dossier(&dossier, &Dpapi);
                assert_eq!(
                    coffre.lire("dns-identifiants").unwrap().as_deref(),
                    Some(r#"{"jeton":"jeton-duck-reel"}"#)
                );
                assert_eq!(
                    coffre.lire("phrase-sauvegardes").unwrap().as_deref(),
                    Some("phrase réelle é")
                );
                // Le fichier de secrets n'est plus lisible à l'ancienne : il est bien sous la protection du socle.
                let fichier = fs::read(dossier.secrets().join("phrase-sauvegardes.dpapi")).unwrap();
                assert!(DpapiAncien.deproteger(&fichier).is_err());
            });
        }
    }
}
