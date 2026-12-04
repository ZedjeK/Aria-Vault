//! Sort Vaultwarden et son interface web de l'exe vers le disque, en vérifiant tout.
//!
//! Ce qui est sorti est toujours resorti : on ne lance jamais un fichier laissé sur le disque, qu'un autre programme
//! aurait pu changer entre deux lancements. Chaque sortie est contrôlée contre l'empreinte SHA-256 du relevé de
//! préparation, et ne remplace l'ancienne qu'une fois entière (fichier ou dossier temporaire, puis renommage).

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tar::{Archive, EntryType};

use super::{Erreur, hexa};

/// Le nom de l'exe de Vaultwarden, une fois sorti.
pub const EXE: &str = "vaultwarden.exe";
/// Le dossier de l'interface web, une fois sortie, et le dossier racine de son archive.
pub const DOSSIER_INTERFACE: &str = "web-vault";

/// Taille maximale de ce qui sort de l'exe de Vaultwarden (il pèse une soixantaine de Mo) : une archive piégée qui
/// se décompresse sans fin n'est pas allée plus loin.
const LIMITE_EXE: u64 = 512 * 1024 * 1024;
/// Taille maximale de l'interface web décompressée (une trentaine de Mo).
const LIMITE_INTERFACE: u64 = 256 * 1024 * 1024;

/// Les noms que Windows réserve à ses périphériques : jamais un nom de fichier venu d'une archive.
const RESERVES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Ce que l'exe embarque, et les empreintes que le relevé de préparation en donne.
pub struct Archives<'a> {
    /// `vaultwarden.exe` compressé en gzip.
    pub moteur_gz: &'a [u8],
    /// L'empreinte SHA-256 de `vaultwarden.exe` décompressé.
    pub sha256_exe: String,
    /// L'archive `.tar.gz` de l'interface web, telle que Vaultwarden la publie.
    pub interface_tgz: &'a [u8],
    /// L'empreinte SHA-256 de cette archive.
    pub sha256_interface: String,
}

/// Ce qui est sorti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extrait {
    /// L'exe de Vaultwarden.
    pub exe: PathBuf,
    /// Son empreinte SHA-256, recalculée pendant la décompression.
    pub sha256_exe: String,
    /// Le dossier de l'interface web.
    pub interface: PathBuf,
    /// La version de l'interface web, si elle la donne (`version.json`).
    pub version_interface: Option<String>,
}

/// Sort Vaultwarden (`vaultwarden.exe`) et son interface web (`web-vault\`) dans `destination`.
///
/// # Errors
/// Une empreinte qui diffère, une archive abîmée ou qui contient autre chose que des fichiers et des dossiers de
/// `web-vault/`, un fichier verrouillé par une autre instance, ou une erreur du disque. En cas d'échec, l'ancien
/// fichier ou dossier n'est remplacé que si la sortie est entière et vérifiée.
pub fn extraire(destination: &Path, archives: &Archives<'_>) -> Result<Extrait, Erreur> {
    fs::create_dir_all(destination).map_err(|e| Erreur::fichier("création de", destination, e))?;
    let sha256_exe = sortir_exe(destination, archives)?;
    let interface = sortir_interface(destination, archives)?;
    let version_interface = lire_version(&interface);
    Ok(Extrait {
        exe: destination.join(EXE),
        sha256_exe,
        interface,
        version_interface,
    })
}

/// Ménage d'un fichier temporaire : l'échec est sans conséquence (le prochain lancement le réécrit).
fn effacer_fichier(chemin: &Path) {
    let _ = fs::remove_file(chemin);
}

/// Ménage d'un dossier temporaire : l'échec est sans conséquence (le prochain lancement le recrée).
fn effacer_dossier(chemin: &Path) {
    let _ = fs::remove_dir_all(chemin);
}

