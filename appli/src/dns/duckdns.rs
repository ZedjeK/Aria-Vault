//! DuckDNS : une seule adresse, `https://www.duckdns.org/update`, qui reçoit le jeton **dans l'adresse** (c'est son
//! API). Elle ne tient qu'un enregistrement TXT par sous-domaine, que DuckDNS sert aussi pour
//! `_acme-challenge.<sous-domaine>.duckdns.org` : poser écrase, retirer efface.
//!
//! La réponse est `OK` (puis l'adresse IP et `UPDATED` ou `NOCHANGE` avec `verbose=true`) ou `KO`.

use std::net::Ipv4Addr;
use std::sync::Arc;

use super::http::{Http, Methode, Requete};
use super::{Dns, ErreurDns, Identifiants, Pose, encoder, expurger};

const FOURNISSEUR: &str = "DuckDNS";
const SUFFIXE: &str = ".duckdns.org";
const ADRESSE: &str = "https://www.duckdns.org/update";

pub struct DuckDns {
    http: Arc<dyn Http>,
    jeton: String,
}

impl DuckDns {
    pub fn new(http: Arc<dyn Http>, identifiants: &Identifiants) -> Self {
        Self {
            http,
            jeton: identifiants.get("jeton").to_owned(),
        }
    }

    /// Une mise à jour du sous-domaine ; `suite` s'ajoute à l'adresse (`txt=…` ou `clear=true`).
    fn mettre_a_jour(&self, sous_domaine: &str, suite: &str) -> Result<(), ErreurDns> {
        let url = format!(
            "{ADRESSE}?domains={}&token={}&{suite}&verbose=true",
            encoder(sous_domaine),
            encoder(&self.jeton)
        );
        let requete = Requete {
            methode: Methode::Get,
            url,
            entetes: Vec::new(),
            corps: None,
        };
        let reponse = self.http.envoyer(&requete).map_err(|cause| ErreurDns::Reseau {
            fournisseur: FOURNISSEUR,
            cause,
        })?;
        if reponse.statut == 200 && reponse.corps.trim_start().starts_with("OK") {
            return Ok(());
        }
        let detail = if reponse.statut == 200 {
            // « KO » : DuckDNS ne dit pas pourquoi (jeton, domaine, ou trop de requêtes).
            format!(
                " : {}",
                expurger(reponse.corps.trim(), &[&self.jeton])
                    .chars()
                    .take(40)
                    .collect::<String>()
            )
        } else {
            String::new()
        };
        Err(ErreurDns::Refus {
            fournisseur: FOURNISSEUR,
            statut: reponse.statut,
            detail,
        })
    }
}

/// Le sous-domaine : `exemple` pour `exemple.duckdns.org`.
fn sous_domaine(domaine: &str) -> Result<&str, ErreurDns> {
    domaine
        .strip_suffix(SUFFIXE)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ErreurDns::ZoneIntrouvable {
            fournisseur: FOURNISSEUR,
            domaine: domaine.to_owned(),
        })
}

impl Dns for DuckDns {
    fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns> {
        let sous = sous_domaine(domaine)?;
        self.mettre_a_jour(sous, &format!("txt={}", encoder(valeur)))?;
        Ok(Pose {
            zone: sous.to_owned(),
            id: String::new(),
        })
    }

    fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns> {
        self.mettre_a_jour(&pose.zone, "clear=true")
    }

    /// DuckDNS ne lit pas sans modifier : l'adresse publiée se lit par une requête DNS publique.
    fn lire_a(&self, _domaine: &str) -> Result<Option<Ipv4Addr>, ErreurDns> {
        Ok(None)
    }

    fn publier_a(&self, domaine: &str, ip: Ipv4Addr) -> Result<(), ErreurDns> {
        self.mettre_a_jour(sous_domaine(domaine)?, &format!("ip={ip}"))
    }

