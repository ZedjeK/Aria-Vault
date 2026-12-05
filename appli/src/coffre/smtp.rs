//! Le serveur d'e-mails de Vaultwarden : alertes de connexion, double authentification par e-mail, invitations. Les
//! réglages se rangent ici, l'e-mail de test se fait avec `courriel`.
//!
//! Les réglages sont dans `reglages.json` (clé `appli`, voir `Parametres`) ; **le mot de passe est un secret**, rangé
//! chiffré dans `secrets\smtp-mot-de-passe` et jamais renvoyé à l'interface : elle sait seulement qu'il y en a un.
//! Une saisie refusée n'écrit rien, et son message dit quel champ pose problème sans jamais recopier le mot de passe.
//!
//! Comme la 0.8.x : sans chiffrement (`off`), un identifiant est refusé (le mot de passe circulerait en clair) ; chez
//! Gmail, les espaces d'un mot de passe d'application sont retirés (Google l'affiche par blocs de quatre) ; un mot de
//! passe laissé vide garde celui qui est rangé, tant que le serveur et l'identifiant n'ont pas changé.

use aria_coeur::fenetre::Etat;
use aria_coeur::secrets::{Coffre, Dpapi, Protection};
use aria_coeur::{Dossier, Reglages, journal};
use serde::Deserialize;
use tauri::State;

use super::reglages::{ErreursDeSaisie, email_plausible, generale};
use crate::courriel::{self, Securite, Serveur};
use crate::parametres::{Parametres, ParametresSmtp, SECRET_SMTP};

/// Le serveur de Google, dont les mots de passe d'application s'affichent par blocs de quatre lettres.
const HOTE_DE_GMAIL: &str = "smtp.gmail.com";

/// Ce que l'utilisateur a saisi pour les e-mails.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaisieDuSmtp {
    pub hote: String,
    /// 0 : le port de la sécurité choisie.
    pub port: i64,
    /// `starttls`, `force_tls` ou `off`.
    pub securite: String,
    /// Vide : envoi sans identification.
    pub utilisateur: String,
    /// Vide : garder le mot de passe rangé, si le serveur et l'identifiant n'ont pas changé.
    pub mot_de_passe: String,
    /// L'adresse d'expédition.
    pub de: String,
}

// Pas de `Debug` dérivé : le mot de passe ne doit pas pouvoir finir dans un journal par un `{:?}`.
impl std::fmt::Debug for SaisieDuSmtp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaisieDuSmtp")
            .field("hote", &self.hote)
            .field("port", &self.port)
            .field("securite", &self.securite)
            .field("utilisateur", &self.utilisateur)
            .field("mot_de_passe", &"…")
            .field("de", &self.de)
            .finish()
    }
}