fn sortir_exe(destination: &Path, archives: &Archives<'_>) -> Result<String, Erreur> {
    let definitif = destination.join(EXE);
    let temporaire = destination.join(format!("{EXE}.tmp"));
    let obtenue =
        decompresser_exe(&temporaire, archives.moteur_gz).inspect_err(|_| effacer_fichier(&temporaire))?;
    if obtenue != archives.sha256_exe {
        effacer_fichier(&temporaire);
        return Err(Erreur::Empreinte {
            objet: EXE,
            attendue: archives.sha256_exe.clone(),
            obtenue,
        });
    }
    match fs::remove_file(&definitif) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            effacer_fichier(&temporaire);
            return Err(Erreur::Verrouille(definitif));
        }
        Err(e) => {
            effacer_fichier(&temporaire);
            return Err(Erreur::fichier("suppression de", definitif, e));
        }
    }
    fs::rename(&temporaire, &definitif).map_err(|e| {
        effacer_fichier(&temporaire);
        Erreur::fichier("renommage de", temporaire.clone(), e)
    })?;
    Ok(obtenue)
}

/// Décompresse `gz` dans `chemin` et rend l'empreinte SHA-256 de ce qui a été écrit. Le CRC de gzip est vérifié en
/// fin de flux : une archive abîmée échoue ici.
fn decompresser_exe(chemin: &Path, gz: &[u8]) -> Result<String, Erreur> {
    let fichier = File::create(chemin).map_err(|e| Erreur::fichier("création de", chemin, e))?;
    let mut sortie = BufWriter::new(fichier);
    let mut lecteur = GzDecoder::new(gz);
    let mut empreinte = Sha256::new();
    let mut tampon = vec![0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let lus = lecteur
            .read(&mut tampon)
            .map_err(|e| Erreur::Archive(format!("{EXE} : décompression impossible ({e})")))?;
        if lus == 0 {
            break;
        }
        total += lus as u64;
        if total > LIMITE_EXE {
            return Err(Erreur::Archive(format!(
                "{EXE} dépasse {LIMITE_EXE} octets décompressé"
            )));
        }
        let morceau = tampon.get(..lus).unwrap_or_default();
        empreinte.update(morceau);
        sortie
            .write_all(morceau)
            .map_err(|e| Erreur::fichier("écriture de", chemin, e))?;
    }
    sortie
        .flush()
        .map_err(|e| Erreur::fichier("écriture de", chemin, e))?;
    sortie
        .get_ref()
        .sync_all()
        .map_err(|e| Erreur::fichier("écriture de", chemin, e))?;
    Ok(hexa(&empreinte.finalize()))
}

fn sortir_interface(destination: &Path, archives: &Archives<'_>) -> Result<PathBuf, Erreur> {
    let obtenue = hexa(&Sha256::digest(archives.interface_tgz));
    if obtenue != archives.sha256_interface {
        return Err(Erreur::Empreinte {
            objet: "l'archive de l'interface web",
            attendue: archives.sha256_interface.clone(),
            obtenue,
        });
    }
    let definitif = destination.join(DOSSIER_INTERFACE);
    let temporaire = destination.join(format!("{DOSSIER_INTERFACE}.tmp"));
    if temporaire.exists() {
        fs::remove_dir_all(&temporaire).map_err(|e| Erreur::fichier("suppression de", &temporaire, e))?;
    }
    decompresser_interface(&temporaire, archives.interface_tgz)
        .inspect_err(|_| effacer_dossier(&temporaire))?;
    if definitif.exists() {
        fs::remove_dir_all(&definitif).map_err(|e| {
            effacer_dossier(&temporaire);
            Erreur::fichier("suppression de", &definitif, e)
        })?;
    }
    fs::rename(&temporaire, &definitif).map_err(|e| {
        effacer_dossier(&temporaire);
        Erreur::fichier("renommage de", temporaire.clone(), e)
    })?;
    Ok(definitif)
}

