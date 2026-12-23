//! Les sauvegardes du coffre Vaultwarden (son dossier `data`) : créer, vérifier, lister, purger, restaurer, importer.
//!
//! Une sauvegarde est un zip horodaté qui ne garde que l'essentiel : la base SQLite (avec ses fichiers `-wal` et
//! `-shm`), les clés du serveur, les pièces jointes, les Sends et `config.json`. Le cache d'icônes, les fichiers
//! temporaires et les journaux restent de côté.
//!
//! **Une restauration ne supprime jamais rien** : le coffre en place est renommé `data.avant-restauration-<date>` avant
//! que la sauvegarde prenne sa place. Si l'appli est coupée en plein remplacement, [`reparer`] termine le travail au
//! lancement suivant.
//!
//! En option, la sauvegarde est chiffrée par une phrase de passe (voir [`chiffre`], au format de la 0.8.x) :
//! `aria-vault-<date>.zip.chiffre`. Le zip en clair n'existe alors que le temps de la copie, **dans le dossier de
//! l'appli** (jamais dans le dossier des sauvegardes, que OneDrive peut synchroniser, ni dans `%TEMP%`).
//!
//! Les noms portent l'heure **locale** (`aria-vault-2026-10-12_213000.zip`), comme ceux de la 0.8.x : les anciennes
//! sauvegardes se listent et se restaurent telles quelles.
//!
//! Vaultwarden doit être arrêté pendant une création ou un remplacement : sa base serait copiée en plein travail.

pub mod chiffre;

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use chiffre::{ErreurChiffre, MAGIE_SAUVEGARDE};

pub const PREFIXE: &str = "aria-vault-";
pub const EXTENSION: &str = ".zip";
pub const EXTENSION_CHIFFREE: &str = ".zip.chiffre";
/// Les sauvegardes que la rotation garde.
pub const GARDER: usize = 10;

const MANIFESTE: &str = "aria-vault.json";
/// La base du coffre : sans elle, il n'y a rien à sauvegarder.
pub const BASE: &str = "db.sqlite3";

/// Ce qui est sauvegardé, relativement au dossier `data`.
const FICHIERS: [&str; 4] = ["db.sqlite3", "db.sqlite3-wal", "db.sqlite3-shm", "config.json"];
/// Les fichiers dont le nom commence ainsi (`rsa_key.pem`, et les anciennes `rsa_key.der`, `rsa_key.pub.*`).
const PREFIXES_DE_FICHIERS: [&str; 1] = ["rsa_key"];
const DOSSIERS: [&str; 2] = ["attachments", "sends"];

