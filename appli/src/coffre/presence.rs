//! Ce que le coffre dit de lui à l'icône de notification, et l'adresse qui l'ouvre dans le navigateur.
//!
//! Deux fonctions pures, que les tests couvrent : [`du_coffre`] (les textes de l'icône, de son infobulle et du bloc
//! « État » de son menu) et [`adresse`] (ce que « Ouvrir le coffre » ouvre).
//!
//! L'icône ne reçoit que ce qui est **actif** et ce qui est **à regarder**. Ce que l'appli fait en ce moment et les
//! mises à jour sont posés par le socle : ne pas les écraser.

use aria_coeur::fenetre::icone::EntreeMenu;

use super::{Attente, EtatCoffre, EtatMoteur, EtatRelais};
use crate::dns::{Fournisseur, normaliser_domaine};

/// L'identifiant de la ligne « Ouvrir le coffre » du menu de l'icône.
pub const OUVRIR: &str = "ouvrir-le-coffre";

/// Les lignes d'Aria Vault dans le menu de l'icône, bloc « Agir sans ouvrir ».
pub const MENU: &[EntreeMenu] = &[EntreeMenu::agir(OUVRIR, "Ouvrir le coffre")];

/// Les textes de l'icône : courts, en minuscules, comme le socle les attend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Presence {
    pub actif: Option<String>,
    pub attention: Option<String>,
}

/// Ce que l'icône montre pour cet état du coffre.
pub fn du_coffre(etat: &EtatCoffre) -> Presence {
    let actif = match (&etat.moteur, &etat.relais) {
        (EtatMoteur::Actif { .. }, EtatRelais::Actif) => Some("coffre en marche, joignable en HTTPS"),
        (EtatMoteur::Actif { .. }, _) => Some("coffre en marche, sur ce PC seulement"),
        _ => None,
    };
    // Une seule chose à regarder à la fois, la plus grave d'abord.
    let attention = match (&etat.attente, &etat.moteur, &etat.relais) {
        (Some(Attente::AncienneVersion { .. }), _, _) => Some("une ancienne version est à fermer"),
        (Some(Attente::Reprise), _, _) => Some("tes données sont à reprendre"),
        (None, EtatMoteur::EnEchec { .. }, _) => Some("vaultwarden s'est arrêté"),
        (None, EtatMoteur::Actif { .. }, EtatRelais::EnEchec { .. }) => Some("le relais HTTPS est en échec"),
        (None, EtatMoteur::Actif { .. }, EtatRelais::SansCertificat) => Some("pas de certificat valide"),
        (None, EtatMoteur::Actif { .. }, _) if etat.prochaine_tentative.is_some() => {
            Some("le certificat n'a pas pu être renouvelé")
        }
        _ => None,
    };
    Presence {
        actif: actif.map(str::to_owned),
        attention: attention.map(str::to_owned),
    }
}

