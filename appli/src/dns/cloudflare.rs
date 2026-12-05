//! Cloudflare : API v4, jeton en `Authorization: Bearer`. La zone se trouve en remontant les étiquettes du domaine
//! (`GET /zones?name=…`), ce qui demande au jeton le droit « Zone · Zone · Read » en plus de « Zone · DNS · Edit ».
//! L'enregistrement TXT se crée par `POST` (son identifiant est gardé) et se retire par `DELETE`.

use std::net::Ipv4Addr;
use std::sync::Arc;

use serde_json::{Value, json};

use super::http::{Http, Methode, Reponse, Requete};
use super::{Dns, ErreurDns, Identifiants, Pose, encoder, nom_du_defi, refus, zones_candidates};

const FOURNISSEUR: &str = "Cloudflare";
const API: &str = "https://api.cloudflare.com/client/v4";
/// Le délai de cache de l'enregistrement, en secondes (le minimum de Cloudflare hors « automatique » est 60).
const TTL: u32 = 120;
/// Le délai de cache de l'enregistrement A du domaine : court, pour qu'un changement d'adresse soit suivi vite.
const TTL_A: u32 = 60;

pub struct Cloudflare {
    http: Arc<dyn Http>,
    jeton: String,
}

impl Cloudflare {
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
                ("Authorization".to_owned(), format!("Bearer {}", self.jeton)),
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

    /// L'identifiant de la zone qui porte ce domaine : la plus précise, en remontant.
    fn zone(&self, domaine: &str) -> Result<String, ErreurDns> {
        for candidate in zones_candidates(domaine) {
            let reponse = self.appeler(
                Methode::Get,
                &format!("/zones?name={}", encoder(&candidate)),
                None,
            )?;
            if reponse.statut != 200 {
                return Err(self.refuser(&reponse));
            }
            let json: Value = serde_json::from_str(&reponse.corps).map_err(|_| ErreurDns::Reponse {
                fournisseur: FOURNISSEUR,
                quoi: "liste des zones illisible",
            })?;
            let trouvee = json
                .get("result")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|z| z.get("name").and_then(Value::as_str) == Some(candidate.as_str()))
                .and_then(|z| z.get("id"))
                .and_then(Value::as_str);
            if let Some(id) = trouvee {
                return Ok(id.to_owned());
            }
        }
        Err(ErreurDns::ZoneIntrouvable {
            fournisseur: FOURNISSEUR,
            domaine: domaine.to_owned(),
        })
    }

    /// L'enregistrement A du domaine dans la zone : son identifiant, et son adresse si elle se lit.
    fn enregistrement_a(
        &self,
        zone: &str,
        domaine: &str,
    ) -> Result<Option<(String, Option<Ipv4Addr>)>, ErreurDns> {
        let reponse = self.appeler(
            Methode::Get,
            &format!(
                "/zones/{}/dns_records?type=A&name={}",
                encoder(zone),
                encoder(domaine)
            ),
            None,
        )?;
        if reponse.statut != 200 {
            return Err(self.refuser(&reponse));
        }
        let json: Value = serde_json::from_str(&reponse.corps).map_err(|_| ErreurDns::Reponse {
            fournisseur: FOURNISSEUR,
            quoi: "liste des enregistrements illisible",
        })?;
        Ok(json
            .get("result")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| r.get("type").and_then(Value::as_str) == Some("A"))
            .find(|r| {
                r.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| n.eq_ignore_ascii_case(domaine))
            })
            .and_then(|r| {
                let id = r.get("id").and_then(Value::as_str)?.to_owned();
                let ip = r
                    .get("content")
                    .and_then(Value::as_str)
                    .and_then(|c| c.parse().ok());
                Some((id, ip))
            }))
    }
}

