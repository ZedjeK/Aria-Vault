//! La copie de sécurité d'avant la reprise : `config.json`, `data\` (le coffre) et `certificats\`, rangés dans
//! `sauvegardes\reprise-<date>\`, avant que quoi que ce soit ne soit écrit.
//!
//! Pourquoi : la 0.9.0 lance un Vaultwarden plus récent que celui de la 0.8.x, dont les migrations de base ne se
//! défont pas. Revenir à la 0.8.x après un premier lancement, c'est remettre cette copie en place.
//!
//! Une base qui change pendant la copie (l'ancienne version tourne encore) donnerait une copie incohérente : la
//! vérification de fin refuse alors, plutôt que de laisser croire que la copie est sûre.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Erreur;

/// Les fichiers de la racine à copier.
const FICHIERS: [&str; 1] = ["config.json"];
/// Les dossiers de la racine à copier.
const DOSSIERS: [&str; 2] = ["data", "certificats"];
/// Ce que Vaultwarden refait tout seul, au premier niveau de `data\` : les icônes des sites et les fichiers
/// temporaires. Ils ne sont pas copiés.
const SANS_COPIE: [&str; 2] = ["icon_cache", "tmp"];

/// Un fichier copié, avec ce que la source en disait au moment de la copie.
struct FichierCopie {
    source: PathBuf,
    copie: PathBuf,
    taille: u64,
    modifie: Option<SystemTime>,
}

/// Une copie faite, à vérifier.
pub struct Copie {
    fichiers: Vec<FichierCopie>,
    /// Les liens et les fichiers spéciaux, jamais suivis, et les dossiers refaits tout seuls : non copiés.
    pub ignores: usize,
}

impl Copie {
    /// Le nombre de fichiers copiés.
    pub fn nombre(&self) -> usize {
        self.fichiers.len()
    }

    /// Le total des octets copiés.
    pub fn octets(&self) -> u64 {
        self.fichiers.iter().map(|f| f.taille).sum()
    }

    /// La copie est complète, et la source n'a pas bougé depuis : même taille des deux côtés, même date de
    /// modification de la source.
    ///
    /// # Errors
    /// Un fichier copié a une autre taille que sa source, ou la source a changé pendant la copie.
    pub fn verifier(&self) -> Result<(), Erreur> {
        for f in &self.fichiers {
            let copie = fs::metadata(&f.copie).map_err(|e| Erreur::fichier("lecture de", &f.copie, e))?;
            if copie.len() != f.taille {
                return Err(Erreur::CopieIncomplete(f.copie.clone()));
            }
            let source = fs::metadata(&f.source).map_err(|e| Erreur::fichier("lecture de", &f.source, e))?;
            if source.len() != f.taille || source.modified().ok() != f.modifie {
                return Err(Erreur::SourceChangee(f.source.clone()));
            }
        }
        Ok(())
    }
}

/// Copie ce qu'il faut garder de `racine` dans `destination`, qui ne doit pas exister encore.
///
/// # Errors
/// Une lecture ou une écriture échoue, ou `destination` existe déjà. Rien n'est supprimé, nulle part.
pub fn copier(racine: &Path, destination: &Path) -> Result<Copie, Erreur> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| Erreur::fichier("création de", parent, e))?;
    }
    // `create_dir` et non `create_dir_all` : une copie déjà là n'est jamais mélangée à une autre.
    fs::create_dir(destination).map_err(|e| Erreur::fichier("création de", destination, e))?;
    let mut copie = Copie {
        fichiers: Vec::new(),
        ignores: 0,
    };
    for nom in FICHIERS {
        let source = racine.join(nom);
        if source.is_file() {
            copier_fichier(&source, &destination.join(nom), &mut copie)?;
        }
    }
    for nom in DOSSIERS {
        let source = racine.join(nom);
        if source.is_dir() {
            let sans = if nom == "data" { &SANS_COPIE[..] } else { &[] };
            copier_arbre(&source, &destination.join(nom), sans, &mut copie)?;
        }
    }
    Ok(copie)
}

fn copier_fichier(source: &Path, copie: &Path, ensemble: &mut Copie) -> Result<(), Erreur> {
    let meta = fs::metadata(source).map_err(|e| Erreur::fichier("lecture de", source, e))?;
    fs::copy(source, copie).map_err(|e| Erreur::fichier("copie de", source, e))?;
    ensemble.fichiers.push(FichierCopie {
        source: source.to_path_buf(),
        copie: copie.to_path_buf(),
        taille: meta.len(),
        modifie: meta.modified().ok(),
    });
    Ok(())
}

/// Copie un dossier et ce qu'il contient. Les liens ne sont pas suivis : on ne sort jamais du dossier copié.
fn copier_arbre(de: &Path, vers: &Path, sans: &[&str], ensemble: &mut Copie) -> Result<(), Erreur> {
    fs::create_dir_all(vers).map_err(|e| Erreur::fichier("création de", vers, e))?;
    let entrees = fs::read_dir(de).map_err(|e| Erreur::fichier("lecture de", de, e))?;
    for entree in entrees {
        let entree = entree.map_err(|e| Erreur::fichier("lecture de", de, e))?;
        let nom = entree.file_name();
        let genre = entree
            .file_type()
            .map_err(|e| Erreur::fichier("lecture de", entree.path(), e))?;
        if sans.iter().any(|s| nom.to_str() == Some(s)) {
            ensemble.ignores += 1;
        } else if genre.is_dir() {
            copier_arbre(&entree.path(), &vers.join(&nom), &[], ensemble)?;
        } else if genre.is_file() {
            copier_fichier(&entree.path(), &vers.join(&nom), ensemble)?;
        } else {
            ensemble.ignores += 1;
        }
    }
    Ok(())
}

