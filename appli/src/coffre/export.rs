//! L'export et l'import des réglages d'Aria Vault : un fichier `.ariavault`, **entièrement chiffré par une phrase de
//! passe** (scrypt et AES-256-GCM, au format de la 0.8.x), pour passer ses réglages d'un PC à l'autre. Rien n'y est
//! lisible sans la phrase : ni le domaine, ni l'e-mail, ni les identifiants du fournisseur DNS, ni la clé du push, ni le
//! mot de passe des e-mails.
//!
//! À l'import, **tout est validé avant que quoi que ce soit s'écrive** : un fichier à moitié bon ne change rien. Les
//! secrets sont ensuite rechiffrés par DPAPI pour le compte Windows qui importe.
//!
//! Comme la 0.8.x, un fichier plus ancien (sans push ni e-mails) n'efface pas ceux qui sont déjà réglés ici. Un fichier
//! d'avant la 0.6 ne dit pas son fournisseur : c'est DuckDNS, et son jeton est dans `jeton`.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use aria_coeur::fenetre::Etat;
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::services::{SaisieDuPush, valider_le_push};
use super::smtp::{SaisieDuSmtp, ranger_le_mot_de_passe, valider_le_smtp};
use crate::dns::{self, Fournisseur};
use crate::parametres::{Parametres, SECRET_DNS, SECRET_PUSH, SECRET_SMTP};
use crate::sauvegarde::chiffre::{self, ErreurChiffre, MAGIE_REGLAGES};

/// L'extension d'un fichier de réglages.
pub const EXTENSION: &str = ".ariavault";
/// Le nom proposé quand on ne donne qu'un dossier.
const NOM_PAR_DEFAUT: &str = "reglages.ariavault";
/// Un fichier de réglages tient dans quelques centaines d'octets : au-delà, ce n'en est pas un.
const TAILLE_MAX: u64 = 1 << 20;

fn est_faux(valeur: &bool) -> bool {
    !*valeur
}

/// Le contenu d'un fichier de réglages, une fois déchiffré. **Les noms des champs sont ceux de la 0.8.x** : ses fichiers
/// se lisent ici, et les fichiers d'ici se lisent là-bas.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Contenu {
    domaine: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    email: String,
    /// Absent avant la 0.6 : DuckDNS.
    #[serde(skip_serializing_if = "String::is_empty")]
    fournisseur: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    identifiants: BTreeMap<String, String>,
    /// Le jeton DuckDNS, que les versions d'avant la 0.6 lisent.
    #[serde(skip_serializing_if = "String::is_empty")]
    jeton: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    push: Option<PushExporte>,
    #[serde(skip_serializing_if = "Option::is_none")]
    smtp: Option<SmtpExporte>,
    #[serde(skip_serializing_if = "est_faux")]
    invitations: bool,
}

/// La synchronisation instantanée, clé en clair dans le fichier chiffré.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PushExporte {
    region: String,
    id: String,
    cle: String,
}

/// Le serveur d'e-mails, mot de passe en clair dans le fichier chiffré.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SmtpExporte {
    hote: String,
    port: i64,
    securite: String,
    utilisateur: String,
    mot_de_passe: String,
    de: String,
}

/// Ce que l'import dit à l'interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultatDImport {
    pub domaine: String,
    /// Le fichier portait la synchronisation instantanée.
    pub push: bool,
    /// Le fichier portait le serveur d'e-mails.
    pub smtp: bool,
}

fn phrase_refusee(erreur: ErreurChiffre) -> String {
    match erreur {
        ErreurChiffre::Format => "ce n'est pas un fichier de réglages Aria Vault (.ariavault)".to_owned(),
        autre => autre.to_string(),
    }
}

