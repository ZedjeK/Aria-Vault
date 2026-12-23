//! Le journal de Vault : celui du socle, sans les valeurs privées des réglages.
//!
//! « Exporter le diagnostic » recopie les dernières lignes du journal, et le formulaire de bug, public, demande de coller
//! ce texte. Le domaine, les adresses e-mail, le serveur d'envoi et le dossier des sauvegardes ne s'y écrivent donc pas,
//! même quand ils viennent du message d'une erreur. Tout ce que Vault note passe par ici.

use aria_coeur::{Dossier, Reglages};

use crate::parametres::Parametres;

/// En dessous, une valeur est trop courte pour être remplacée sans abîmer le reste de la phrase.
const PLUS_COURTE: usize = 4;

/// Ajoute une opération au journal, sans les valeurs privées.
pub fn consigner(dossier: &Dossier, genre: &str, message: &str) {
    let parametres: Parametres = Reglages::charger(dossier).de_l_appli();
    aria_coeur::journal::consigner(dossier, genre, &masquer(message, &parametres));
}

/// Le message, chaque valeur privée remplacée par son nom.
fn masquer(message: &str, parametres: &Parametres) -> String {
    let smtp = parametres.smtp.clone().unwrap_or_default();
    let mut valeurs = [
        (parametres.domaine.trim(), "<domaine>"),
        (parametres.email.trim(), "<e-mail>"),
        (smtp.hote.trim(), "<serveur d'envoi>"),
        (smtp.utilisateur.trim(), "<compte d'envoi>"),
        (smtp.de.trim(), "<e-mail>"),
        (parametres.dossier_sauvegarde.trim(), "<dossier des sauvegardes>"),
    ];
    // La plus longue d'abord : une adresse peut contenir le domaine.
    valeurs.sort_by_key(|(valeur, _)| std::cmp::Reverse(valeur.len()));
    let texte = valeurs
        .iter()
        .filter(|(valeur, _)| valeur.len() >= PLUS_COURTE)
        .fold(message.to_owned(), |texte, (valeur, nom)| {
            remplacer(&texte, valeur, nom)
        });
    masquer_les_adresses(&texte)
}

/// Remplace `valeur` par `nom`, sans tenir compte de la casse (un domaine revient parfois en minuscules).
fn remplacer(texte: &str, valeur: &str, nom: &str) -> String {
    // En minuscules ASCII, les positions restent celles du texte d'origine.
    let (cherche, motif) = (texte.to_ascii_lowercase(), valeur.to_ascii_lowercase());
    let mut resultat = String::with_capacity(texte.len());
    let mut fin = 0;
    for (debut, trouve) in cherche.match_indices(&motif) {
        resultat.push_str(texte.get(fin..debut).unwrap_or_default());
        resultat.push_str(nom);
        fin = debut + trouve.len();
    }
    resultat.push_str(texte.get(fin..).unwrap_or_default());
    resultat
}

/// Remplace toute adresse e-mail restante : un destinataire d'essai ou une réponse du serveur ne sont pas des réglages.
fn masquer_les_adresses(texte: &str) -> String {
    let separe = |c: char| c.is_whitespace() || "<>(),;:\"'«»[]".contains(c);
    texte
        .split_inclusive(separe)
        .map(|morceau| {
            let mot = morceau.trim_end_matches(separe);
            let adresse = mot.trim_end_matches('.');
            match adresse.split_once('@') {
                Some((compte, hote)) if !compte.is_empty() && hote.contains('.') => {
                    format!("<e-mail>{}", morceau.get(adresse.len()..).unwrap_or_default())
                }
                _ => morceau.to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use aria_coeur::diagnostic::{Contexte, texte_sans_reglages_propres};

    use super::*;
    use crate::parametres::ParametresSmtp;

    const PRIVES: [&str; 5] = [
        "coffre.exemple.org",
        "moi@perso.exemple",
        "smtp.fournisseur.exemple",
        "envoi@perso.exemple",
        "D:\\Copies privees",
    ];

    fn regles() -> Parametres {
        Parametres {
            domaine: PRIVES[0].to_owned(),
            email: PRIVES[1].to_owned(),
            dossier_sauvegarde: PRIVES[4].to_owned(),
            smtp: Some(ParametresSmtp {
                hote: PRIVES[2].to_owned(),
                utilisateur: PRIVES[3].to_owned(),
                de: PRIVES[3].to_owned(),
                ..ParametresSmtp::default()
            }),
            ..Parametres::default()
        }
    }

    #[test]
    fn le_diagnostic_ne_recopie_aucune_valeur_privee() {
        let temp = tempfile::tempdir().unwrap();
        let dossier = Dossier::a(temp.path());
        dossier.preparer().unwrap();
        Reglages::modifier(&dossier, |r| r.regler_l_appli(&regles()).unwrap()).unwrap();
        consigner(
            &dossier,
            "ip",
            "Adresse de coffre.exemple.org publiée : 192.168.1.20",
        );
        consigner(
            &dossier,
            "certificat",
            "non obtenu : zone de _acme-challenge.Coffre.Exemple.org introuvable",
        );
        consigner(
            &dossier,
            "services",
            "e-mail de test : smtp.fournisseur.exemple refuse <ami@ailleurs.exemple>.",
        );
        consigner(
            &dossier,
            "sauvegarde",
            "dossier des sauvegardes : D:\\Copies privees",
        );
        consigner(
            &dossier,
            "certificat",
            "compte de moi@perso.exemple, envoi par envoi@perso.exemple",
        );

        let texte = texte_sans_reglages_propres(&dossier, &Contexte::default());
        for prive in PRIVES.iter().chain(&["ami@ailleurs.exemple", "Copies privees"]) {
            assert!(
                !texte.to_lowercase().contains(&prive.to_lowercase()),
                "{prive} : {texte}"
            );
        }
        assert!(
            texte.contains("Adresse de <domaine> publiée : 192.168.1.20"),
            "{texte}"
        );
        assert!(texte.contains("<serveur d'envoi> refuse <<e-mail>>."), "{texte}");
    }

    #[test]
    fn sans_reglage_le_message_reste_entier() {
        let message = "arrêté : le relais n'écoute plus @ 127.0.0.1";
        assert_eq!(masquer(message, &Parametres::default()), message);
    }
}