/// L'adresse que « Ouvrir le coffre » ouvre : celle du domaine quand le relais HTTPS sert, sinon celle de ce PC.
///
/// Le domaine est revalidé ici : il vient d'un fichier de réglages que l'on peut modifier à la main, et il part vers
/// l'Explorateur.
///
/// # Errors
/// Le coffre est arrêté.
pub fn adresse(etat: &EtatCoffre, fournisseur: Fournisseur, domaine: &str) -> Result<String, String> {
    let EtatMoteur::Actif { port, .. } = etat.moteur else {
        return Err("le coffre est arrêté : démarre-le d'abord".to_owned());
    };
    if etat.relais == EtatRelais::Actif
        && let Ok(domaine) = normaliser_domaine(fournisseur, domaine)
    {
        return Ok(format!("https://{domaine}"));
    }
    Ok(format!("http://127.0.0.1:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat(moteur: EtatMoteur, relais: EtatRelais) -> EtatCoffre {
        EtatCoffre {
            attente: None,
            moteur,
            relais,
            certificat: None,
            prochaine_tentative: None,
            certificat_message: None,
        }
    }

    fn en_marche() -> EtatMoteur {
        EtatMoteur::Actif { pid: 1, port: 8000 }
    }

    #[test]
    fn un_coffre_servi_en_https_rend_l_icone_active_sans_rien_a_regarder() {
        let presence = du_coffre(&etat(en_marche(), EtatRelais::Actif));
        assert_eq!(
            presence.actif.as_deref(),
            Some("coffre en marche, joignable en HTTPS")
        );
        assert_eq!(presence.attention, None);
    }

    #[test]
    fn un_coffre_arrete_laisse_l_icone_au_repos() {
        assert_eq!(
            du_coffre(&etat(EtatMoteur::Arrete, EtatRelais::Arrete)),
            Presence::default()
        );
    }

    #[test]
    fn sans_certificat_l_icone_est_active_et_le_dit() {
        let presence = du_coffre(&etat(en_marche(), EtatRelais::SansCertificat));
        assert_eq!(
            presence.actif.as_deref(),
            Some("coffre en marche, sur ce PC seulement")
        );
        assert_eq!(presence.attention.as_deref(), Some("pas de certificat valide"));
    }

    #[test]
    fn un_vaultwarden_arrete_tout_seul_est_a_regarder() {
        let moteur = EtatMoteur::EnEchec {
            message: "détail".to_owned(),
        };
        let presence = du_coffre(&etat(moteur, EtatRelais::Arrete));
        assert_eq!(presence.actif, None);
        assert_eq!(presence.attention.as_deref(), Some("vaultwarden s'est arrêté"));
    }

    #[test]
    fn un_renouvellement_rate_est_a_regarder_sans_eteindre_l_icone() {
        let mut e = etat(en_marche(), EtatRelais::Actif);
        e.prochaine_tentative = Some(10);
        let presence = du_coffre(&e);
        assert!(presence.actif.is_some());
        assert_eq!(
            presence.attention.as_deref(),
            Some("le certificat n'a pas pu être renouvelé")
        );
    }

    #[test]
    fn une_attente_de_l_utilisateur_passe_avant_le_reste() {
        let mut e = etat(EtatMoteur::Arrete, EtatRelais::Arrete);
        e.attente = Some(Attente::Reprise);
        assert_eq!(
            du_coffre(&e).attention.as_deref(),
            Some("tes données sont à reprendre")
        );
    }

    #[test]
    fn le_coffre_servi_s_ouvre_par_son_domaine() {
        let adresse = adresse(
            &etat(en_marche(), EtatRelais::Actif),
            Fournisseur::DuckDns,
            "exemple.duckdns.org",
        );
        assert_eq!(adresse.as_deref(), Ok("https://exemple.duckdns.org"));
    }

    #[test]
    fn sans_relais_ou_avec_un_domaine_douteux_il_s_ouvre_sur_ce_pc() {
        let local = Ok("http://127.0.0.1:8000".to_owned());
        let sans_relais = etat(en_marche(), EtatRelais::SansCertificat);
        assert_eq!(
            adresse(&sans_relais, Fournisseur::DuckDns, "exemple.duckdns.org"),
            local
        );
        let servi = etat(en_marche(), EtatRelais::Actif);
        for douteux in [
            "",
            "a.duckdns.org/chemin",
            "a.duckdns.org&calc",
            "exemple.duckdns.org:80@mal",
        ] {
            assert_eq!(adresse(&servi, Fournisseur::DuckDns, douteux), local, "{douteux}");
        }
    }

    #[test]
    fn un_coffre_arrete_ne_s_ouvre_pas() {
        let arrete = etat(EtatMoteur::Arrete, EtatRelais::Arrete);
        assert!(adresse(&arrete, Fournisseur::DuckDns, "exemple.duckdns.org").is_err());
    }
}