/// Produit le fichier de réglages, chiffré par la phrase.
///
/// # Errors
/// Phrase trop courte, domaine ou identifiants DNS pas encore réglés, secret qui ne se relit pas.
pub fn exporter(dossier: &Dossier, protection: &impl Protection, phrase: &str) -> Result<Vec<u8>, String> {
    chiffre::verifier_la_phrase(phrase).map_err(|e| e.to_string())?;
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let fournisseur = Fournisseur::depuis_id(&parametres.fournisseur)
        .ok_or_else(|| "choisis d'abord un fournisseur DNS dans la page HTTPS".to_owned())?;
    dns::normaliser_domaine(fournisseur, &parametres.domaine)?;
    let coffre = Coffre::du_dossier(dossier, protection);
    let illisible = |quoi: &str| format!("{quoi} ne se relit pas (enregistré par un autre compte Windows ?)");
    let identifiants: BTreeMap<String, String> = coffre
        .lire(SECRET_DNS)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .ok_or_else(|| "identifiants DNS incomplets : complète la page HTTPS".to_owned())?;
    let identifiants = dns::valider(fournisseur, &identifiants)
        .map_err(|_| "identifiants DNS incomplets : complète la page HTTPS".to_owned())?;
    let mut contenu = Contenu {
        domaine: parametres.domaine.clone(),
        email: parametres.email.clone(),
        fournisseur: fournisseur.id().to_owned(),
        identifiants: identifiants.valeurs().clone(),
        // Les versions d'avant la 0.6 ne connaissent que le jeton de DuckDNS.
        jeton: if fournisseur == Fournisseur::DuckDns {
            identifiants.get("jeton").to_owned()
        } else {
            String::new()
        },
        invitations: parametres.invitations,
        ..Contenu::default()
    };
    if let Some(push) = &parametres.push {
        let cle = coffre
            .lire(SECRET_PUSH)
            .ok()
            .flatten()
            .ok_or_else(|| illisible("la clé de la synchronisation instantanée"))?;
        contenu.push = Some(PushExporte {
            region: push.region.clone(),
            id: push.id.clone(),
            cle,
        });
    }
    if let Some(smtp) = &parametres.smtp {
        let mot_de_passe = if smtp.utilisateur.is_empty() {
            String::new()
        } else {
            coffre
                .lire(SECRET_SMTP)
                .ok()
                .flatten()
                .ok_or_else(|| illisible("le mot de passe du serveur d'e-mails"))?
        };
        contenu.smtp = Some(SmtpExporte {
            hote: smtp.hote.clone(),
            port: i64::from(smtp.port),
            securite: smtp.securite.clone(),
            utilisateur: smtp.utilisateur.clone(),
            mot_de_passe,
            de: smtp.de.clone(),
        });
    }
    let json =
        serde_json::to_vec(&contenu).map_err(|_| "les réglages n'ont pas pu être préparés".to_owned())?;
    chiffre::sceller(phrase, MAGIE_REGLAGES, &json).map_err(phrase_refusee)
}

/// Un fichier de réglages lu, déchiffré et validé : prêt à s'appliquer.
pub struct Importe {
    contenu: Contenu,
    fournisseur: Fournisseur,
    domaine: String,
    identifiants: BTreeMap<String, String>,
}

impl Importe {
    /// Le domaine du fichier, normalisé.
    pub fn domaine(&self) -> &str {
        &self.domaine
    }
}

/// Déchiffre un fichier de réglages et en valide le domaine et les identifiants DNS. La phrase est obligatoire.
///
/// # Errors
/// Pas un fichier de réglages, phrase absente ou incorrecte, contenu illisible, domaine ou identifiants invalides.
pub fn lire_l_export(donnees: &[u8], phrase: &str) -> Result<Importe, String> {
    if phrase.is_empty() {
        return Err("la phrase de passe du fichier est obligatoire".to_owned());
    }
    let clair = chiffre::ouvrir(phrase, MAGIE_REGLAGES, donnees).map_err(phrase_refusee)?;
    let mut contenu: Contenu =
        serde_json::from_slice(&clair).map_err(|_| "contenu du fichier illisible".to_owned())?;
    // Un fichier d'avant la 0.6 ne dit pas son fournisseur : DuckDNS, dont le jeton est dans `jeton`.
    if contenu.fournisseur.is_empty() {
        contenu.fournisseur = Fournisseur::DuckDns.id().to_owned();
        contenu.identifiants = BTreeMap::from([("jeton".to_owned(), contenu.jeton.clone())]);
    }
    let fournisseur = Fournisseur::depuis_id(&contenu.fournisseur)
        .ok_or_else(|| "fournisseur DNS inconnu dans le fichier".to_owned())?;
    let domaine = dns::normaliser_domaine(fournisseur, &contenu.domaine)?;
    let identifiants = dns::valider(fournisseur, &contenu.identifiants)
        .map_err(|_| "identifiants DNS invalides dans le fichier".to_owned())?
        .valeurs()
        .clone();
    contenu.email = contenu.email.trim().to_owned();
    Ok(Importe {
        contenu,
        fournisseur,
        domaine,
        identifiants,
    })
}