/// Sort l'archive de l'interface dans `dossier`, sans le dossier racine `web-vault/`. Refuse tout ce qui n'est pas un
/// fichier ou un dossier, tout chemin qui sortirait de `dossier`, tout nom que Windows lirait autrement, et exige
/// `index.html`.
fn decompresser_interface(dossier: &Path, tgz: &[u8]) -> Result<(), Erreur> {
    fs::create_dir_all(dossier).map_err(|e| Erreur::fichier("création de", dossier, e))?;
    let illisible = |e: io::Error| Erreur::Archive(format!("l'interface web est illisible ({e})"));
    let mut archive = Archive::new(GzDecoder::new(tgz));
    let mut total = 0_u64;
    for entree in archive.entries().map_err(illisible)? {
        let entree = entree.map_err(illisible)?;
        let genre = entree.header().entry_type();
        // Métadonnées pax : pas de fichier derrière.
        if matches!(genre, EntryType::XGlobalHeader | EntryType::XHeader) {
            continue;
        }
        let chemin = entree.path().map_err(illisible)?.into_owned();
        let Some(relatif) = sous_la_racine(&chemin)? else {
            continue;
        };
        let cible = dossier.join(&relatif);
        match genre {
            EntryType::Directory => {
                fs::create_dir_all(&cible).map_err(|e| Erreur::fichier("création de", &cible, e))?;
            }
            EntryType::Regular | EntryType::Continuous => {
                if let Some(parent) = cible.parent() {
                    fs::create_dir_all(parent).map_err(|e| Erreur::fichier("création de", parent, e))?;
                }
                let mut fichier =
                    File::create(&cible).map_err(|e| Erreur::fichier("création de", &cible, e))?;
                let restant = LIMITE_INTERFACE.saturating_sub(total);
                let ecrits = io::copy(&mut entree.take(restant + 1), &mut fichier)
                    .map_err(|e| Erreur::fichier("écriture de", &cible, e))?;
                total += ecrits;
                if total > LIMITE_INTERFACE {
                    return Err(Erreur::Archive(format!(
                        "l'interface web dépasse {LIMITE_INTERFACE} octets décompressée"
                    )));
                }
            }
            _ => {
                return Err(Erreur::Archive(format!(
                    "type d'entrée refusé (ni fichier ni dossier) : {}",
                    chemin.display()
                )));
            }
        }
    }
    if !dossier.join("index.html").is_file() {
        return Err(Erreur::Archive("l'interface web n'a pas d'index.html".to_owned()));
    }
    Ok(())
}

/// Le chemin d'une entrée sous `web-vault/`. `None` pour la racine elle-même.
///
/// # Errors
/// Une entrée hors de `web-vault/`, un chemin absolu ou qui remonte (`..`), un nom que Windows lirait autrement.
fn sous_la_racine(chemin: &Path) -> Result<Option<PathBuf>, Erreur> {
    let mut composants = chemin.components().filter(|c| !matches!(c, Component::CurDir));
    match composants.next() {
        None => return Ok(None),
        Some(Component::Normal(racine)) if racine == DOSSIER_INTERFACE => {}
        Some(_) => {
            return Err(Erreur::Archive(format!(
                "entrée hors de {DOSSIER_INTERFACE}/ : {}",
                chemin.display()
            )));
        }
    }
    let mut relatif = PathBuf::new();
    for composant in composants {
        let Component::Normal(nom) = composant else {
            return Err(Erreur::Archive(format!("chemin refusé : {}", chemin.display())));
        };
        verifier_nom(nom, chemin)?;
        relatif.push(nom);
    }
    Ok((!relatif.as_os_str().is_empty()).then_some(relatif))
}

