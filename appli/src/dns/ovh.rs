//! OVHcloud : API signée. Chaque requête porte `X-Ovh-Application`, `X-Ovh-Consumer`, `X-Ovh-Timestamp` et
//! `X-Ovh-Signature`, où la signature est `$1$` suivi du SHA-1 en hexadécimal de
//! `secret+consumerKey+METHODE+adresse+corps+horodatage`. L'horodatage est celui d'OVHcloud (`GET /auth/time`,
//! appelé une fois) : une horloge de PC en retard fait refuser toutes les requêtes.
//!
//! La zone est celle dont `GET /domain/zone/<nom>` répond, en remontant les étiquettes ; le TXT se crée par `POST`
//! (son identifiant est gardé) et se retire par `DELETE`. Après chaque changement, `POST …/refresh` applique la zone.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::http::{Http, Methode, Reponse, Requete};
use super::{Dns, ErreurDns, Identifiants, Pose, encoder, nom_du_defi, refus, relatif, zones_candidates};
use crate::moteur::hexa;

const FOURNISSEUR: &str = "OVHcloud";
/// Le délai de cache de l'enregistrement, en secondes.
const TTL: u32 = 60;

/// L'adresse de l'API de la région, ou rien si la région est inconnue.
fn base(endpoint: &str) -> Option<&'static str> {
    match endpoint {
        "ovh-eu" => Some("https://eu.api.ovh.com/1.0"),
        "ovh-ca" => Some("https://ca.api.ovh.com/1.0"),
        "ovh-us" => Some("https://api.us.ovhcloud.com/1.0"),
        _ => None,
    }
}

pub struct Ovh {
    http: Arc<dyn Http>,
    base: &'static str,
    cle_application: String,
    secret_application: String,
    cle_consommateur: String,
    /// L'heure du PC, en secondes depuis 1970 ; remplaçable pour les tests.
    horloge: Box<dyn Fn() -> i64 + Send + Sync>,
    /// L'écart entre l'heure d'OVHcloud et celle du PC, demandé une fois.
    decalage: Mutex<Option<i64>>,
}

fn heure_du_pc() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

impl Ovh {
    pub fn new(http: Arc<dyn Http>, identifiants: &Identifiants) -> Self {
        Self::avec_horloge(http, identifiants, Box::new(heure_du_pc))
    }