/// Vrai si une erreur d'écriture vient d'un fichier déjà là ; pour les tests.
#[cfg(test)]
fn existe_deja(e: &Erreur) -> bool {
    matches!(e, Erreur::Fichier { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn racine() -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let r = temp.path();
        fs::create_dir_all(r.join("data").join("attachments").join("a")).unwrap();
        fs::create_dir_all(r.join("data").join("icon_cache")).unwrap();
        fs::create_dir_all(r.join("data").join("tmp")).unwrap();
        fs::create_dir_all(r.join("certificats").join("acme")).unwrap();
        fs::create_dir_all(r.join("sauvegardes")).unwrap();
        fs::write(r.join("config.json"), "{}").unwrap();
        fs::write(r.join("aria.log"), "journal de la 0.8").unwrap();
        fs::write(r.join("data").join("db.sqlite3"), vec![7u8; 4096]).unwrap();
        fs::write(r.join("data").join("db.sqlite3-wal"), vec![9u8; 100]).unwrap();
        fs::write(r.join("data").join("rsa_key.pem"), "cle").unwrap();
        fs::write(r.join("data").join("attachments").join("a").join("piece"), "pj").unwrap();
        fs::write(r.join("data").join("icon_cache").join("site.png"), "icone").unwrap();
        fs::write(r.join("data").join("tmp").join("x"), "t").unwrap();
        fs::write(r.join("certificats").join("acme").join("c.key"), "pem").unwrap();
        temp
    }

    #[test]
    fn la_copie_garde_le_coffre_les_certificats_et_la_config() {
        let temp = racine();
        let r = temp.path();
        let dest = r.join("sauvegardes").join("reprise-1");
        let copie = copier(r, &dest).unwrap();
        copie.verifier().unwrap();
        for relatif in [
            "config.json",
            "data/db.sqlite3",
            "data/db.sqlite3-wal",
            "data/rsa_key.pem",
            "data/attachments/a/piece",
            "certificats/acme/c.key",
        ] {
            assert_eq!(
                fs::read(dest.join(relatif)).unwrap(),
                fs::read(r.join(relatif)).unwrap(),
                "{relatif}"
            );
        }
        assert_eq!(copie.nombre(), 6);
        assert_eq!(copie.octets(), 2 + 4096 + 100 + 3 + 2 + 3);
    }

    #[test]
    fn les_icones_et_les_temporaires_ne_sont_pas_copies_ni_le_reste_de_la_racine() {
        let temp = racine();
        let r = temp.path();
        let dest = r.join("sauvegardes").join("reprise-1");
        let copie = copier(r, &dest).unwrap();
        assert!(!dest.join("data").join("icon_cache").exists());
        assert!(!dest.join("data").join("tmp").exists());
        assert!(!dest.join("aria.log").exists());
        assert_eq!(copie.ignores, 2);
    }

    #[test]
    fn la_source_n_est_jamais_modifiee() {
        let temp = racine();
        let r = temp.path();
        let avant = fs::read(r.join("data").join("db.sqlite3")).unwrap();
        copier(r, &r.join("sauvegardes").join("reprise-1")).unwrap();
        assert_eq!(fs::read(r.join("data").join("db.sqlite3")).unwrap(), avant);
        assert!(r.join("data").join("icon_cache").join("site.png").is_file());
    }

    #[test]
    fn une_base_qui_change_pendant_la_copie_est_detectee() {
        let temp = racine();
        let r = temp.path();
        let copie = copier(r, &r.join("sauvegardes").join("reprise-1")).unwrap();
        // L'ancienne version écrit encore : le journal de la base grossit.
        fs::write(r.join("data").join("db.sqlite3-wal"), vec![9u8; 200]).unwrap();
        assert!(matches!(copie.verifier(), Err(Erreur::SourceChangee(_))));
    }

    #[test]
    fn une_copie_tronquee_est_detectee() {
        let temp = racine();
        let r = temp.path();
        let dest = r.join("sauvegardes").join("reprise-1");
        let copie = copier(r, &dest).unwrap();
        fs::write(dest.join("data").join("db.sqlite3"), b"tronque").unwrap();
        assert!(matches!(copie.verifier(), Err(Erreur::CopieIncomplete(_))));
    }

    #[test]
    fn une_copie_deja_la_n_est_jamais_melangee() {
        let temp = racine();
        let r = temp.path();
        let dest = r.join("sauvegardes").join("reprise-1");
        copier(r, &dest).unwrap();
        let erreur = copier(r, &dest).err().unwrap();
        assert!(existe_deja(&erreur), "{erreur}");
    }

    #[test]
    fn sans_coffre_ni_certificats_il_ne_reste_que_la_config() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("config.json"), "{}").unwrap();
        let dest = temp.path().join("sauvegardes").join("reprise-1");
        let copie = copier(temp.path(), &dest).unwrap();
        copie.verifier().unwrap();
        assert_eq!(copie.nombre(), 1);
    }
}