/// Applique un fichier lu. **Tout est validé avant que quoi que ce soit s'écrive** : en cas d'erreur, rien n'est modifié.
///
/// Le push et les e-mails ne sont remplacés que si le fichier les contient. Les invitations suivent les e-mails, comme
/// dans la 0.8.x : un fichier sans e-mails ne les change pas.
///
/// # Errors
/// Le push ou les e-mails du fichier sont invalides, ou un secret ou les réglages ne s'écrivent pas.
pub fn appliquer(
    dossier: &Dossier,
    protection: &impl Protection,
    importe: &Importe,
) -> Result<Parametres, String> {
    let contenu = &importe.contenu;
    // 1. Tout se valide d'abord.
    let push = contenu
        .push
        .as_ref()
        .map(|p| {
            valider_le_push(
                &SaisieDuPush {
                    region: p.region.clone(),
                    id: p.id.clone(),
                    cle: p.cle.clone(),
                },
                false,
            )
            .map_err(|_| "synchronisation instantanée invalide dans le fichier".to_owned())
        })
        .transpose()?;
    let smtp = contenu
        .smtp
        .as_ref()
        .map(|m| {
            valider_le_smtp(
                &SaisieDuSmtp {
                    hote: m.hote.clone(),
                    port: m.port,
                    securite: m.securite.clone(),
                    utilisateur: m.utilisateur.clone(),
                    mot_de_passe: m.mot_de_passe.clone(),
                    de: m.de.clone(),
                },
                None,
                false,
            )
            .map_err(|_| "réglages d'e-mails invalides dans le fichier".to_owned())
        })
        .transpose()?;
    let identifiants_json = serde_json::to_string(&importe.identifiants)
        .map_err(|_| "les identifiants n'ont pas pu être préparés".to_owned())?;

    // 2. Puis tout s'écrit : les secrets d'abord, les réglages en un seul fichier à la fin.
    let coffre = Coffre::du_dossier(dossier, protection);
    let ranger_secret = |nom: &str, valeur: &str, quoi: &str| {
        coffre
            .enregistrer(nom, valeur)
            .map_err(|e| format!("{quoi} n'a pas pu être rangé : {e}"))
    };
    ranger_secret(SECRET_DNS, &identifiants_json, "les identifiants DNS")?;
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.domaine.clone_from(&importe.domaine);
    parametres.email.clone_from(&contenu.email);
    parametres.fournisseur = importe.fournisseur.id().to_owned();
    if let Some(push) = push {
        if let Some(cle) = &push.cle {
            ranger_secret(SECRET_PUSH, cle, "la clé de la synchronisation instantanée")?;
        }
        parametres.push = Some(push.parametres);
    }
    if let Some(smtp) = smtp {
        ranger_le_mot_de_passe(&coffre, &smtp.mot_de_passe)
            .map_err(|e| e.values().cloned().collect::<String>())?;
        parametres.smtp = Some(smtp.parametres);
        parametres.invitations = contenu.invitations;
    }
    reglages.regler_l_appli(&parametres)?;
    reglages
        .enregistrer(dossier)
        .map_err(|e| format!("les réglages n'ont pas pu être enregistrés : {e}"))?;
    Ok(parametres)
}

/// Où écrire le fichier exporté, d'après ce que l'utilisateur a saisi : un chemin complet ; un dossier reçoit le nom par
/// défaut ; l'extension `.ariavault` est ajoutée si elle manque. **Un fichier qui existe n'est jamais écrasé.**
///
/// # Errors
/// Chemin vide ou relatif, dossier parent absent, fichier déjà là.
pub fn chemin_de_l_export(saisie: &str) -> Result<PathBuf, String> {
    let saisie = saisie.trim().trim_matches('"').trim();
    if saisie.is_empty() {
        return Err("donne l'endroit où écrire le fichier de réglages".to_owned());
    }
    let chemin = Path::new(saisie);
    if !chemin.is_absolute() {
        return Err(
            "donne un chemin complet, qui commence par un lecteur (exemple : D:\\Sauvegardes\\reglages.ariavault)"
                .to_owned(),
        );
    }
    let mut chemin = if chemin.is_dir() || saisie.ends_with(['\\', '/']) {
        chemin.join(NOM_PAR_DEFAUT)
    } else {
        chemin.to_path_buf()
    };
    if !chemin
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(EXTENSION))
    {
        let mut nom = chemin
            .file_name()
            .map(std::ffi::OsString::from)
            .unwrap_or_default();
        nom.push(EXTENSION);
        chemin.set_file_name(nom);
    }
    if !chemin.parent().is_some_and(Path::is_dir) {
        return Err("le dossier de destination n'existe pas".to_owned());
    }
    if chemin.exists() {
        return Err("ce fichier existe déjà : choisis un autre nom, rien n'est écrasé".to_owned());
    }
    Ok(chemin)
}