/// Pourquoi une opération sur les sauvegardes a échoué. Les messages sont ceux que l'utilisateur lit.
#[derive(Debug, thiserror::Error)]
pub enum ErreurSauvegarde {
    #[error("aucun coffre ici : db.sqlite3 introuvable")]
    PasDeCoffre,
    #[error("c'est déjà le dossier du coffre actuel")]
    DejaLeCoffre,
    #[error("{0}")]
    Chiffre(#[from] ErreurChiffre),
    #[error("archive illisible : {0}")]
    Archive(String),
    #[error("chemin refusé dans l'archive : {0}")]
    CheminRefuse(String),
    #[error("ce n'est pas une sauvegarde de coffre : db.sqlite3 absent")]
    SansBase,
    #[error("ce n'est pas une sauvegarde chiffrée d'Aria Vault")]
    PasChiffree,
    #[error("sauvegarde illisible après écriture : {0}")]
    IllisibleApresEcriture(String),
    #[error("{contexte} : {cause}")]
    Es { contexte: String, cause: String },
}

type Resultat<T> = Result<T, ErreurSauvegarde>;

fn es(contexte: impl Into<String>, cause: &io::Error) -> ErreurSauvegarde {
    ErreurSauvegarde::Es {
        contexte: contexte.into(),
        cause: cause.to_string(),
    }
}

fn archive_illisible(cause: &impl std::fmt::Display) -> ErreurSauvegarde {
    ErreurSauvegarde::Archive(cause.to_string())
}

/// Une sauvegarde, telle que la page la montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub nom: String,
    #[serde(skip)]
    pub chemin: PathBuf,
    /// Sa date, à l'heure locale, sans fuseau : `2026-10-12T21:30:00`. Un navigateur la lit comme une heure locale.
    pub date: String,
    pub taille: u64,
    pub chiffree: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// L'heure et les noms
// ---------------------------------------------------------------------------------------------------------------

/// L'heure locale, sans fuseau ; l'heure UTC si Windows ne donne pas son décalage.
pub fn maintenant_locale() -> PrimitiveDateTime {
    let maintenant = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    PrimitiveDateTime::new(maintenant.date(), maintenant.time())
}

fn formater(date: PrimitiveDateTime, forme: &[time::format_description::BorrowedFormatItem<'_>]) -> String {
    // Une date valide se met toujours en forme ; le repli n'arrive pas.
    date.format(forme).unwrap_or_default()
}

/// Le nom d'une sauvegarde faite à `date`.
pub fn nom_de_la_sauvegarde(date: PrimitiveDateTime, chiffree: bool) -> String {
    let horodatage = formater(
        date,
        format_description!("[year]-[month]-[day]_[hour][minute][second]"),
    );
    let extension = if chiffree { EXTENSION_CHIFFREE } else { EXTENSION };
    format!("{PREFIXE}{horodatage}{extension}")
}

/// Une date à la façon d'un navigateur : `2026-10-12T21:30:00`.
pub fn date_iso(date: PrimitiveDateTime) -> String {
    formater(
        date,
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]"),
    )
}

/// Le nom désigne-t-il une sauvegarde chiffrée ?
pub fn est_chiffree(nom: &str) -> bool {
    nom.ends_with(EXTENSION_CHIFFREE)
}

/// La date écrite dans le nom d'une sauvegarde (`aria-vault-2026-10-12_213000.zip`, ou `.zip.chiffre`), ou rien si ce
/// n'est pas le nom d'une sauvegarde d'Aria.
pub fn date_du_nom(nom: &str) -> Option<PrimitiveDateTime> {
    // Un nom, jamais un chemin : `..\x` ou `a/b` ne sont pas des sauvegardes.
    if nom.contains(['/', '\\']) {
        return None;
    }
    let reste = nom.strip_prefix(PREFIXE)?;
    let horodatage = reste
        .strip_suffix(EXTENSION_CHIFFREE)
        .or_else(|| reste.strip_suffix(EXTENSION))?;
    // Strict : 17 caractères, des chiffres aux places des chiffres (pas de signe, pas d'espace).
    let octets = horodatage.as_bytes();
    let forme_ok = octets.len() == 17
        && octets.iter().enumerate().all(|(i, o)| match i {
            4 | 7 => *o == b'-',
            10 => *o == b'_',
            _ => o.is_ascii_digit(),
        });
    if !forme_ok {
        return None;
    }
    PrimitiveDateTime::parse(
        horodatage,
        format_description!("[year]-[month]-[day]_[hour][minute][second]"),
    )
    .ok()
}

// ---------------------------------------------------------------------------------------------------------------
// Ce qu'on sauvegarde
// ---------------------------------------------------------------------------------------------------------------

/// Les fichiers à copier (chemins relatifs à `donnees`, séparateur `/`), triés.
fn a_sauvegarder(donnees: &Path) -> Resultat<Vec<String>> {
    let mut sortie = Vec::new();
    let est_un_fichier = |chemin: &Path| chemin.symlink_metadata().is_ok_and(|m| m.file_type().is_file());
    for nom in FICHIERS {
        if est_un_fichier(&donnees.join(nom)) {
            sortie.push(nom.to_owned());
        }
    }
    if let Ok(entrees) = fs::read_dir(donnees) {
        for entree in entrees.flatten() {
            let nom = entree.file_name().to_string_lossy().into_owned();
            if PREFIXES_DE_FICHIERS.iter().any(|p| nom.starts_with(p)) && est_un_fichier(&entree.path()) {
                sortie.push(nom);
            }
        }
    }
    for dossier in DOSSIERS {
        parcourir(&donnees.join(dossier), dossier, &mut sortie)?;
    }
    sortie.sort();
    sortie.dedup();
    Ok(sortie)
}

/// Ajoute à `sortie` les fichiers ordinaires de `chemin`, en profondeur ; liens et fichiers spéciaux sont ignorés.
fn parcourir(chemin: &Path, relatif: &str, sortie: &mut Vec<String>) -> Resultat<()> {
    let entrees = match fs::read_dir(chemin) {
        Ok(entrees) => entrees,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(es(chemin.display().to_string(), &e)),
    };
    for entree in entrees {
        let entree = entree.map_err(|e| es(chemin.display().to_string(), &e))?;
        let type_de_fichier = entree
            .file_type()
            .map_err(|e| es(entree.path().display().to_string(), &e))?;
        let nom = format!("{relatif}/{}", entree.file_name().to_string_lossy());
        if type_de_fichier.is_dir() {
            parcourir(&entree.path(), &nom, sortie)?;
        } else if type_de_fichier.is_file() {
            sortie.push(nom);
        }
    }
    Ok(())
}

/// Un fichier qui s'efface tout seul, sauf si on le garde : le ménage d'une opération qui échoue en route.
struct Menage {
    chemin: PathBuf,
    garde: bool,
}

impl Menage {
    fn new(chemin: &Path) -> Self {
        Self {
            chemin: chemin.to_path_buf(),
            garde: false,
        }
    }
}

impl Drop for Menage {
    fn drop(&mut self) {
        if !self.garde {
            // Un fichier de travail qu'on n'arrive pas à effacer sera repris au prochain passage ; rien à dire de plus.
            let _ = fs::remove_file(&self.chemin);
        }
    }
}

/// Un nom d'archive qu'on accepte d'écrire sur le disque : ni vide, ni absolu, ni `..`, ni lecteur, ni nom réservé de
/// Windows, ni barre oblique inverse.
fn chemin_sur(nom: &str) -> bool {
    const RESERVES: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if nom.is_empty() || nom.contains(['\\', ':', '\0']) || nom.starts_with('/') {
        return false;
    }
    nom.trim_end_matches('/').split('/').all(|composant| {
        let racine = composant.split('.').next().unwrap_or_default().to_uppercase();
        !composant.is_empty()
            && composant != "."
            && composant != ".."
            && !composant.ends_with([' ', '.'])
            && !RESERVES.contains(&racine.as_str())
            && !composant
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Créer, vérifier
// ---------------------------------------------------------------------------------------------------------------

/// Sauvegarde `donnees` dans `dest`, chiffrée par `phrase` si elle est donnée. Vaultwarden doit être arrêté.
///
/// # Errors
/// Pas de coffre, phrase trop courte, copie impossible, ou sauvegarde qui ne se relit pas après écriture : rien n'est
/// alors gardé.
pub fn creer(
    donnees: &Path,
    dest: &Path,
    maintenant: PrimitiveDateTime,
    phrase: Option<&str>,
) -> Resultat<Info> {
    if !donnees.join(BASE).is_file() {
        return Err(ErreurSauvegarde::PasDeCoffre);
    }
    if let Some(phrase) = phrase {
        chiffre::verifier_la_phrase(phrase)?;
    }
    let elements = a_sauvegarder(donnees)?;
    fs::create_dir_all(dest).map_err(|e| es(dest.display().to_string(), &e))?;

    let chiffree = phrase.is_some();
    let nom = nom_de_la_sauvegarde(maintenant, chiffree);
    let finale = dest.join(&nom);
    let temporaire = dest.join(format!("{nom}.tmp"));
    let mut menage_temporaire = Menage::new(&temporaire);
    let zip_en_clair = if chiffree {
        zip_en_clair_du_chiffrement(donnees)
    } else {
        temporaire.clone()
    };
    let _menage_du_clair = chiffree.then(|| Menage::new(&zip_en_clair));
    ecrire_le_zip(&zip_en_clair, donnees, &elements, maintenant)?;
    // Relue intégralement (CRC de chaque fichier) avant d'être considérée valide.
    verifier_le_zip(&zip_en_clair).map_err(|e| ErreurSauvegarde::IllisibleApresEcriture(e.to_string()))?;
    if let Some(phrase) = phrase {
        chiffrer_le_fichier(&zip_en_clair, &temporaire, phrase)?;
        // Déchiffrée entièrement une fois : chaque bloc est authentifié.
        dechiffrer_le_fichier(&temporaire, &mut io::sink(), phrase)
            .map_err(|e| ErreurSauvegarde::IllisibleApresEcriture(e.to_string()))?;
    }
    fs::rename(&temporaire, &finale).map_err(|e| es(format!("écriture de {nom}"), &e))?;
    menage_temporaire.garde = true;
    let taille = fs::metadata(&finale).map_err(|e| es(nom.clone(), &e))?.len();
    Ok(Info {
        nom,
        chemin: finale,
        date: date_iso(maintenant),
        taille,
        chiffree,
    })
}

/// Où le zip en clair d'une sauvegarde chiffrée vit le temps de sa copie : dans le dossier de l'appli, à côté du coffre.
/// **Jamais dans le dossier des sauvegardes** (que OneDrive peut synchroniser) **ni dans `%TEMP%`**.
fn zip_en_clair_du_chiffrement(donnees: &Path) -> PathBuf {
    // Un coffre sans parent (la racine d'un lecteur) n'existe pas en vrai ; le dossier courant est le repli.
    donnees
        .parent()
        .unwrap_or(Path::new("."))
        .join("sauvegarde-en-cours.zip")
}

fn ecrire_le_zip(
    chemin: &Path,
    donnees: &Path,
    elements: &[String],
    maintenant: PrimitiveDateTime,
) -> Resultat<()> {
    let fichier = File::create(chemin).map_err(|e| es(chemin.display().to_string(), &e))?;
    let mut zip = ZipWriter::new(BufWriter::new(fichier));
    for relatif in elements {
        let source = donnees.join(relatif);
        let mut entree = File::open(&source).map_err(|e| es(relatif.clone(), &e))?;
        let taille = entree.metadata().map_err(|e| es(relatif.clone(), &e))?.len();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(taille >= u64::from(u32::MAX));
        zip.start_file(relatif.as_str(), options)
            .map_err(|e| ErreurSauvegarde::Archive(format!("{relatif} : {e}")))?;
        io::copy(&mut entree, &mut zip).map_err(|e| es(relatif.clone(), &e))?;
    }
    let manifeste = serde_json::json!({
        "format": "aria-vault-sauvegarde",
        "version": 1,
        "date": date_iso(maintenant),
        "fichiers": elements.len(),
    });
    zip.start_file(
        MANIFESTE,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| archive_illisible(&e))?;
    zip.write_all(manifeste.to_string().as_bytes())
        .map_err(|e| es(MANIFESTE, &e))?;
    let mut sortie = zip.finish().map_err(|e| archive_illisible(&e))?;
    sortie.flush().map_err(|e| es(chemin.display().to_string(), &e))?;
    let fichier = sortie
        .into_inner()
        .map_err(|e| es(chemin.display().to_string(), e.error()))?;
    fichier
        .sync_all()
        .map_err(|e| es(chemin.display().to_string(), &e))
}

fn chiffrer_le_fichier(source: &Path, destination: &Path, phrase: &str) -> Resultat<()> {
    let mut entree = BufReader::new(File::open(source).map_err(|e| es(source.display().to_string(), &e))?);
    let sortie = File::create(destination).map_err(|e| es(destination.display().to_string(), &e))?;
    let mut sortie = BufWriter::new(sortie);
    chiffre::chiffrer(&mut sortie, &mut entree, phrase, MAGIE_SAUVEGARDE)?;
    sortie
        .flush()
        .map_err(|e| es(destination.display().to_string(), &e))?;
    let fichier = sortie
        .into_inner()
        .map_err(|e| es(destination.display().to_string(), e.error()))?;
    fichier
        .sync_all()
        .map_err(|e| es(destination.display().to_string(), &e))
}

fn dechiffrer_le_fichier(source: &Path, destination: &mut impl Write, phrase: &str) -> Resultat<()> {
    let mut entree = BufReader::new(File::open(source).map_err(|e| es(source.display().to_string(), &e))?);
    match chiffre::dechiffrer(destination, &mut entree, phrase, MAGIE_SAUVEGARDE) {
        Err(ErreurChiffre::Format) => Err(ErreurSauvegarde::PasChiffree),
        autre => autre.map_err(Into::into),
    }
}

/// Déchiffre une sauvegarde dans un zip temporaire de `travail`, qui s'effacera tout seul.
fn dechiffrer_vers(archive: &Path, travail: &Path, phrase: &str) -> Resultat<(PathBuf, Menage)> {
    fs::create_dir_all(travail).map_err(|e| es(travail.display().to_string(), &e))?;
    let chemin = travail.join("restauration-en-cours.zip");
    let menage = Menage::new(&chemin);
    let mut sortie = BufWriter::new(File::create(&chemin).map_err(|e| es(chemin.display().to_string(), &e))?);
    dechiffrer_le_fichier(archive, &mut sortie, phrase)?;
    sortie.flush().map_err(|e| es(chemin.display().to_string(), &e))?;
    Ok((chemin, menage))
}

/// Relit toute l'archive : chemins sûrs, base présente, CRC corrects. Une sauvegarde chiffrée est d'abord déchiffrée
/// avec `phrase`, dans `travail`.
///
/// # Errors
/// Archive illisible, chemin refusé, base absente, phrase incorrecte.
pub fn verifier(chemin: &Path, phrase: Option<&str>, travail: &Path) -> Resultat<()> {
    let nom = chemin
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if est_chiffree(&nom) {
        let (clair, _menage) = dechiffrer_vers(chemin, travail, phrase.unwrap_or_default())?;
        return verifier_le_zip(&clair);
    }
    verifier_le_zip(chemin)
}

fn verifier_le_zip(chemin: &Path) -> Resultat<()> {
    let fichier = File::open(chemin).map_err(|e| es(chemin.display().to_string(), &e))?;
    let mut archive = ZipArchive::new(BufReader::new(fichier)).map_err(|e| archive_illisible(&e))?;
    let mut a_la_base = false;
    for i in 0..archive.len() {
        let mut entree = archive.by_index(i).map_err(|e| archive_illisible(&e))?;
        let nom = entree.name().map_err(|e| archive_illisible(&e))?.into_owned();
        if !chemin_sur(&nom) {
            return Err(ErreurSauvegarde::CheminRefuse(nom));
        }
        if nom == BASE {
            a_la_base = true;
        }
        if entree.is_dir() {
            continue;
        }
        // Le lecteur vérifie le CRC en fin de flux : lire jusqu'au bout, c'est le contrôler.
        io::copy(&mut entree, &mut io::sink())
            .map_err(|e| ErreurSauvegarde::Archive(format!("{nom} : {e}")))?;
    }
    if a_la_base {
        Ok(())
    } else {
        Err(ErreurSauvegarde::SansBase)
    }
}

/// Copie ce qui se sauvegarde dans un dossier neuf à côté de `donnees`, `data.<motif>-<date>`, qu'on reprend comme un
/// ancien dossier `data` ([`importer`]). Vaultwarden doit être arrêté. Rien n'est jamais supprimé de ces copies.
///
/// # Errors
/// Pas de coffre, ou copie impossible : aucun dossier incomplet ne reste.
pub fn mettre_de_cote(donnees: &Path, motif: &str, maintenant: PrimitiveDateTime) -> Resultat<PathBuf> {
    if !donnees.join(BASE).is_file() {
        return Err(ErreurSauvegarde::PasDeCoffre);
    }
    let elements = a_sauvegarder(donnees)?;
    let horodatage = formater(
        maintenant,
        format_description!("[year]-[month]-[day]_[hour][minute][second]"),
    );
    let finale = voisin(donnees, &format!(".{motif}-{horodatage}"));
    let tmp = voisin(donnees, ".copie-en-cours");
    fs::remove_dir_all(&tmp)
        .or_else(ignorer_l_absence)
        .map_err(|e| es(tmp.display().to_string(), &e))?;
    for relatif in &elements {
        if let Err(erreur) = copier(&donnees.join(relatif), &tmp.join(relatif)) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(es(relatif.clone(), &erreur));
        }
    }
    fs::rename(&tmp, &finale).map_err(|e| es(finale.display().to_string(), &e))?;
    Ok(finale)
}

// ---------------------------------------------------------------------------------------------------------------
// Lister, purger
// ---------------------------------------------------------------------------------------------------------------

/// Les sauvegardes de `dest`, de la plus récente à la plus ancienne. Un dossier absent n'a pas de sauvegarde.
///
/// # Errors
/// Le dossier existe mais ne se lit pas.
pub fn lister(dest: &Path) -> Resultat<Vec<Info>> {
    let entrees = match fs::read_dir(dest) {
        Ok(entrees) => entrees,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(es(dest.display().to_string(), &e)),
    };
    let mut sortie: Vec<(PrimitiveDateTime, Info)> = Vec::new();
    for entree in entrees.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        let Some(date) = date_du_nom(&nom) else {
            continue;
        };
        let Ok(meta) = entree.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        sortie.push((
            date,
            Info {
                chiffree: est_chiffree(&nom),
                chemin: entree.path(),
                date: date_iso(date),
                taille: meta.len(),
                nom,
            },
        ));
    }
    sortie.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nom.cmp(&b.1.nom)));
    Ok(sortie.into_iter().map(|(_, info)| info).collect())
}

