//! Une aide pour les tests qui chiffrent avec la vraie protection du socle.
//!
//! Le socle ne chiffre qu'une fois l'identité de l'appli définie, et le premier appel qui la lit fige pour tout le
//! processus l'identité « Essai » des tests : selon l'ordre des tests, `identite::definir` échouerait. Un test qui a
//! besoin de la vraie identité se relance donc seul, dans un processus neuf, où elle est définie avant tout le reste.

/// Le témoin du processus relancé.
const SEUL: &str = "ARIA_ESSAI_SEUL";

/// Joue `essai` avec l'identité d'Aria Vault. `module` est `module_path!()`, `nom` le nom de la fonction de test.
pub fn avec_l_identite_de_l_appli(module: &str, nom: &str, essai: impl FnOnce()) {
    if std::env::var_os(SEUL).is_some() {
        aria_coeur::identite::definir(crate::IDENTITE).unwrap();
        essai();
        return;
    }
    // Le lanceur de tests nomme un test sans le nom de la crate.
    let chemin = module.split_once("::").map_or(module, |(_, reste)| reste);
    let sortie = std::process::Command::new(std::env::current_exe().unwrap())
        .args([&format!("{chemin}::{nom}"), "--exact", "--test-threads=1"])
        .env(SEUL, "1")
        .output()
        .unwrap();
    let texte = String::from_utf8_lossy(&sortie.stdout);
    // « 1 passed » : un nom mal écrit lancerait zéro test et réussirait quand même.
    assert!(
        sortie.status.success() && texte.contains("1 passed"),
        "l'essai relancé seul a échoué :\n{texte}"
    );
}