impl Dns for Cloudflare {
    fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns> {
        let zone = self.zone(domaine)?;
        let corps = json!({ "type": "TXT", "name": nom_du_defi(domaine), "content": valeur, "ttl": TTL });
        let reponse = self.appeler(Methode::Post, &format!("/zones/{zone}/dns_records"), Some(&corps))?;
        if !(200..300).contains(&reponse.statut) {
            return Err(self.refuser(&reponse));
        }
        let id = serde_json::from_str::<Value>(&reponse.corps)
            .ok()
            .and_then(|j| j.pointer("/result/id").and_then(Value::as_str).map(str::to_owned))
            .ok_or(ErreurDns::Reponse {
                fournisseur: FOURNISSEUR,
                quoi: "identifiant de l'enregistrement absent",
            })?;
        Ok(Pose { zone, id })
    }

    fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns> {
        let chemin = format!("/zones/{}/dns_records/{}", encoder(&pose.zone), encoder(&pose.id));
        let reponse = self.appeler(Methode::Delete, &chemin, None)?;
        // Déjà absent : c'est ce qu'on voulait.
        if (200..300).contains(&reponse.statut) || reponse.statut == 404 {
            Ok(())
        } else {
            Err(self.refuser(&reponse))
        }
    }

    fn lire_a(&self, domaine: &str) -> Result<Option<Ipv4Addr>, ErreurDns> {
        let zone = self.zone(domaine)?;
        Ok(self.enregistrement_a(&zone, domaine)?.and_then(|(_, ip)| ip))
    }