    fn avec_horloge(
        http: Arc<dyn Http>,
        identifiants: &Identifiants,
        horloge: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Self {
        Self {
            http,
            // La validation a refusé toute autre région ; par défaut, l'Europe, comme dans la 0.8.x.
            base: base(identifiants.get("endpoint")).unwrap_or("https://eu.api.ovh.com/1.0"),
            cle_application: identifiants.get("applicationKey").to_owned(),
            secret_application: identifiants.get("applicationSecret").to_owned(),
            cle_consommateur: identifiants.get("consumerKey").to_owned(),
            horloge,
            decalage: Mutex::new(None),
        }
    }

    fn secrets(&self) -> [&str; 3] {
        [
            &self.cle_application,
            &self.secret_application,
            &self.cle_consommateur,
        ]
    }

    fn refuser(&self, reponse: &Reponse) -> ErreurDns {
        refus(FOURNISSEUR, reponse, &self.secrets())
    }

    fn envoyer(&self, requete: &Requete) -> Result<Reponse, ErreurDns> {
        self.http.envoyer(requete).map_err(|cause| ErreurDns::Reseau {
            fournisseur: FOURNISSEUR,
            cause,
        })
    }

    /// L'horodatage d'OVHcloud : l'heure du PC corrigée de l'écart, demandé à la première utilisation. Si l'écart ne
    /// peut pas être lu, l'heure du PC est utilisée : la requête signée dira si elle est fausse.
    fn horodatage(&self) -> Result<i64, ErreurDns> {
        let mut decalage = self.decalage.lock().unwrap_or_else(PoisonError::into_inner);
        if decalage.is_none() {
            let reponse = self.envoyer(&Requete {
                methode: Methode::Get,
                url: format!("{}/auth/time", self.base),
                entetes: Vec::new(),
                corps: None,
            })?;
            let serveur = (reponse.statut == 200)
                .then(|| reponse.corps.trim().parse::<i64>().ok())
                .flatten();
            *decalage = Some(serveur.map_or(0, |s| s - (self.horloge)()));
        }
        Ok((self.horloge)() + decalage.unwrap_or(0))
    }

    /// La requête signée.
    fn signee(&self, methode: Methode, chemin: &str, corps: Option<&Value>) -> Result<Requete, ErreurDns> {
        let url = format!("{}{chemin}", self.base);
        let corps = corps.map(Value::to_string);
        let horodatage = self.horodatage()?.to_string();
        let signature = signer(
            &self.secret_application,
            &self.cle_consommateur,
            methode.nom(),
            &url,
            corps.as_deref().unwrap_or(""),
            &horodatage,
        );
        Ok(Requete {
            methode,
            url,
            entetes: vec![
                ("X-Ovh-Application".to_owned(), self.cle_application.clone()),
                ("X-Ovh-Consumer".to_owned(), self.cle_consommateur.clone()),
                ("X-Ovh-Timestamp".to_owned(), horodatage),
                ("X-Ovh-Signature".to_owned(), signature),
                ("Content-Type".to_owned(), "application/json".to_owned()),
            ],
            corps,
        })
    }

    fn appeler(&self, methode: Methode, chemin: &str, corps: Option<&Value>) -> Result<Reponse, ErreurDns> {
        self.envoyer(&self.signee(methode, chemin, corps)?)
    }

    /// La zone qui porte ce domaine : la plus précise, en remontant. 404 : pas cette zone, on remonte ; un autre
    /// refus (droits, signature) s'arrête là.
    fn zone(&self, domaine: &str) -> Result<String, ErreurDns> {
        for candidate in zones_candidates(domaine) {
            let reponse = self.appeler(
                Methode::Get,
                &format!("/domain/zone/{}", encoder(&candidate)),
                None,
            )?;
            match reponse.statut {
                200 => return Ok(candidate),
                404 => {}
                _ => return Err(self.refuser(&reponse)),
            }
        }
        Err(ErreurDns::ZoneIntrouvable {
            fournisseur: FOURNISSEUR,
            domaine: domaine.to_owned(),
        })
    }

    /// Applique la zone : sans cela, le changement reste en attente chez OVHcloud.
    fn actualiser(&self, zone: &str) -> Result<(), ErreurDns> {
        let reponse = self.appeler(
            Methode::Post,
            &format!("/domain/zone/{}/refresh", encoder(zone)),
            None,
        )?;
        if (200..300).contains(&reponse.statut) {
            Ok(())
        } else {
            Err(self.refuser(&reponse))
        }
    }

    /// L'enregistrement A du domaine dans la zone : son identifiant, et son adresse si elle se lit.
    fn enregistrement_a(
        &self,
        zone: &str,
        domaine: &str,
    ) -> Result<Option<(String, Option<Ipv4Addr>)>, ErreurDns> {
        let sous_domaine = relatif(domaine, zone);
        let reponse = self.appeler(
            Methode::Get,
            &format!(
                "/domain/zone/{}/record?fieldType=A&subDomain={}",
                encoder(zone),
                encoder(&sous_domaine)
            ),
            None,
        )?;
        if reponse.statut != 200 {
            return Err(self.refuser(&reponse));
        }
        let identifiants: Vec<u64> =
            serde_json::from_str(&reponse.corps).map_err(|_| ErreurDns::Reponse {
                fournisseur: FOURNISSEUR,
                quoi: "liste des enregistrements illisible",
            })?;
        let Some(id) = identifiants.first() else {
            return Ok(None);
        };
        let reponse = self.appeler(
            Methode::Get,
            &format!("/domain/zone/{}/record/{id}", encoder(zone)),
            None,
        )?;
        if reponse.statut != 200 {
            return Err(self.refuser(&reponse));
        }
        let ip = serde_json::from_str::<Value>(&reponse.corps).ok().and_then(|j| {
            j.get("target")
                .and_then(Value::as_str)
                .and_then(|t| t.parse().ok())
        });
        Ok(Some((id.to_string(), ip)))
    }

    fn supprimer(&self, zone: &str, id: &str) -> Result<(), ErreurDns> {
        let chemin = format!("/domain/zone/{}/record/{}", encoder(zone), encoder(id));
        let reponse = self.appeler(Methode::Delete, &chemin, None)?;
        if (200..300).contains(&reponse.statut) || reponse.statut == 404 {
            Ok(())
        } else {
            Err(self.refuser(&reponse))
        }
    }
}

/// `$1$` et le SHA-1 de `secret+consommateur+méthode+adresse+corps+horodatage`.
///
/// Le SHA-1 est **imposé par l'API d'OVHcloud** : c'est le format de signature de ses requêtes (`X-Ovh-Signature`),
/// pas un choix d'algorithme ni un stockage de mot de passe. L'alerte de CodeQL sur cette ligne a été fermée
/// (« won't fix ») pour cette raison, par l'auteur du dépôt, le 2026-12-05. Si OVHcloud propose une autre signature,
/// c'est ici qu'il faut la prendre.
fn signer(
    secret: &str,
    consommateur: &str,
    methode: &str,
    url: &str,
    corps: &str,
    horodatage: &str,
) -> String {
    let texte = format!("{secret}+{consommateur}+{methode}+{url}+{corps}+{horodatage}");
    format!("$1${}", hexa(&Sha1::digest(texte.as_bytes())))
}

impl Dns for Ovh {
    fn poser_txt(&self, domaine: &str, valeur: &str) -> Result<Pose, ErreurDns> {
        let zone = self.zone(domaine)?;
        let corps = json!({
            "fieldType": "TXT",
            "subDomain": relatif(&nom_du_defi(domaine), &zone),
            "target": valeur,
            "ttl": TTL,
        });
        let reponse = self.appeler(
            Methode::Post,
            &format!("/domain/zone/{}/record", encoder(&zone)),
            Some(&corps),
        )?;
        if !(200..300).contains(&reponse.statut) {
            return Err(self.refuser(&reponse));
        }
        let id = serde_json::from_str::<Value>(&reponse.corps)
            .ok()
            .and_then(|j| j.get("id").and_then(Value::as_u64))
            .ok_or(ErreurDns::Reponse {
                fournisseur: FOURNISSEUR,
                quoi: "identifiant de l'enregistrement absent",
            })?
            .to_string();
        if let Err(erreur) = self.actualiser(&zone) {
            // L'enregistrement existe sans que la zone l'applique : on le retire plutôt que le laisser traîner.
            let _ = self.supprimer(&zone, &id);
            return Err(erreur);
        }
        Ok(Pose { zone, id })
    }