/// Ne garde que les `garder` sauvegardes les plus récentes de `dest` ; rend les noms de celles qui sont supprimées.
/// Seuls les fichiers nommés par Aria sont concernés.
///
/// # Errors
/// Une suppression échoue : les noms déjà supprimés ne sont pas rendus, le prochain passage reprendra.
pub fn purger(dest: &Path, garder: usize) -> Resultat<Vec<String>> {
    let liste = lister(dest)?;
    let mut supprimees = Vec::new();
    for sauvegarde in liste.into_iter().skip(garder) {
        fs::remove_file(&sauvegarde.chemin).map_err(|e| es(sauvegarde.nom.clone(), &e))?;
        supprimees.push(sauvegarde.nom);
    }
    Ok(supprimees)
}

// ---------------------------------------------------------------------------------------------------------------
// Restaurer, importer, réparer
// ---------------------------------------------------------------------------------------------------------------

/// Le dossier voisin de `donnees` qui porte un suffixe : `data.restauration`, `data.avant-restauration-<date>`.
fn voisin(donnees: &Path, suffixe: &str) -> PathBuf {
    let mut nom = donnees
        .file_name()
        .map(std::ffi::OsString::from)
        .unwrap_or_default();
    nom.push(suffixe);
    donnees.with_file_name(nom)
}