    fn publier_a(&self, domaine: &str, ip: Ipv4Addr) -> Result<(), ErreurDns> {
        let zone = self.zone(domaine)?;
        // `proxied` à faux : une adresse privée ne passe pas par le relais de Cloudflare.
        let corps = json!({ "type": "A", "name": domaine, "content": ip.to_string(), "ttl": TTL_A, "proxied": false });
        let reponse = match self.enregistrement_a(&zone, domaine)? {
            Some((id, _)) => self.appeler(
                Methode::Put,
                &format!("/zones/{}/dns_records/{}", encoder(&zone), encoder(&id)),
                Some(&corps),
            )?,
            None => self.appeler(
                Methode::Post,
                &format!("/zones/{}/dns_records", encoder(&zone)),
                Some(&corps),
            )?,
        };
        if (200..300).contains(&reponse.statut) {
            Ok(())
        } else {
            Err(self.refuser(&reponse))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::ErreurHttp;
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const JETON: &str = "cf-jeton-tres-secret-0123";

    fn client(faux: &Arc<Faux>) -> Cloudflare {
        let saisie = BTreeMap::from([("jeton".to_owned(), JETON.to_owned())]);
        Cloudflare::new(faux.clone(), &valider(Fournisseur::Cloudflare, &saisie).unwrap())
    }

    fn zones(noms: &[(&str, &str)]) -> String {
        let liste: Vec<Value> = noms
            .iter()
            .map(|(id, nom)| json!({ "id": id, "name": nom }))
            .collect();
        json!({ "success": true, "result": liste }).to_string()
    }

    #[test]
    fn la_zone_se_cherche_en_remontant_puis_le_txt_est_pose() {
        let faux = Arc::new(Faux::new(vec![
            ok(&zones(&[])),                         // vault.exemple.fr : pas une zone
            ok(&zones(&[("zone42", "exemple.fr")])), // exemple.fr : oui
            ok(r#"{"success":true,"result":{"id":"rec7"}}"#),
        ]));
        let pose = client(&faux)
            .poser_txt("vault.exemple.fr", "valeur-du-defi")
            .unwrap();
        assert_eq!(
            pose,
            Pose {
                zone: "zone42".to_owned(),
                id: "rec7".to_owned()
            }
        );
        let r = faux.requetes();
        assert_eq!(r.len(), 3);
        assert_eq!(
            r[0].url,
            "https://api.cloudflare.com/client/v4/zones?name=vault.exemple.fr"
        );
        assert_eq!(
            r[1].url,
            "https://api.cloudflare.com/client/v4/zones?name=exemple.fr"
        );
        assert_eq!(r[2].methode, Methode::Post);
        assert_eq!(
            r[2].url,
            "https://api.cloudflare.com/client/v4/zones/zone42/dns_records"
        );
        let corps: Value = serde_json::from_str(r[2].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!({ "type": "TXT", "name": "_acme-challenge.vault.exemple.fr", "content": "valeur-du-defi", "ttl": 120 })
        );
        for requete in &r {
            assert!(
                requete
                    .entetes
                    .contains(&("Authorization".to_owned(), format!("Bearer {JETON}")))
            );
        }
    }

    #[test]
    fn une_zone_dont_le_nom_differe_n_est_pas_prise_pour_la_bonne() {
        // L'API peut répondre une autre zone : seule celle qui porte exactement le nom demandé compte.
        let faux = Arc::new(Faux::new(vec![
            ok(&zones(&[("autre", "exemple.org")])),
            ok(&zones(&[])),
        ]));
        let erreur = client(&faux).poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert!(matches!(erreur, ErreurDns::ZoneIntrouvable { .. }), "{erreur}");
    }

    #[test]
    fn retirer_supprime_l_enregistrement_et_un_404_n_est_pas_une_erreur() {
        let faux = Arc::new(Faux::new(vec![ok(r#"{"success":true}"#), statut(404, "{}")]));
        let c = client(&faux);
        let pose = Pose {
            zone: "zone42".to_owned(),
            id: "rec7".to_owned(),
        };
        c.retirer_txt(&pose).unwrap();
        c.retirer_txt(&pose).unwrap();
        let r = faux.requetes();
        assert_eq!(r[0].methode, Methode::Delete);
        assert_eq!(
            r[0].url,
            "https://api.cloudflare.com/client/v4/zones/zone42/dns_records/rec7"
        );
        assert!(r[0].corps.is_none());
    }

    #[test]
    fn un_jeton_refuse_donne_le_message_du_fournisseur_sans_le_jeton() {
        let corps = format!(
            r#"{{"success":false,"errors":[{{"code":10000,"message":"Authentication error ({JETON})"}}]}}"#
        );
        let faux = Arc::new(Faux::new(vec![statut(403, &corps)]));
        let erreur = client(&faux).poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert_eq!(
            erreur,
            ErreurDns::Refus {
                fournisseur: "Cloudflare",
                statut: 403,
                detail: " : Authentication error (***)".to_owned()
            }
        );
        assert!(!format!("{erreur} {erreur:?}").contains(JETON));
    }

    #[test]
    fn les_reponses_anormales_sont_dites_sans_rien_citer() {
        let faux = Arc::new(Faux::new(vec![
            ok("pas du json"),
            ok(&zones(&[("z", "exemple.fr")])),
            ok(r#"{"success":true,"result":{}}"#),
            Err(ErreurHttp::Connexion),
        ]));
        let c = client(&faux);
        assert!(matches!(
            c.poser_txt("exemple.fr", "v"),
            Err(ErreurDns::Reponse { .. })
        ));
        assert!(matches!(
            c.poser_txt("exemple.fr", "v"),
            Err(ErreurDns::Reponse {
                quoi: "identifiant de l'enregistrement absent",
                ..
            })
        ));
        let reseau = c.poser_txt("exemple.fr", "v").unwrap_err();
        assert_eq!(reseau.to_string(), "Cloudflare : connexion impossible");
    }
}

#[cfg(test)]
mod tests_adresse {
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const JETON: &str = "cf-jeton-tres-secret-0123";

    fn client(faux: &Arc<Faux>) -> Cloudflare {
        let saisie = BTreeMap::from([("jeton".to_owned(), JETON.to_owned())]);
        Cloudflare::new(faux.clone(), &valider(Fournisseur::Cloudflare, &saisie).unwrap())
    }

    fn zone() -> String {
        json!({ "result": [{ "id": "zone42", "name": "exemple.fr" }] }).to_string()
    }

    fn enregistrements(liste: &[(&str, &str, &str, &str)]) -> String {
        let r: Vec<Value> = liste
            .iter()
            .map(|(id, type_, nom, contenu)| json!({ "id": id, "type": type_, "name": nom, "content": contenu }))
            .collect();
        json!({ "success": true, "result": r }).to_string()
    }

    #[test]
    fn l_adresse_publiee_se_lit_dans_la_zone() {
        let faux = Arc::new(Faux::new(vec![
            ok(&json!({ "result": [] }).to_string()), // vault.exemple.fr : pas une zone
            ok(&zone()),
            ok(&enregistrements(&[(
                "rec1",
                "A",
                "Vault.Exemple.Fr",
                "192.168.1.20",
            )])),
        ]));
        let ip = client(&faux).lire_a("vault.exemple.fr").unwrap();
        assert_eq!(ip, Some(Ipv4Addr::new(192, 168, 1, 20)));
        let r = faux.requetes();
        assert_eq!(r[2].methode, Methode::Get);
        assert_eq!(
            r[2].url,
            "https://api.cloudflare.com/client/v4/zones/zone42/dns_records?type=A&name=vault.exemple.fr"
        );
    }

    #[test]
    fn sans_enregistrement_a_il_n_y_a_pas_d_adresse() {
        let faux = Arc::new(Faux::new(vec![ok(&zone()), ok(&enregistrements(&[]))]));
        assert_eq!(client(&faux).lire_a("exemple.fr").unwrap(), None);
        // Un enregistrement d'un autre type ou d'un autre nom n'est pas le A du domaine.
        let faux = Arc::new(Faux::new(vec![
            ok(&zone()),
            ok(&enregistrements(&[
                ("a", "CNAME", "vault.exemple.fr", "autre.exemple.fr"),
                ("b", "A", "www.exemple.fr", "192.168.1.9"),
            ])),
        ]));
        assert_eq!(client(&faux).lire_a("exemple.fr").unwrap(), None);
    }

    #[test]
    fn un_contenu_qui_n_est_pas_une_adresse_ne_donne_pas_d_adresse() {
        let faux = Arc::new(Faux::new(vec![
            ok(&zone()),
            ok(&enregistrements(&[("a", "A", "exemple.fr", "pas une ip")])),
        ]));
        assert_eq!(client(&faux).lire_a("exemple.fr").unwrap(), None);
    }

    #[test]
    fn publier_remplace_l_enregistrement_existant_sans_proxy() {
        let faux = Arc::new(Faux::new(vec![
            ok(&zone()),
            ok(&enregistrements(&[("rec1", "A", "exemple.fr", "192.168.1.20")])),
            ok(r#"{"success":true}"#),
        ]));
        client(&faux)
            .publier_a("exemple.fr", Ipv4Addr::new(192, 168, 1, 77))
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r[2].methode, Methode::Put);
        assert_eq!(
            r[2].url,
            "https://api.cloudflare.com/client/v4/zones/zone42/dns_records/rec1"
        );
        let corps: Value = serde_json::from_str(r[2].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!({ "type": "A", "name": "exemple.fr", "content": "192.168.1.77", "ttl": 60, "proxied": false })
        );
    }

    #[test]
    fn publier_cree_l_enregistrement_s_il_n_existe_pas() {
        let faux = Arc::new(Faux::new(vec![
            ok(&zone()),
            ok(&enregistrements(&[])),
            ok(r#"{"success":true}"#),
        ]));
        client(&faux)
            .publier_a("exemple.fr", Ipv4Addr::new(10, 0, 0, 5))
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r[2].methode, Methode::Post);
        assert_eq!(
            r[2].url,
            "https://api.cloudflare.com/client/v4/zones/zone42/dns_records"
        );
        assert!(r[2].corps.as_deref().unwrap().contains("10.0.0.5"));
    }

    #[test]
    fn un_refus_est_dit_sans_le_jeton() {
        let corps =
            format!(r#"{{"success":false,"errors":[{{"message":"Authentication error ({JETON})"}}]}}"#);
        let faux = Arc::new(Faux::new(vec![
            ok(&zone()),
            ok(&enregistrements(&[])),
            statut(403, &corps),
        ]));
        let erreur = client(&faux)
            .publier_a("exemple.fr", Ipv4Addr::new(10, 0, 0, 5))
            .unwrap_err();
        assert!(matches!(erreur, ErreurDns::Refus { statut: 403, .. }), "{erreur}");
        assert!(!format!("{erreur} {erreur:?}").contains(JETON));
    }

    #[test]
    fn cloudflare_se_lit_par_son_api() {
        let faux = Arc::new(Faux::new(vec![]));
        assert!(!client(&faux).lecture_par_dns_public());
    }
}