    fn retirer_txt(&self, pose: &Pose) -> Result<(), ErreurDns> {
        self.supprimer(&pose.zone, &pose.id)?;
        self.actualiser(&pose.zone)
    }

    fn lire_a(&self, domaine: &str) -> Result<Option<Ipv4Addr>, ErreurDns> {
        let zone = self.zone(domaine)?;
        Ok(self.enregistrement_a(&zone, domaine)?.and_then(|(_, ip)| ip))
    }

    fn publier_a(&self, domaine: &str, ip: Ipv4Addr) -> Result<(), ErreurDns> {
        let zone = self.zone(domaine)?;
        let reponse = match self.enregistrement_a(&zone, domaine)? {
            Some((id, _)) => self.appeler(
                Methode::Put,
                &format!("/domain/zone/{}/record/{}", encoder(&zone), encoder(&id)),
                Some(&json!({ "target": ip.to_string(), "ttl": TTL })),
            )?,
            None => self.appeler(
                Methode::Post,
                &format!("/domain/zone/{}/record", encoder(&zone)),
                Some(&json!({
                    "fieldType": "A",
                    "subDomain": relatif(domaine, &zone),
                    "target": ip.to_string(),
                    "ttl": TTL,
                })),
            )?,
        };
        if !(200..300).contains(&reponse.statut) {
            return Err(self.refuser(&reponse));
        }
        // Sans cela, le changement reste en attente chez OVHcloud.
        self.actualiser(&zone)
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::ErreurHttp;
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const CLE_APP: &str = "cle-application-ovh";
    const SECRET_APP: &str = "secret-application-ovh";
    const CLE_CONSO: &str = "cle-consommateur-ovh";

    fn identifiants(endpoint: &str) -> Identifiants {
        let saisie = BTreeMap::from([
            ("endpoint".to_owned(), endpoint.to_owned()),
            ("applicationKey".to_owned(), CLE_APP.to_owned()),
            ("applicationSecret".to_owned(), SECRET_APP.to_owned()),
            ("consumerKey".to_owned(), CLE_CONSO.to_owned()),
        ]);
        valider(Fournisseur::Ovh, &saisie).unwrap()
    }

    /// Un client dont le PC est à l'heure 1 000 et OVHcloud à 1 060 : les requêtes signées portent 1 060.
    fn client(faux: &Arc<Faux>) -> Ovh {
        Ovh::avec_horloge(faux.clone(), &identifiants("ovh-eu"), Box::new(|| 1_000))
    }

    fn en_tete<'a>(requete: &'a Requete, nom: &str) -> &'a str {
        requete
            .entetes
            .iter()
            .find(|(n, _)| n == nom)
            .map(|(_, v)| v.as_str())
            .unwrap_or_default()
    }