/// Remplace le coffre par le contenu de l'archive (déchiffrée avec `phrase` si besoin). Vaultwarden doit être arrêté.
/// Rend le dossier où l'ancien coffre a été mis de côté, s'il y en avait un.
///
/// # Errors
/// Archive illisible ou dangereuse, phrase incorrecte, remplacement impossible : le coffre en place n'est alors pas
/// touché.
pub fn restaurer(
    archive: &Path,
    donnees: &Path,
    maintenant: PrimitiveDateTime,
    phrase: Option<&str>,
) -> Resultat<Option<PathBuf>> {
    let travail = donnees.parent().ok_or(ErreurSauvegarde::PasDeCoffre)?;
    let nom = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (zip, _menage) = if est_chiffree(&nom) {
        let (clair, menage) = dechiffrer_vers(archive, travail, phrase.unwrap_or_default())?;
        (clair, Some(menage))
    } else {
        (archive.to_path_buf(), None)
    };
    verifier_le_zip(&zip)?;
    let tmp = voisin(donnees, ".restauration");
    fs::remove_dir_all(&tmp)
        .or_else(ignorer_l_absence)
        .map_err(|e| es(tmp.display().to_string(), &e))?;
    if let Err(erreur) = extraire(&zip, &tmp) {
        // Ce qui a été extrait ne vaut rien : on l'efface, le coffre en place n'a pas bougé.
        let _ = fs::remove_dir_all(&tmp);
        return Err(erreur);
    }
    remplacer(&tmp, donnees, maintenant)
}