/// Un nom de serveur : des noms séparés par des points (lettres minuscules, chiffres, tirets au milieu), et une fin
/// de lettres. `smtp.gmail.com`, `mail.exemple.fr`.
fn hote_plausible(hote: &str) -> bool {
    let Some((noms, fin)) = hote.rsplit_once('.') else {
        return false;
    };
    let nom_ok = |nom: &str| {
        (1..=63).contains(&nom.len())
            && !nom.starts_with('-')
            && !nom.ends_with('-')
            && nom
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    (2..=63).contains(&fin.len())
        && fin.chars().all(|c| c.is_ascii_lowercase())
        && noms.split('.').all(nom_ok)
}

/// Ce qui arrive au mot de passe rangé quand on enregistre le serveur d'e-mails.
pub(super) enum MotDePasse {
    /// Aucun : pas d'identifiant, donc pas de mot de passe (le rangé est effacé).
    Aucun,
    /// On garde celui qui est rangé.
    Garder,
    /// Un neuf, à ranger chiffré.
    Nouveau(String),
}

/// Le serveur d'e-mails tel qu'il sera rangé, une fois validé.
pub(super) struct SmtpValide {
    pub parametres: ParametresSmtp,
    pub mot_de_passe: MotDePasse,
}

/// Valide une saisie du serveur d'e-mails, sans rien écrire. `existant` : le serveur déjà réglé, et `secret_range` : son
/// mot de passe est rangé et se relit ; ensemble, ils disent si un mot de passe vide peut garder le rangé.
///
/// # Errors
/// Un message par champ refusé : hôte, sécurité, port, expéditeur, mot de passe (sans le citer).
pub(super) fn valider_le_smtp(
    saisie: &SaisieDuSmtp,
    existant: Option<&ParametresSmtp>,
    secret_range: bool,
) -> Result<SmtpValide, ErreursDeSaisie> {
    let mut erreurs = ErreursDeSaisie::new();
    let hote = saisie.hote.trim().to_lowercase();
    if !hote_plausible(&hote) {
        erreurs.insert(
            "hote".to_owned(),
            "nom de serveur invalide (exemple : smtp.gmail.com)".to_owned(),
        );
    }
    let securite_saisie = saisie.securite.trim();
    let securite = Securite::depuis_le_reglage(securite_saisie);
    if securite.is_none() {
        erreurs.insert(
            "securite".to_owned(),
            "choisis STARTTLS, TLS ou aucune".to_owned(),
        );
    }
    let port = if saisie.port == 0 {
        securite.map(Securite::port_par_defaut)
    } else {
        u16::try_from(saisie.port).ok().filter(|p| *p >= 1)
    };
    if port.is_none() && (saisie.port != 0 || securite.is_some()) {
        erreurs.insert("port".to_owned(), "port invalide".to_owned());
    }
    let de = saisie.de.trim();
    if !email_plausible(de) {
        erreurs.insert(
            "de".to_owned(),
            "adresse d'expédition invalide (exemple : moi@gmail.com)".to_owned(),
        );
    }
    let utilisateur = saisie.utilisateur.trim();
    let mot_de_passe: String = if hote == HOTE_DE_GMAIL {
        saisie
            .mot_de_passe
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    } else {
        saisie.mot_de_passe.clone()
    };
    let mot_de_passe_a_ranger = if utilisateur.is_empty() {
        // Un envoi sans identification (relais local) n'a pas de mot de passe.
        MotDePasse::Aucun
    } else if securite == Some(Securite::Aucune) {
        erreurs.insert(
            "securite".to_owned(),
            "sans chiffrement, le mot de passe circulerait en clair : choisis STARTTLS ou TLS".to_owned(),
        );
        MotDePasse::Aucun
    } else if mot_de_passe.is_empty() {
        let meme_serveur = existant.is_some_and(|s| s.hote == hote && s.utilisateur == utilisateur);
        if meme_serveur && secret_range {
            MotDePasse::Garder
        } else {
            erreurs.insert(
                "motDePasse".to_owned(),
                "le mot de passe est obligatoire avec un identifiant".to_owned(),
            );
            MotDePasse::Aucun
        }
    } else {
        MotDePasse::Nouveau(mot_de_passe)
    };
    if !erreurs.is_empty() {
        return Err(erreurs);
    }
    // Sans erreur, sécurité et port sont là.
    let (Some(_), Some(port)) = (securite, port) else {
        return Err(generale("saisie incomplète"));
    };
    Ok(SmtpValide {
        parametres: ParametresSmtp {
            hote,
            port,
            securite: securite_saisie.to_owned(),
            utilisateur: utilisateur.to_owned(),
            de: de.to_owned(),
        },
        mot_de_passe: mot_de_passe_a_ranger,
    })
}

/// Range (ou garde, ou efface) le mot de passe du serveur d'e-mails.
///
/// # Errors
/// Le secret ne s'écrit pas, ou ne s'efface pas.
pub(super) fn ranger_le_mot_de_passe(
    coffre: &Coffre<'_, impl Protection>,
    mot_de_passe: &MotDePasse,
) -> Result<(), ErreursDeSaisie> {
    match mot_de_passe {
        MotDePasse::Nouveau(neuf) => coffre
            .enregistrer(SECRET_SMTP, neuf)
            .map_err(|e| generale(format!("le mot de passe n'a pas pu être rangé : {e}"))),
        MotDePasse::Garder => Ok(()),
        MotDePasse::Aucun => coffre
            .supprimer(SECRET_SMTP)
            .map_err(|e| generale(format!("l'ancien mot de passe n'a pas pu être effacé : {e}"))),
    }
}

/// Enregistre le serveur d'e-mails, avec son mot de passe chiffré. Rien n'est écrit si un champ est refusé.
///
/// # Errors
/// Un message par champ refusé : hôte, sécurité, port, expéditeur, mot de passe (sans le citer), ou `general`.
pub fn ranger_le_smtp(
    dossier: &Dossier,
    protection: &impl Protection,
    saisie: &SaisieDuSmtp,
) -> Result<Parametres, ErreursDeSaisie> {
    let coffre = Coffre::du_dossier(dossier, protection);
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    let secret_range = coffre.lire(SECRET_SMTP).ok().flatten().is_some();
    let valide = valider_le_smtp(saisie, parametres.smtp.as_ref(), secret_range)?;
    ranger_le_mot_de_passe(&coffre, &valide.mot_de_passe)?;
    parametres.smtp = Some(valide.parametres);
    reglages.regler_l_appli(&parametres).map_err(generale)?;
    reglages
        .enregistrer(dossier)
        .map_err(|e| generale(format!("les réglages n'ont pas pu être enregistrés : {e}")))?;
    Ok(parametres)
}

/// Désactive les e-mails et efface le mot de passe.
///
/// # Errors
/// Les réglages ne peuvent pas être écrits.
pub fn retirer_le_smtp(
    dossier: &Dossier,
    protection: &impl Protection,
) -> Result<Parametres, ErreursDeSaisie> {
    let mut reglages = Reglages::charger(dossier);
    let mut parametres: Parametres = reglages.de_l_appli();
    parametres.smtp = None;
    reglages.regler_l_appli(&parametres).map_err(generale)?;
    reglages
        .enregistrer(dossier)
        .map_err(|e| generale(format!("les réglages n'ont pas pu être enregistrés : {e}")))?;
    // Réglage d'abord : si le mot de passe résiste, les e-mails sont quand même coupés. Un mot de passe qui reste est dit.
    Coffre::du_dossier(dossier, protection)
        .supprimer(SECRET_SMTP)
        .map_err(|e| {
            generale(format!(
                "les e-mails sont désactivés, mais leur mot de passe n'a pas pu être effacé : {e}"
            ))
        })?;
    Ok(parametres)
}

/// Le serveur tel que les réglages et le secret le disent, prêt pour un envoi de test.
///
/// # Errors
/// Les e-mails ne sont pas réglés, ou le mot de passe ne se relit pas.
pub fn serveur_range(dossier: &Dossier, protection: &impl Protection) -> Result<Serveur, String> {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    let smtp = parametres
        .smtp
        .ok_or_else(|| "enregistre d'abord le serveur d'e-mails".to_owned())?;
    let securite = Securite::depuis_le_reglage(&smtp.securite).ok_or_else(|| {
        "la sécurité enregistrée n'est pas reconnue : enregistre de nouveau le serveur".to_owned()
    })?;
    let mot_de_passe = if smtp.utilisateur.is_empty() {
        None
    } else {
        Some(
            Coffre::du_dossier(dossier, protection)
                .lire(SECRET_SMTP)
                .ok()
                .flatten()
                .ok_or_else(|| {
                    "le mot de passe du serveur d'e-mails ne se relit pas (enregistré par un autre compte Windows ?) : \
                     ressaisis-le"
                        .to_owned()
                })?,
        )
    };
    let port = if smtp.port == 0 {
        securite.port_par_defaut()
    } else {
        smtp.port
    };
    Ok(Serveur {
        hote: smtp.hote,
        port,
        securite,
        utilisateur: (!smtp.utilisateur.is_empty()).then_some(smtp.utilisateur),
        mot_de_passe,
        de: smtp.de,
    })
}

/// Range le serveur d'e-mails (mot de passe chiffré).
#[tauri::command]
pub fn enregistrer_le_smtp(
    etat: State<'_, Etat>,
    saisie: SaisieDuSmtp,
) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = ranger_le_smtp(&etat.dossier, &Dpapi, &saisie)?;
    journal::consigner(&etat.dossier, "services", "serveur d'e-mails enregistré");
    Ok(parametres)
}