    #[test]
    fn la_signature_est_celle_de_l_api_d_ovhcloud() {
        // Deux valeurs calculées à part, avec SHA1 de .NET, sur le texte `secret+consommateur+méthode+adresse+corps+heure`.
        assert_eq!(
            signer(
                "as-secret",
                "ck-secret",
                "GET",
                "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr",
                "",
                "1700000000"
            ),
            "$1$86c259929570553b8cadb5b8e3fd5144049401ea"
        );
        assert_eq!(
            signer(
                "as-secret",
                "ck-secret",
                "POST",
                "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr/record",
                r#"{"fieldType":"TXT"}"#,
                "1700000042"
            ),
            "$1$c4522982c693629d17036063b56d46c42ce95fa2"
        );
    }

    #[test]
    fn les_regions_ont_leur_adresse() {
        assert_eq!(base("ovh-eu"), Some("https://eu.api.ovh.com/1.0"));
        assert_eq!(base("ovh-ca"), Some("https://ca.api.ovh.com/1.0"));
        assert_eq!(base("ovh-us"), Some("https://api.us.ovhcloud.com/1.0"));
        assert_eq!(base("ovh-mars"), None);
    }

    #[test]
    fn la_zone_se_cherche_en_remontant_le_txt_est_pose_puis_la_zone_appliquee() {
        let faux = Arc::new(Faux::new(vec![
            ok("1060"),                                     // /auth/time
            statut(404, r#"{"message":"does not exist"}"#), // vault.exemple.fr : pas une zone
            ok(r#"{"name":"exemple.fr"}"#),                 // exemple.fr
            ok(r#"{"id":4242,"fieldType":"TXT"}"#),         // record
            ok("null"),                                     // refresh
        ]));
        let pose = client(&faux)
            .poser_txt("vault.exemple.fr", "valeur-du-defi")
            .unwrap();
        assert_eq!(
            pose,
            Pose {
                zone: "exemple.fr".to_owned(),
                id: "4242".to_owned()
            }
        );
        let r = faux.requetes();
        assert_eq!(r.len(), 5);
        assert_eq!(r[0].url, "https://eu.api.ovh.com/1.0/auth/time");
        assert!(r[0].entetes.is_empty(), "l'heure se demande sans signature");
        assert_eq!(
            r[1].url,
            "https://eu.api.ovh.com/1.0/domain/zone/vault.exemple.fr"
        );
        assert_eq!(r[2].url, "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr");
        assert_eq!(r[3].methode, Methode::Post);
        assert_eq!(
            r[3].url,
            "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr/record"
        );
        let corps: Value = serde_json::from_str(r[3].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!({ "fieldType": "TXT", "subDomain": "_acme-challenge.vault", "target": "valeur-du-defi", "ttl": 60 })
        );
        assert_eq!(
            r[4].url,
            "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr/refresh"
        );
        assert!(r[4].corps.is_none());
        // Les en-têtes signés : heure d'OVHcloud (1 060), clés, et la signature recalculée à part.
        for requete in &r[1..] {
            assert_eq!(en_tete(requete, "X-Ovh-Application"), CLE_APP);
            assert_eq!(en_tete(requete, "X-Ovh-Consumer"), CLE_CONSO);
            assert_eq!(en_tete(requete, "X-Ovh-Timestamp"), "1060");
            let attendu = signer(
                SECRET_APP,
                CLE_CONSO,
                requete.methode.nom(),
                &requete.url,
                requete.corps.as_deref().unwrap_or(""),
                "1060",
            );
            assert_eq!(en_tete(requete, "X-Ovh-Signature"), attendu, "{}", requete.url);
        }
    }

    #[test]
    fn l_ecart_d_horloge_n_est_demande_qu_une_fois() {
        let faux = Arc::new(Faux::new(vec![
            ok("1060"),
            ok(r#"{"name":"exemple.fr"}"#),
            ok(r#"{"name":"exemple.fr"}"#),
        ]));
        let c = client(&faux);
        c.zone("exemple.fr").unwrap();
        c.zone("exemple.fr").unwrap();
        let temps = faux
            .requetes()
            .iter()
            .filter(|r| r.url.ends_with("/auth/time"))
            .count();
        assert_eq!(temps, 1);
    }

    #[test]
    fn sans_reponse_sur_l_heure_celle_du_pc_est_utilisee() {
        let faux = Arc::new(Faux::new(vec![
            statut(500, "erreur"),
            ok(r#"{"name":"exemple.fr"}"#),
        ]));
        client(&faux).zone("exemple.fr").unwrap();
        assert_eq!(en_tete(&faux.requetes()[1], "X-Ovh-Timestamp"), "1000");
    }

    #[test]
    fn retirer_supprime_puis_applique_et_un_404_n_est_pas_une_erreur() {
        let faux = Arc::new(Faux::new(vec![ok("1000"), statut(404, "{}"), ok("null")]));
        client(&faux)
            .retirer_txt(&Pose {
                zone: "exemple.fr".to_owned(),
                id: "4242".to_owned(),
            })
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r[1].methode, Methode::Delete);
        assert_eq!(
            r[1].url,
            "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr/record/4242"
        );
        assert_eq!(
            r[2].url,
            "https://eu.api.ovh.com/1.0/domain/zone/exemple.fr/refresh"
        );
    }

    #[test]
    fn si_la_zone_n_est_pas_appliquee_l_enregistrement_est_retire() {
        let faux = Arc::new(Faux::new(vec![
            ok("1000"),
            ok(r#"{"name":"exemple.fr"}"#),
            ok(r#"{"id":7}"#),
            statut(500, r#"{"message":"erreur interne"}"#), // refresh
            ok("null"),                                     // delete de ménage
        ]));
        let erreur = client(&faux).poser_txt("exemple.fr", "v").unwrap_err();
        assert!(matches!(erreur, ErreurDns::Refus { statut: 500, .. }), "{erreur}");
        let derniere = faux.requetes().pop().unwrap();
        assert_eq!(derniere.methode, Methode::Delete);
        assert!(derniere.url.ends_with("/domain/zone/exemple.fr/record/7"));
    }

    #[test]
    fn un_refus_de_droits_s_arrete_sans_chercher_plus_haut_et_sans_secret() {
        let corps = format!(r#"{{"message":"This call has not been granted ({SECRET_APP} {CLE_CONSO})"}}"#);
        let faux = Arc::new(Faux::new(vec![ok("1000"), statut(403, &corps)]));
        let erreur = client(&faux).poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert_eq!(faux.requetes().len(), 2, "pas d'autre zone essayée");
        let texte = format!("{erreur} {erreur:?}");
        assert!(
            !texte.contains(SECRET_APP) && !texte.contains(CLE_CONSO) && !texte.contains(CLE_APP),
            "{texte}"
        );
        assert!(
            texte.contains("HTTP 403") && texte.contains("not been granted"),
            "{texte}"
        );
    }

    #[test]
    fn sans_aucune_zone_le_message_le_dit() {
        let faux = Arc::new(Faux::new(vec![ok("1000"), statut(404, "{}"), statut(404, "{}")]));
        let erreur = client(&faux).poser_txt("vault.exemple.fr", "v").unwrap_err();
        assert!(matches!(erreur, ErreurDns::ZoneIntrouvable { .. }), "{erreur}");
    }

    #[test]
    fn une_region_americaine_utilise_son_adresse() {
        let faux = Arc::new(Faux::new(vec![ok("1000"), ok(r#"{"name":"exemple.com"}"#)]));
        Ovh::avec_horloge(faux.clone(), &identifiants("ovh-us"), Box::new(|| 1_000))
            .zone("exemple.com")
            .unwrap();
        assert_eq!(
            faux.requetes()[1].url,
            "https://api.us.ovhcloud.com/1.0/domain/zone/exemple.com"
        );
    }

    #[test]
    fn une_panne_reseau_est_dite_sans_adresse() {
        let faux = Arc::new(Faux::new(vec![Err(ErreurHttp::Delai)]));
        let erreur = client(&faux).poser_txt("exemple.fr", "v").unwrap_err();
        assert_eq!(erreur.to_string(), "OVHcloud : délai dépassé");
    }
}

#[cfg(test)]
mod tests_adresse {
    use super::super::http::faux::{Faux, ok, statut};
    use super::super::{Fournisseur, valider};
    use super::*;
    use std::collections::BTreeMap;

    const CLE_APP: &str = "cle-application-ovh";
    const SECRET_APP: &str = "secret-application-ovh";
    const CLE_CONSO: &str = "cle-consommateur-ovh";

    fn client(faux: &Arc<Faux>) -> Ovh {
        let saisie = BTreeMap::from([
            ("endpoint".to_owned(), "ovh-eu".to_owned()),
            ("applicationKey".to_owned(), CLE_APP.to_owned()),
            ("applicationSecret".to_owned(), SECRET_APP.to_owned()),
            ("consumerKey".to_owned(), CLE_CONSO.to_owned()),
        ]);
        let ids = valider(Fournisseur::Ovh, &saisie).unwrap();
        Ovh::avec_horloge(faux.clone(), &ids, Box::new(|| 1_000))
    }

    /// Les réponses d'OVHcloud pour : l'heure, puis la zone `exemple.fr` (le domaine `vault.exemple.fr` d'abord refusé).
    fn debut_de_zone() -> Vec<Result<crate::dns::http::Reponse, crate::dns::http::ErreurHttp>> {
        vec![
            ok("1060"),        // l'heure d'OVHcloud
            statut(404, "{}"), // vault.exemple.fr : pas une zone
            ok("{}"),          // exemple.fr : oui
        ]
    }

    #[test]
    fn l_adresse_publiee_se_lit_dans_la_zone() {
        let mut reponses = debut_de_zone();
        reponses.push(ok("[4242]"));
        reponses.push(ok(
            r#"{"id":4242,"fieldType":"A","subDomain":"vault","target":"192.168.1.20","ttl":60}"#,
        ));
        let faux = Arc::new(Faux::new(reponses));
        assert_eq!(
            client(&faux).lire_a("vault.exemple.fr").unwrap(),
            Some(Ipv4Addr::new(192, 168, 1, 20))
        );
        let r = faux.requetes();
        assert!(
            r[3].url
                .ends_with("/domain/zone/exemple.fr/record?fieldType=A&subDomain=vault"),
            "{}",
            r[3].url
        );
        assert!(
            r[4].url.ends_with("/domain/zone/exemple.fr/record/4242"),
            "{}",
            r[4].url
        );
        assert_eq!(r[3].methode, Methode::Get);
    }

    #[test]
    fn sans_enregistrement_a_il_n_y_a_pas_d_adresse() {
        let mut reponses = debut_de_zone();
        reponses.push(ok("[]"));
        let faux = Arc::new(Faux::new(reponses));
        assert_eq!(client(&faux).lire_a("vault.exemple.fr").unwrap(), None);
        assert_eq!(
            faux.requetes().len(),
            4,
            "pas de lecture d'enregistrement s'il n'y en a pas"
        );
    }

    #[test]
    fn publier_remplace_l_enregistrement_existant_puis_applique_la_zone() {
        let mut reponses = debut_de_zone();
        reponses.push(ok("[4242]"));
        reponses.push(ok(r#"{"id":4242,"target":"192.168.1.20"}"#));
        reponses.push(ok("null")); // PUT
        reponses.push(ok("null")); // refresh
        let faux = Arc::new(Faux::new(reponses));
        client(&faux)
            .publier_a("vault.exemple.fr", Ipv4Addr::new(192, 168, 1, 77))
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r[5].methode, Methode::Put);
        assert!(r[5].url.ends_with("/domain/zone/exemple.fr/record/4242"));
        let corps: Value = serde_json::from_str(r[5].corps.as_deref().unwrap()).unwrap();
        assert_eq!(corps, json!({ "target": "192.168.1.77", "ttl": 60 }));
        assert_eq!(r[6].methode, Methode::Post);
        assert!(r[6].url.ends_with("/domain/zone/exemple.fr/refresh"));
    }

    #[test]
    fn publier_cree_l_enregistrement_et_le_sommet_de_la_zone_a_un_nom_vide() {
        // Le domaine est la zone : le sous-domaine est vide.
        let faux = Arc::new(Faux::new(vec![
            ok("1060"),
            ok("{}"),          // exemple.fr est la zone
            ok("[]"),          // pas d'enregistrement A
            ok(r#"{"id":9}"#), // POST
            ok("null"),        // refresh
        ]));
        client(&faux)
            .publier_a("exemple.fr", Ipv4Addr::new(10, 0, 0, 5))
            .unwrap();
        let r = faux.requetes();
        assert_eq!(r[3].methode, Methode::Post);
        assert!(r[3].url.ends_with("/domain/zone/exemple.fr/record"));
        let corps: Value = serde_json::from_str(r[3].corps.as_deref().unwrap()).unwrap();
        assert_eq!(
            corps,
            json!({ "fieldType": "A", "subDomain": "", "target": "10.0.0.5", "ttl": 60 })
        );
    }

    #[test]
    fn un_refus_est_dit_sans_les_secrets() {
        let mut reponses = debut_de_zone();
        reponses.push(ok("[]"));
        reponses.push(statut(
            403,
            &format!(r#"{{"message":"This call has not been granted ({SECRET_APP} {CLE_CONSO})"}}"#),
        ));
        let faux = Arc::new(Faux::new(reponses));
        let erreur = client(&faux)
            .publier_a("vault.exemple.fr", Ipv4Addr::new(10, 0, 0, 5))
            .unwrap_err();
        assert!(matches!(erreur, ErreurDns::Refus { statut: 403, .. }), "{erreur}");
        let texte = format!("{erreur} {erreur:?}");
        assert!(!texte.contains(SECRET_APP) && !texte.contains(CLE_CONSO) && !texte.contains(CLE_APP));
    }

    #[test]
    fn ovh_se_lit_par_son_api() {
        let faux = Arc::new(Faux::new(vec![]));
        assert!(!client(&faux).lecture_par_dns_public());
    }
}