/// Remplace le coffre par un autre dossier `data` (par exemple l'ancien `C:\Vaultwarden\data`). Seuls les éléments utiles
/// sont copiés. Vaultwarden doit être arrêté.
///
/// # Errors
/// Pas de coffre dans la source, c'est le coffre actuel, copie ou remplacement impossibles.
pub fn importer(source: &Path, donnees: &Path, maintenant: PrimitiveDateTime) -> Resultat<Option<PathBuf>> {
    let absolu = |p: &Path| std::path::absolute(p).map_err(|e| es(p.display().to_string(), &e));
    let (src, dst) = (absolu(source)?, absolu(donnees)?);
    if src.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
        == dst.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
    {
        return Err(ErreurSauvegarde::DejaLeCoffre);
    }
    if !source.join(BASE).is_file() {
        return Err(ErreurSauvegarde::PasDeCoffre);
    }
    let elements = a_sauvegarder(source)?;
    let tmp = voisin(donnees, ".restauration");
    fs::remove_dir_all(&tmp)
        .or_else(ignorer_l_absence)
        .map_err(|e| es(tmp.display().to_string(), &e))?;
    for relatif in &elements {
        if let Err(erreur) = copier(&source.join(relatif), &tmp.join(relatif)) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(es(relatif.clone(), &erreur));
        }
    }
    remplacer(&tmp, donnees, maintenant)
}