/// Écrit les réglages chiffrés dans un nouveau fichier.
///
/// # Errors
/// Le chemin est refusé, ou le fichier ne s'écrit pas.
pub fn ecrire_l_export(chemin: &Path, donnees: &[u8]) -> Result<(), String> {
    // `create_new` : si le fichier est apparu depuis le contrôle du chemin, on ne l'écrase pas.
    let mut fichier = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)
        .map_err(|e| format!("le fichier n'a pas pu être créé : {e}"))?;
    fichier
        .write_all(donnees)
        .and_then(|()| fichier.sync_all())
        .map_err(|e| format!("le fichier n'a pas pu être écrit : {e}"))
}

/// Lit un fichier de réglages, sans en accepter un qui ne tiendrait pas dans quelques centaines d'octets.
///
/// # Errors
/// Chemin vide ou relatif, fichier absent ou trop gros.
pub fn lire_le_fichier(saisie: &str) -> Result<Vec<u8>, String> {
    let saisie = saisie.trim().trim_matches('"').trim();
    let chemin = Path::new(saisie);
    if saisie.is_empty() || !chemin.is_absolute() {
        return Err("donne le chemin complet du fichier de réglages (.ariavault)".to_owned());
    }
    let meta = std::fs::metadata(chemin).map_err(|e| format!("le fichier ne se lit pas : {e}"))?;
    if !meta.is_file() {
        return Err("ce n'est pas un fichier".to_owned());
    }
    if meta.len() > TAILLE_MAX {
        return Err(
            "ce n'est pas un fichier de réglages Aria Vault (.ariavault) : il est trop gros".to_owned(),
        );
    }
    std::fs::read(chemin).map_err(|e| format!("le fichier ne se lit pas : {e}"))
}

/// Exporte les réglages dans un nouveau fichier chiffré par la phrase. Rend le chemin du fichier.
#[tauri::command]
pub fn exporter_les_reglages(
    etat: State<'_, Etat>,
    chemin: String,
    phrase: String,
) -> Result<String, String> {
    // Le chemin d'abord : une phrase trop courte et un fichier déjà là se disent avant de déchiffrer quoi que ce soit.
    let destination = chemin_de_l_export(&chemin)?;
    let donnees = exporter(&etat.dossier, &Dpapi, &phrase)?;
    ecrire_l_export(&destination, &donnees)?;
    crate::carnet::consigner(
        &etat.dossier,
        "réglages",
        &format!(
            "réglages exportés : {} (fichier entièrement chiffré par ta phrase de passe)",
            destination.display()
        ),
    );
    Ok(destination.to_string_lossy().into_owned())
}

/// Importe un fichier de réglages. Rien n'est modifié si le fichier ou la phrase sont refusés.
#[tauri::command]
pub fn importer_les_reglages(
    etat: State<'_, Etat>,
    chemin: String,
    phrase: String,
) -> Result<ResultatDImport, String> {
    let donnees = lire_le_fichier(&chemin)?;
    let importe = lire_l_export(&donnees, &phrase)?;
    let parametres = appliquer(&etat.dossier, &Dpapi, &importe)?;
    let resultat = ResultatDImport {
        domaine: importe.domaine().to_owned(),
        push: importe.contenu.push.is_some(),
        smtp: importe.contenu.smtp.is_some(),
    };
    crate::carnet::consigner(
        &etat.dossier,
        "réglages",
        &format!(
            "réglages importés pour {}, identifiants DNS compris{}{}",
            parametres.domaine,
            if resultat.push {
                ", synchronisation instantanée"
            } else {
                ""
            },
            if resultat.smtp { ", e-mails" } else { "" }
        ),
    );
    Ok(resultat)
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