/// Un nom de fichier sûr pour Windows : ni séparateur, ni flux alternatif (`:`), ni caractère interdit ou de contrôle,
/// ni point ou espace final (que Windows retire en silence), ni nom de périphérique.
fn verifier_nom(nom: &std::ffi::OsStr, chemin: &Path) -> Result<(), Erreur> {
    let refus = || Erreur::Archive(format!("nom refusé : {}", chemin.display()));
    let texte = nom.to_str().ok_or_else(refus)?;
    if texte
        .chars()
        .any(|c| c.is_control() || matches!(c, ':' | '\\' | '/' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(refus());
    }
    if texte.ends_with('.') || texte.ends_with(' ') {
        return Err(refus());
    }
    let radical = texte.split('.').next().unwrap_or_default().to_ascii_uppercase();
    if RESERVES.contains(&radical.as_str()) {
        return Err(refus());
    }
    Ok(())
}

/// La version de l'interface web, si `version.json` la donne.
fn lire_version(interface: &Path) -> Option<String> {
    let texte = fs::read_to_string(interface.join("version.json")).ok()?;
    let valeur: Value = serde_json::from_str(&texte).ok()?;
    valeur.get("version")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tar::{Builder, Header};

    fn gzip(octets: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), Compression::fast());
        e.write_all(octets).unwrap();
        e.finish().unwrap()
    }

    fn sha(octets: &[u8]) -> String {
        hexa(&Sha256::digest(octets))
    }

    /// Une entrée de tar écrite à la main : `Header::set_path` refuserait les chemins piégés que ces tests veulent.
    fn entree(nom: &str, genre: EntryType, contenu: &[u8]) -> (Header, Vec<u8>) {
        let mut h = Header::new_gnu();
        let ancien = h.as_old_mut();
        ancien.name[..nom.len()].copy_from_slice(nom.as_bytes());
        h.set_entry_type(genre);
        h.set_size(contenu.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        (h, contenu.to_vec())
    }

    fn tar_gz(entrees: &[(Header, Vec<u8>)]) -> Vec<u8> {
        let mut b = Builder::new(Vec::new());
        for (h, contenu) in entrees {
            b.append(h, contenu.as_slice()).unwrap();
        }
        gzip(&b.into_inner().unwrap())
    }

    fn interface_valide() -> Vec<u8> {
        tar_gz(&[
            entree("web-vault/", EntryType::Directory, b""),
            entree("web-vault/index.html", EntryType::Regular, b"<html></html>"),
            entree("web-vault/app/", EntryType::Directory, b""),
            entree("web-vault/app/main.js", EntryType::Regular, b"console.log(1)"),
            entree(
                "web-vault/version.json",
                EntryType::Regular,
                br#"{"version":"2026.10.1"}"#,
            ),
        ])
    }

    struct Jeu {
        exe: Vec<u8>,
        moteur_gz: Vec<u8>,
        interface: Vec<u8>,
    }

    impl Jeu {
        fn nouveau() -> Self {
            let exe = b"MZ faux vaultwarden".repeat(1000);
            Self {
                moteur_gz: gzip(&exe),
                exe,
                interface: interface_valide(),
            }
        }

        fn archives(&self) -> Archives<'_> {
            Archives {
                moteur_gz: &self.moteur_gz,
                sha256_exe: sha(&self.exe),
                interface_tgz: &self.interface,
                sha256_interface: sha(&self.interface),
            }
        }
    }

    #[test]
    fn le_moteur_et_l_interface_sortent_et_se_verifient() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        let extrait = extraire(dossier.path(), &jeu.archives()).unwrap();
        assert_eq!(fs::read(&extrait.exe).unwrap(), jeu.exe);
        assert_eq!(extrait.sha256_exe, sha(&jeu.exe));
        assert_eq!(
            fs::read(extrait.interface.join("app").join("main.js")).unwrap(),
            b"console.log(1)"
        );
        assert!(extrait.interface.join("index.html").is_file());
        assert_eq!(extrait.version_interface.as_deref(), Some("2026.10.1"));
        let restes: Vec<_> = fs::read_dir(dossier.path()).unwrap().flatten().collect();
        assert_eq!(restes.len(), 2, "ni .tmp ni autre fichier ne reste");
    }

    #[test]
    fn un_fichier_laisse_sur_le_disque_est_toujours_remplace() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        extraire(dossier.path(), &jeu.archives()).unwrap();
        fs::write(dossier.path().join(EXE), b"un autre programme").unwrap();
        fs::write(dossier.path().join("web-vault").join("intrus.js"), b"x").unwrap();
        extraire(dossier.path(), &jeu.archives()).unwrap();
        assert_eq!(fs::read(dossier.path().join(EXE)).unwrap(), jeu.exe);
        assert!(!dossier.path().join("web-vault").join("intrus.js").exists());
    }

    #[test]
    fn une_empreinte_d_exe_inattendue_ne_laisse_rien_et_garde_l_ancien() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        fs::write(dossier.path().join(EXE), b"ancien").unwrap();
        let mut archives = jeu.archives();
        archives.sha256_exe = sha(b"autre chose");
        let Err(Erreur::Empreinte { objet, .. }) = extraire(dossier.path(), &archives) else {
            panic!("l'empreinte aurait dû être refusée");
        };
        assert_eq!(objet, EXE);
        assert_eq!(fs::read(dossier.path().join(EXE)).unwrap(), b"ancien");
        assert!(!dossier.path().join("vaultwarden.exe.tmp").exists());
    }

    #[test]
    fn une_empreinte_d_interface_inattendue_n_extrait_rien() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        let mut archives = jeu.archives();
        archives.sha256_interface = sha(b"autre chose");
        assert!(matches!(
            extraire(dossier.path(), &archives),
            Err(Erreur::Empreinte { .. })
        ));
        assert!(!dossier.path().join("web-vault").exists());
        assert!(!dossier.path().join("web-vault.tmp").exists());
    }

    #[test]
    fn un_gzip_abime_est_refuse_et_nettoye() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        let mut abime = jeu.moteur_gz.clone();
        let milieu = abime.len() / 2;
        if let Some(octet) = abime.get_mut(milieu) {
            *octet ^= 0xff;
        }
        let archives = Archives {
            moteur_gz: &abime,
            ..jeu.archives()
        };
        assert!(extraire(dossier.path(), &archives).is_err());
        assert!(!dossier.path().join(EXE).exists());
        assert!(!dossier.path().join("vaultwarden.exe.tmp").exists());
    }

    #[test]
    fn un_gzip_tronque_est_refuse() {
        let jeu = Jeu::nouveau();
        let dossier = tempfile::tempdir().unwrap();
        let tronque = jeu.moteur_gz.get(..jeu.moteur_gz.len() / 2).unwrap_or_default();
        let archives = Archives {
            moteur_gz: tronque,
            ..jeu.archives()
        };
        assert!(extraire(dossier.path(), &archives).is_err());
        assert!(!dossier.path().join(EXE).exists());
    }

    fn interface_refusee(entrees: &[(Header, Vec<u8>)]) -> String {
        let jeu = Jeu::nouveau();
        let tgz = tar_gz(entrees);
        let dossier = tempfile::tempdir().unwrap();
        let archives = Archives {
            interface_tgz: &tgz,
            sha256_interface: sha(&tgz),
            ..jeu.archives()
        };
        let erreur = match extraire(dossier.path(), &archives) {
            Err(e) => e.to_string(),
            Ok(_) => {
                let noms: Vec<_> = entrees
                    .iter()
                    .filter_map(|(h, _)| h.path().ok().map(|p| p.display().to_string()))
                    .collect();
                panic!("l'archive aurait dû être refusée : {noms:?}");
            }
        };
        assert!(!dossier.path().join("web-vault").exists(), "rien n'est installé");
        assert!(
            !dossier.path().join("web-vault.tmp").exists(),
            "ni dossier temporaire"
        );
        erreur
    }

    fn bon_index() -> (Header, Vec<u8>) {
        entree("web-vault/index.html", EntryType::Regular, b"<html>")
    }

    #[test]
    fn les_chemins_qui_sortent_du_dossier_sont_refuses() {
        for nom in [
            "web-vault/../evasion.txt",
            "web-vault/a/../../evasion.txt",
            "/evasion.txt",
            "../evasion.txt",
        ] {
            let erreur = interface_refusee(&[bon_index(), entree(nom, EntryType::Regular, b"x")]);
            assert!(erreur.contains("archive refusée"), "{nom} : {erreur}");
        }
    }

    #[test]
    fn une_entree_hors_de_web_vault_est_refusee() {
        let erreur = interface_refusee(&[bon_index(), entree("autre/fichier.txt", EntryType::Regular, b"x")]);
        assert!(erreur.contains("hors de web-vault/"), "{erreur}");
    }

    #[test]
    fn les_liens_et_les_peripheriques_sont_refuses() {
        for genre in [
            EntryType::Symlink,
            EntryType::Link,
            EntryType::Char,
            EntryType::Block,
            EntryType::Fifo,
        ] {
            let erreur = interface_refusee(&[bon_index(), entree("web-vault/lien", genre, b"")]);
            assert!(erreur.contains("type d'entrée refusé"), "{genre:?} : {erreur}");
        }
    }

    #[test]
    fn les_noms_que_windows_lirait_autrement_sont_refuses() {
        for nom in [
            "web-vault/a:flux",
            "web-vault/NUL",
            "web-vault/con.txt",
            "web-vault/Com1.js",
            "web-vault/point.",
            "web-vault/espace ",
            "web-vault/a?b",
        ] {
            let erreur = interface_refusee(&[bon_index(), entree(nom, EntryType::Regular, b"x")]);
            assert!(erreur.contains("nom refusé"), "{nom} : {erreur}");
        }
    }

    #[test]
    fn un_nom_avec_separateur_ou_flux_est_refuse_quel_que_soit_le_systeme() {
        // Sous Windows, « \ » sépare déjà deux composants : le nom lui-même est donc vérifié ici, à part.
        for nom in ["a\\b.txt", "a:flux"] {
            assert!(
                verifier_nom(std::ffi::OsStr::new(nom), Path::new(nom)).is_err(),
                "{nom}"
            );
        }
    }

    #[test]
    fn une_interface_sans_index_html_est_refusee() {
        let erreur = interface_refusee(&[entree("web-vault/app.js", EntryType::Regular, b"x")]);
        assert!(erreur.contains("index.html"), "{erreur}");
    }

    #[test]
    fn les_metadonnees_pax_sont_ignorees() {
        let jeu = Jeu::nouveau();
        let tgz = tar_gz(&[
            entree("pax_global_header", EntryType::XGlobalHeader, b"52 comment=abc\n"),
            bon_index(),
        ]);
        let dossier = tempfile::tempdir().unwrap();
        let archives = Archives {
            interface_tgz: &tgz,
            sha256_interface: sha(&tgz),
            ..jeu.archives()
        };
        let extrait = extraire(dossier.path(), &archives).unwrap();
        assert!(extrait.interface.join("index.html").is_file());
        assert_eq!(extrait.version_interface, None);
    }

    #[test]
    fn un_nom_ordinaire_passe() {
        for nom in [
            "index.html",
            "assets/fonts/Inter-Regular.woff2",
            "a-b_c.d.min.js",
            "@scope/x.js",
        ] {
            let relatif = sous_la_racine(&Path::new("web-vault").join(nom))
                .unwrap()
                .unwrap();
            assert_eq!(relatif, PathBuf::from(nom));
        }
    }

    #[test]
    fn la_racine_seule_ne_donne_rien() {
        assert_eq!(sous_la_racine(Path::new("web-vault/")).unwrap(), None);
        assert_eq!(sous_la_racine(Path::new("./web-vault")).unwrap(), None);
    }
}