fn ignorer_l_absence(erreur: io::Error) -> io::Result<()> {
    if erreur.kind() == io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(erreur)
    }
}

/// Met le coffre actuel de côté puis installe `tmp` à sa place.
fn remplacer(tmp: &Path, donnees: &Path, maintenant: PrimitiveDateTime) -> Resultat<Option<PathBuf>> {
    let mut ancien = None;
    if donnees.exists() {
        let de_cote = voisin(
            donnees,
            &format!(
                ".avant-restauration-{}",
                formater(
                    maintenant,
                    format_description!("[year]-[month]-[day]_[hour][minute][second]")
                )
            ),
        );
        if let Err(e) = fs::rename(donnees, &de_cote) {
            let _ = fs::remove_dir_all(tmp);
            return Err(es(
                "impossible de mettre le coffre actuel de côté (un fichier est-il ouvert ?)",
                &e,
            ));
        }
        ancien = Some(de_cote);
    }
    if let Err(e) = fs::rename(tmp, donnees) {
        if let Some(de_cote) = &ancien {
            // On remet l'ancien coffre en place.
            let _ = fs::rename(de_cote, donnees);
        }
        let _ = fs::remove_dir_all(tmp);
        return Err(es("installation du coffre restauré", &e));
    }
    Ok(ancien)
}

