//! deSEC : API REST, jeton en `Authorization: Token`. La zone qui porte le défi se demande à l'API
//! (`GET /domains/?owns_qname=…`). Poser et retirer passent par la même requête, `PATCH` sur la liste des
//! enregistrements de la zone, qui crée ou remplace un ensemble (`records` rempli) ou le supprime (`records` vide).
//! deSEC impose un cache d'au moins une heure (`ttl` 3600).

use std::sync::Arc;

use serde_json::{Value, json};

use super::http::{Http, Methode, Reponse, Requete};
use super::{Dns, ErreurDns, Identifiants, Pose, encoder, nom_du_defi, refus, relatif};

const FOURNISSEUR: &str = "deSEC";
const API: &str = "https://desec.io/api/v1";
/// Le minimum de deSEC.
const TTL: u32 = 3600;

pub struct Desec {
    http: Arc<dyn Http>,
    jeton: String,
}

impl Desec {
    pub fn new(http: Arc<dyn Http>, identifiants: &Identifiants) -> Self {
        Self {
            http,
            jeton: identifiants.get("jeton").to_owned(),
        }
    }

    fn appeler(&self, methode: Methode, chemin: &str, corps: Option<&Value>) -> Result<Reponse, ErreurDns> {
        let requete = Requete {
            methode,
            url: format!("{API}{chemin}"),
            entetes: vec![
                ("Authorization".to_owned(), format!("Token {}", self.jeton)),
                ("Content-Type".to_owned(), "application/json".to_owned()),
            ],
            corps: corps.map(Value::to_string),
        };
        self.http.envoyer(&requete).map_err(|cause| ErreurDns::Reseau {
            fournisseur: FOURNISSEUR,
            cause,
        })
    }

    fn refuser(&self, reponse: &Reponse) -> ErreurDns {
        refus(FOURNISSEUR, reponse, &[&self.jeton])
    }

    /// Remplace (ou, `records` vide, supprime) l'ensemble TXT de ce nom.
    fn regler(&self, zone: &str, nom_relatif: &str, records: &[String]) -> Result<(), ErreurDns> {
        let corps = json!([{ "subname": nom_relatif, "type": "TXT", "ttl": TTL, "records": records }]);
        let reponse = self.appeler(
            Methode::Patch,
            &format!("/domains/{}/rrsets/", encoder(zone)),
            Some(&corps),
        )?;
        if (200..300).contains(&reponse.statut) {
            Ok(())
        } else {
            Err(self.refuser(&reponse))
        }
    }
}

impl Dns for Desec {
    fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns> {
        let defi = nom_du_defi(domaine);
        let reponse = self.appeler(
            Methode::Get,
            &format!("/domains/?owns_qname={}", encoder(&defi)),
            None,
        )?;
        if reponse.statut != 200 {
            return Err(self.refuser(&reponse));
        }
        let zone = serde_json::from_str::<Value>(&reponse.corps)
            .ok()
            .and_then(|j| {
                j.as_array()?
                    .first()?
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .ok_or_else(|| ErreurDns::ZoneIntrouvable {
                fournisseur: FOURNISSEUR,
                domaine: domaine.to_owned(),
            })?;
        let nom_relatif = relatif(&defi, &zone);
        // Un TXT s'écrit entre guillemets chez deSEC.
        self.regler(&zone, &nom_relatif, &[format!("\"{valeur}\"")])?;
        Ok(Pose {
            zone,
            id: nom_relatif,
        })
    }

    fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns> {
        self.regler(&pose.zone, &pose.id, &[])
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const JETON: &str = "desec-jeton-secret-9876";

    fn client(faux: &Arc<Faux>) -> Desec {
        let saisie = BTreeMap::from([("jeton".to_owned(), JETON.to_owned())]);
        Desec::new(faux.clone(), &valider(Fournisseur::Desec, &saisie).unwrap())
    }

    #[test]
    fn la_zone_est_demandee_a_l_api_puis_le_txt_est_pose() {
        let faux = Arc::new(Faux::new(vec![
            ok(r#"[{"name":"exemple.fr","minimum_ttl":3600}]"#),
            ok("[]"),
        ]));
        let pose = client(&faux)
            .poser_txt("vault.exemple.fr", "valeur-du-defi")
            .unwrap();
        assert_eq!(
            pose,
            Pose {
                zone: "exemple.fr".to_owned(),
                id: "_acme-challenge.vault".to_owned()
            }
        );
        let r = faux.requetes();
        assert_eq!(r[0].methode, Methode::Get);
        assert_eq!(
            r[0].url,
            "https://desec.io/api/v1/domains/?owns_qname=_acme-challenge.vault.exemple.fr"
        );
        assert_eq!(r[1].methode, Methode::Patch);
        assert_eq!(r[1].url, "https://desec.io/api/v1/domains/exemple.fr/rrsets/");
        let corps: Value = serde_json::from_str(r[1].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!([{ "subname": "_acme-challenge.vault", "type": "TXT", "ttl": 3600, "records": ["\"valeur-du-defi\""] }])
        );
        for requete in &r {
            assert!(
                requete
                    .entetes
                    .contains(&("Authorization".to_owned(), format!("Token {JETON}")))
            );
        }
    }

    #[test]
    fn un_domaine_a_la_racine_de_la_zone_donne_un_nom_relatif_court() {
        let faux = Arc::new(Faux::new(vec![ok(r#"[{"name":"exemple.dedyn.io"}]"#), ok("[]")]));
        let pose = client(&faux).poser_txt("exemple.dedyn.io", "v").unwrap();
        assert_eq!(pose.id, "_acme-challenge");
    }

    #[test]
    fn retirer_envoie_un_ensemble_vide() {
        let faux = Arc::new(Faux::new(vec![ok("[]")]));
        client(&faux)
            .retirer_txt(&Pose {
                zone: "exemple.fr".to_owned(),
                id: "_acme-challenge.vault".to_owned(),
            })
            .unwrap();
        let corps: Value = serde_json::from_str(faux.requetes()[0].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!([{ "subname": "_acme-challenge.vault", "type": "TXT", "ttl": 3600, "records": [] }])
        );
    }

    #[test]
    fn sans_zone_qui_la_porte_rien_n_est_pose() {
        let faux = Arc::new(Faux::new(vec![ok("[]")]));
        let erreur = client(&faux).poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert!(matches!(erreur, ErreurDns::ZoneIntrouvable { .. }), "{erreur}");
        assert_eq!(faux.requetes().len(), 1);
    }

    #[test]
    fn un_jeton_refuse_ou_un_quota_depasse_sont_dits_sans_le_jeton() {
        let faux = Arc::new(Faux::new(vec![
            statut(401, &format!(r#"{{"detail":"Invalid token. {JETON}"}}"#)),
            ok(r#"[{"name":"exemple.fr"}]"#),
            statut(
                429,
                r#"{"detail":"Request was throttled. Expected available in 3 seconds."}"#,
            ),
        ]));
        let c = client(&faux);
        let refuse = c.poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert_eq!(
            refuse,
            ErreurDns::Refus {
                fournisseur: "deSEC",
                statut: 401,
                detail: " : Invalid token. ***".to_owned()
            }
        );
        assert!(!format!("{refuse} {refuse:?}").contains(JETON));
        let quota = c.poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert!(
            quota.to_string().contains("HTTP 429") && quota.to_string().contains("throttled"),
            "{quota}"
        );
    }
}
