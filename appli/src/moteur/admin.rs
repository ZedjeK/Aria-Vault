//! Le panneau `/admin` de Vaultwarden reste fermé.
//!
//! Vaultwarden range les réglages faits dans ce panneau dans `data\config.json`, et ils priment sur l'environnement :
//! `admin_token` le protège par un jeton, `disable_admin_token` l'ouvre sans aucune authentification. Aria n'en fixe
//! aucun. Un `config.json` venu d'un coffre importé, d'une sauvegarde d'avant Aria ou copié à la main pourrait pourtant
//! en porter un, et rouvrir `/admin` à travers le HTTPS : ils sont retirés à chaque lancement, et Vaultwarden ne
//! démarre pas si c'est impossible.

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Map, Value};

use super::Erreur;

/// Les réglages de `config.json` qui ouvriraient `/admin`.
const CLES_ADMIN: &[&str] = &["admin_token", "disable_admin_token"];

/// Retire de `<donnees>\config.json` les réglages qui rouvriraient `/admin`, et rend ceux qui ont été retirés (triés ;
/// aucun si le fichier est absent ou déjà sain). Les autres réglages sont gardés tels quels.
///
/// # Errors
/// Un `config.json` illisible, qui n'est pas un objet JSON, ou qui ne peut pas être réécrit : Vaultwarden ne doit pas
/// démarrer sur un fichier qu'Aria n'a pas pu vérifier.
pub fn fermer(donnees: &Path) -> Result<Vec<String>, Erreur> {
    let chemin = donnees.join("config.json");
    let texte = match fs::read_to_string(&chemin) {
        Ok(texte) => texte,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Erreur::fichier("lecture de", chemin, e)),
    };
    let illisible = |detail: String| {
        Erreur::Config(format!(
            "data\\config.json est illisible, impossible de vérifier que le panneau /admin reste fermé (corrige ou \
             supprime ce fichier) : {detail}"
        ))
    };
    let mut reglages: Map<String, Value> = match serde_json::from_str(&texte) {
        Ok(Value::Object(reglages)) => reglages,
        Ok(_) => return Err(illisible("ce n'est pas un objet JSON".to_owned())),
        Err(e) => return Err(illisible(e.to_string())),
    };

    // Toutes les casses : rien ne doit pouvoir passer entre les mailles.
    let mut retirees: Vec<String> = reglages
        .keys()
        .filter(|cle| CLES_ADMIN.iter().any(|admin| cle.eq_ignore_ascii_case(admin)))
        .cloned()
        .collect();
    if retirees.is_empty() {
        return Ok(retirees);
    }
    for cle in &retirees {
        reglages.remove(cle);
    }
    retirees.sort();

    let propre = serde_json::to_string_pretty(&reglages).map_err(|e| Erreur::Config(e.to_string()))?;
    aria_coeur::donnees::ecrire_entier(&chemin, propre.as_bytes()).map_err(|e| {
        Erreur::Config(format!(
            "data\\config.json ne peut pas être réécrit sans le jeton /admin : {e}"
        ))
    })?;
    Ok(retirees)
}

/// Ce que `fermer` a retiré, dit à l'utilisateur.
pub fn message(retirees: &[String]) -> String {
    format!(
        "Panneau /admin de Vaultwarden laissé fermé : {} retiré de data\\config.json (Aria Vault ne l'expose jamais \
         à travers le HTTPS)",
        retirees.join(" et ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avec_config(texte: &str) -> tempfile::TempDir {
        let dossier = tempfile::tempdir().unwrap();
        fs::write(dossier.path().join("config.json"), texte).unwrap();
        dossier
    }

    fn relire(dossier: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(dossier.join("config.json")).unwrap()).unwrap()
    }

    #[test]
    fn sans_config_json_il_n_y_a_rien_a_faire() {
        let dossier = tempfile::tempdir().unwrap();
        assert_eq!(fermer(dossier.path()).unwrap(), Vec::<String>::new());
        assert!(!dossier.path().join("config.json").exists());
    }

    #[test]
    fn un_config_json_sain_n_est_pas_touche() {
        let texte = "{\"domain\":\"https://x.org\",   \"signups_allowed\":false}";
        let dossier = avec_config(texte);
        assert_eq!(fermer(dossier.path()).unwrap(), Vec::<String>::new());
        assert_eq!(
            fs::read_to_string(dossier.path().join("config.json")).unwrap(),
            texte
        );
    }

    #[test]
    fn le_jeton_et_la_desactivation_du_jeton_sont_retires_et_le_reste_garde() {
        let dossier = avec_config(
            r#"{"admin_token":"$argon2id$...","disable_admin_token":true,"domain":"https://x.org","signups_allowed":false,"smtp_port":587}"#,
        );
        let retirees = fermer(dossier.path()).unwrap();
        assert_eq!(retirees, ["admin_token", "disable_admin_token"]);
        let reglages = relire(dossier.path());
        assert_eq!(reglages["domain"], "https://x.org");
        assert_eq!(reglages["signups_allowed"], false);
        assert_eq!(reglages["smtp_port"], 587);
        assert!(reglages.get("admin_token").is_none());
        assert!(reglages.get("disable_admin_token").is_none());
        assert!(!dossier.path().join("config.json.tmp").exists());
    }

    #[test]
    fn toutes_les_casses_sont_retirees() {
        let dossier = avec_config(r#"{"ADMIN_TOKEN":"x","Disable_Admin_Token":true,"autre":1}"#);
        let retirees = fermer(dossier.path()).unwrap();
        assert_eq!(retirees, ["ADMIN_TOKEN", "Disable_Admin_Token"]);
        let reglages = relire(dossier.path());
        assert_eq!(reglages.as_object().unwrap().len(), 1);
        assert_eq!(reglages["autre"], 1);
    }

    #[test]
    fn une_deuxieme_fermeture_ne_retire_plus_rien() {
        let dossier = avec_config(r#"{"admin_token":"x"}"#);
        assert_eq!(fermer(dossier.path()).unwrap().len(), 1);
        assert_eq!(fermer(dossier.path()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn un_config_json_illisible_est_une_erreur_et_reste_intact() {
        for texte in ["{ pas du json", "[1, 2]", "\"texte\"", "42", ""] {
            let dossier = avec_config(texte);
            let Err(Erreur::Config(message)) = fermer(dossier.path()) else {
                panic!("{texte:?} aurait dû être refusé");
            };
            assert!(message.contains("/admin reste fermé"), "{message}");
            assert_eq!(
                fs::read_to_string(dossier.path().join("config.json")).unwrap(),
                texte
            );
        }
    }

    #[test]
    fn le_message_cite_ce_qui_a_ete_retire() {
        let m = message(&["admin_token".to_owned(), "disable_admin_token".to_owned()]);
        assert!(m.contains("admin_token et disable_admin_token"), "{m}");
        assert!(m.contains("/admin"), "{m}");
    }
}