/// Termine ou annule un remplacement du coffre interrompu (coupure de courant, plantage) entre la mise de côté de
/// l'ancien coffre et l'installation du nouveau. À appeler au lancement, avant Vaultwarden. Rien n'est supprimé.
/// Rend ce qui a été réparé, ou rien s'il n'y avait rien à faire.
///
/// # Errors
/// Le dossier ne se lit pas, ou la réparation échoue.
pub fn reparer(donnees: &Path) -> Resultat<Option<String>> {
    match donnees.symlink_metadata() {
        Ok(_) => return Ok(None), // le coffre est en place
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(es(donnees.display().to_string(), &e)),
    }
    // 1. Le nouveau coffre était prêt (extraction ou copie terminée) : on l'installe.
    let tmp = voisin(donnees, ".restauration");
    if tmp.join(BASE).is_file() {
        fs::rename(&tmp, donnees).map_err(|e| es("restauration interrompue, reprise impossible", &e))?;
        return Ok(Some(
            "Restauration interrompue lors du dernier lancement : terminée".to_owned(),
        ));
    }
    // 2. Sinon, l'ancien coffre mis de côté le plus récent reprend sa place. Le format de la date se trie comme du texte.
    let motif = voisin(donnees, ".avant-restauration-");
    let (Some(parent), Some(debut)) = (
        motif.parent(),
        motif.file_name().map(|n| n.to_string_lossy().into_owned()),
    ) else {
        return Ok(None);
    };
    let mut ancien: Option<PathBuf> = None;
    if let Ok(entrees) = fs::read_dir(parent) {
        for entree in entrees.flatten() {
            let nom = entree.file_name().to_string_lossy().into_owned();
            let chemin = entree.path();
            if nom.starts_with(&debut)
                && chemin.join(BASE).is_file()
                && ancien.as_ref().is_none_or(|a| chemin > *a)
            {
                ancien = Some(chemin);
            }
        }
    }
    let Some(ancien) = ancien.filter(|_| tmp.exists()) else {
        // Pas de remplacement en cours : premier lancement, ou dossier retiré à la main.
        return Ok(None);
    };
    fs::rename(&ancien, donnees).map_err(|e| {
        es(
            "restauration interrompue, retour à l'ancien coffre impossible",
            &e,
        )
    })?;
    let nom = ancien
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Some(format!(
        "Restauration interrompue lors du dernier lancement : coffre précédent remis en place ({nom})"
    )))
}