/// Désactive les e-mails.
#[tauri::command]
pub fn desactiver_le_smtp(etat: State<'_, Etat>) -> Result<Parametres, ErreursDeSaisie> {
    let parametres = retirer_le_smtp(&etat.dossier, &Dpapi)?;
    journal::consigner(&etat.dossier, "services", "e-mails désactivés");
    Ok(parametres)
}

/// Envoie un e-mail de test avec les réglages enregistrés. `destinataire` vide : l'adresse d'expédition.
#[tauri::command]
pub async fn tester_le_smtp(etat: State<'_, Etat>, destinataire: String) -> Result<(), String> {
    let dossier = etat.dossier.clone();
    let serveur = serveur_range(&dossier, &Dpapi)?;
    let destinataire = match destinataire.trim() {
        "" => serveur.de.clone(),
        autre => autre.to_owned(),
    };
    let pour_le_journal = destinataire.clone();
    let resultat = tokio::task::spawn_blocking(move || courriel::tester(&serveur, &destinataire))
        .await
        .map_err(|e| format!("l'envoi s'est interrompu ({e})"))?;
    match resultat {
        Ok(()) => {
            journal::consigner(
                &dossier,
                "services",
                &format!("e-mail de test envoyé à {pour_le_journal}"),
            );
            Ok(())
        }
        Err(erreur) => {
            let message = erreur.to_string();
            journal::consigner(&dossier, "services", &format!("e-mail de test : {message}"));
            Err(message)
        }
    }
}

#[cfg(test)]
#[path = "smtp_tests.rs"]
mod tests;