    fn lecture_par_dns_public(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::ErreurHttp;
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const JETON: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

    fn client(faux: &Arc<Faux>) -> DuckDns {
        let saisie = BTreeMap::from([("jeton".to_owned(), JETON.to_owned())]);
        let ids = valider(Fournisseur::DuckDns, &saisie).unwrap();
        DuckDns::new(faux.clone(), &ids)
    }

    #[test]
    fn poser_envoie_le_txt_au_sous_domaine() {
        let faux = Arc::new(Faux::new(vec![ok("OK\n203.0.113.7\n\nUPDATED")]));
        let pose = client(&faux)
            .poser_txt("exemple.duckdns.org", "abc-DEF_123")
            .unwrap();
        assert_eq!(
            pose,
            Pose {
                zone: "exemple".to_owned(),
                id: String::new()
            }
        );
        let requetes = faux.requetes();
        assert_eq!(requetes.len(), 1);
        assert_eq!(requetes[0].methode, Methode::Get);
        assert_eq!(
            requetes[0].url,
            format!(
                "https://www.duckdns.org/update?domains=exemple&token={JETON}&txt=abc-DEF_123&verbose=true"
            )
        );
    }

    #[test]
    fn retirer_efface_le_txt() {
        let faux = Arc::new(Faux::new(vec![ok("OK\n\n\nUPDATED")]));
        client(&faux)
            .retirer_txt(&Pose {
                zone: "exemple".to_owned(),
                id: String::new(),
            })
            .unwrap();
        assert_eq!(
            faux.requetes()[0].url,
            format!("https://www.duckdns.org/update?domains=exemple&token={JETON}&clear=true&verbose=true")
        );
    }

    #[test]
    fn un_ko_est_un_refus_sans_le_jeton() {
        let faux = Arc::new(Faux::new(vec![ok("KO")]));
        let erreur = client(&faux).poser_txt("exemple.duckdns.org", "v").unwrap_err();
        assert_eq!(
            erreur,
            ErreurDns::Refus {
                fournisseur: "DuckDNS",
                statut: 200,
                detail: " : KO".to_owned()
            }
        );
        assert!(!format!("{erreur} {erreur:?}").contains(JETON));
    }

    #[test]
    fn une_reponse_qui_recopie_le_jeton_ne_le_laisse_pas_passer() {
        // Ce que la 0.8.x a écrit dans son journal : l'adresse de mise à jour, jeton compris.
        let echo = format!("KO url: [https://www.duckdns.org/update?domains=x&token={JETON}&txt=zz]");
        let faux = Arc::new(Faux::new(vec![ok(&echo)]));
        let erreur = client(&faux).poser_txt("exemple.duckdns.org", "v").unwrap_err();
        assert!(!format!("{erreur} {erreur:?}").contains(JETON), "{erreur}");
    }

    #[test]
    fn un_statut_d_erreur_et_une_panne_reseau_sont_dits_sans_adresse() {
        let faux = Arc::new(Faux::new(vec![
            statut(503, "indisponible"),
            Err(ErreurHttp::Delai),
        ]));
        let c = client(&faux);
        let refus = c.poser_txt("exemple.duckdns.org", "v").unwrap_err();
        assert_eq!(
            refus,
            ErreurDns::Refus {
                fournisseur: "DuckDNS",
                statut: 503,
                detail: String::new()
            }
        );
        let reseau = c.poser_txt("exemple.duckdns.org", "v").unwrap_err();
        assert_eq!(
            reseau,
            ErreurDns::Reseau {
                fournisseur: "DuckDNS",
                cause: ErreurHttp::Delai
            }
        );
        assert_eq!(reseau.to_string(), "DuckDNS : délai dépassé");
    }

    #[test]
    fn un_domaine_qui_n_est_pas_a_duckdns_n_envoie_rien() {
        let faux = Arc::new(Faux::new(vec![]));
        let erreur = client(&faux).poser_txt("exemple.fr", "v").unwrap_err();
        assert!(matches!(erreur, ErreurDns::ZoneIntrouvable { .. }));
        assert!(faux.requetes().is_empty());
        assert!(client(&faux).poser_txt(".duckdns.org", "v").is_err());
    }
}

#[cfg(test)]
mod tests_adresse {
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const JETON: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

    fn client(faux: &Arc<Faux>) -> DuckDns {
        let saisie = BTreeMap::from([("jeton".to_owned(), JETON.to_owned())]);
        DuckDns::new(faux.clone(), &valider(Fournisseur::DuckDns, &saisie).unwrap())
    }

    #[test]
    fn publier_envoie_l_adresse_au_sous_domaine() {
        let faux = Arc::new(Faux::new(vec![ok("OK\n192.168.1.77\n\nUPDATED")]));
        client(&faux)
            .publier_a("exemple.duckdns.org", Ipv4Addr::new(192, 168, 1, 77))
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r.len(), 1);
        assert_eq!(
            r[0].url,
            format!(
                "https://www.duckdns.org/update?domains=exemple&token={JETON}&ip=192.168.1.77&verbose=true"
            )
        );
        assert_eq!(r[0].methode, Methode::Get);
    }

    #[test]
    fn un_ko_est_dit_sans_le_jeton() {
        let faux = Arc::new(Faux::new(vec![ok("KO")]));
        let erreur = client(&faux)
            .publier_a("exemple.duckdns.org", Ipv4Addr::new(192, 168, 1, 77))
            .unwrap_err();
        assert!(matches!(erreur, ErreurDns::Refus { .. }), "{erreur}");
        assert!(!format!("{erreur} {erreur:?}").contains(JETON));
        let faux = Arc::new(Faux::new(vec![statut(500, "")]));
        assert!(
            client(&faux)
                .publier_a("exemple.duckdns.org", Ipv4Addr::new(10, 0, 0, 1))
                .is_err()
        );
    }

    #[test]
    fn un_domaine_qui_n_est_pas_a_duckdns_est_refuse_sans_requete() {
        let faux = Arc::new(Faux::new(vec![]));
        let erreur = client(&faux)
            .publier_a("vault.exemple.fr", Ipv4Addr::new(10, 0, 0, 1))
            .unwrap_err();
        assert!(matches!(erreur, ErreurDns::ZoneIntrouvable { .. }), "{erreur}");
        assert!(faux.requetes().is_empty());
    }

    #[test]
    fn duckdns_se_lit_par_une_requete_dns_publique_pas_par_son_api() {
        let faux = Arc::new(Faux::new(vec![]));
        let c = client(&faux);
        assert!(c.lecture_par_dns_public());
        assert_eq!(c.lire_a("exemple.duckdns.org").unwrap(), None);
        assert!(
            faux.requetes().is_empty(),
            "aucune requête : lire modifierait l'enregistrement"
        );
    }
}