fn extraire(archive: &Path, destination: &Path) -> Resultat<()> {
    let fichier = File::open(archive).map_err(|e| es(archive.display().to_string(), &e))?;
    let mut zip = ZipArchive::new(BufReader::new(fichier)).map_err(|e| archive_illisible(&e))?;
    for i in 0..zip.len() {
        let mut entree = zip.by_index(i).map_err(|e| archive_illisible(&e))?;
        let nom = entree.name().map_err(|e| archive_illisible(&e))?.into_owned();
        if nom == MANIFESTE || entree.is_dir() {
            continue;
        }
        if !chemin_sur(&nom) {
            return Err(ErreurSauvegarde::CheminRefuse(nom));
        }
        let cible = destination.join(&nom);
        if let Some(parent) = cible.parent() {
            fs::create_dir_all(parent).map_err(|e| es(parent.display().to_string(), &e))?;
        }
        let mut sortie = BufWriter::new(File::create(&cible).map_err(|e| es(nom.clone(), &e))?);
        io::copy(&mut entree, &mut sortie).map_err(|e| es(nom.clone(), &e))?;
        sortie.flush().map_err(|e| es(nom.clone(), &e))?;
    }
    Ok(())
}

/// Copie le contenu d'un fichier (sans les flux secondaires de Windows : la marque « téléchargé d'Internet » ne suit pas).
fn copier(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut entree = File::open(source)?;
    let mut sortie = File::create(destination)?;
    io::copy(&mut entree, &mut sortie)?;
    sortie.flush()?;
    sortie.sync_all()
}

#[cfg(test)]
mod tests;
