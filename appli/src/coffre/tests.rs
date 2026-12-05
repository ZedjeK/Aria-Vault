//! Les tests du service du coffre : des faux à la place de chaque pièce, qui notent leurs appels dans un journal
//! commun (pour vérifier l'ordre) et un temps qui ne passe que si le test le décide.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

const DOMAINE: &str = "vault.exemple.fr";
const JOUR: i64 = 86_400;
const MAINTENANT: i64 = 1_800_000_000;

type Journal = Arc<Mutex<Vec<String>>>;

fn noter(journal: &Journal, ligne: &str) {
    journal.lock().unwrap().push(ligne.to_owned());
}

struct FauxHeritage {
    ancienne: Option<String>,
    reprise: bool,
}

impl Heritage for FauxHeritage {
    fn ancienne_version_lancee(&mut self) -> Option<String> {
        self.ancienne.clone()
    }
    fn reprise_a_faire(&self) -> bool {
        self.reprise
    }
}

struct FauxMoteur {
    journal: Journal,
    demarrage: Result<InfoMoteur, String>,
    actif: Arc<AtomicBool>,
}

impl Moteur for FauxMoteur {
    async fn demarrer(&mut self) -> Result<InfoMoteur, String> {
        noter(&self.journal, "moteur:demarrer");
        self.demarrage
            .clone()
            .inspect(|_| self.actif.store(true, Ordering::SeqCst))
    }
    async fn arreter(&mut self) {
        noter(&self.journal, "moteur:arreter");
        self.actif.store(false, Ordering::SeqCst);
    }
    fn est_actif(&mut self) -> bool {
        self.actif.load(Ordering::SeqCst)
    }
}

type Range = Arc<Mutex<Option<(InfoCertificat, Certificat)>>>;

struct FauxCertificats {
    journal: Journal,
    range: Range,
    /// Les réponses aux demandes successives ; une fois épuisées, un succès.
    reponses: Vec<Result<Vec<String>, String>>,
    maintenant: Arc<AtomicI64>,
}

impl Certificats for FauxCertificats {
    fn range(&self) -> Option<(InfoCertificat, Certificat)> {
        self.range.lock().unwrap().clone()
    }
    async fn obtenir(&mut self, domaine: &str) -> Result<Vec<String>, String> {
        noter(&self.journal, "certificats:obtenir");
        let reponse = if self.reponses.is_empty() {
            Ok(Vec::new())
        } else {
            self.reponses.remove(0)
        };
        if reponse.is_ok() {
            let maintenant = self.maintenant.load(Ordering::SeqCst);
            *self.range.lock().unwrap() = Some((
                InfoCertificat {
                    domaine: domaine.to_owned(),
                    debut: maintenant,
                    fin: maintenant + 90 * JOUR,
                },
                Certificat::nouveau("CHAINE-NEUVE".to_owned(), "CLE-NEUVE".to_owned()),
            ));
        }
        reponse
    }
}

struct FauxRelais {
    journal: Journal,
    demarrage: Result<(), String>,
    remplacement: Result<(), String>,
    actif: Arc<AtomicBool>,
}

impl Relais for FauxRelais {
    async fn demarrer(&mut self, certificat: &Certificat) -> Result<(), String> {
        noter(
            &self.journal,
            &format!("relais:demarrer({})", certificat.chaine_pem),
        );
        self.demarrage
            .clone()
            .inspect(|()| self.actif.store(true, Ordering::SeqCst))
    }
    fn remplacer(&mut self, certificat: &Certificat) -> Result<(), String> {
        noter(
            &self.journal,
            &format!("relais:remplacer({})", certificat.chaine_pem),
        );
        self.remplacement.clone()
    }
    async fn arreter(&mut self) {
        noter(&self.journal, "relais:arreter");
        self.actif.store(false, Ordering::SeqCst);
    }
    fn est_actif(&self) -> bool {
        self.actif.load(Ordering::SeqCst)
    }
}

/// Les réglages d'un scénario : tout va bien, sauf ce que le test change.
struct Scenario {
    ancienne: Option<String>,
    reprise: bool,
    moteur: Result<InfoMoteur, String>,
    certificat: Option<InfoCertificat>,
    reponses: Vec<Result<Vec<String>, String>>,
    relais: Result<(), String>,
    remplacement: Result<(), String>,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            ancienne: None,
            reprise: false,
            moteur: Ok(InfoMoteur {
                pid: 4242,
                port: 8000,
            }),
            certificat: Some(valable(60)),
            reponses: Vec::new(),
            relais: Ok(()),
            remplacement: Ok(()),
        }
    }
}

/// Un certificat pour `vault.exemple.fr`, commencé hier, qui finit dans `jours` jours.
fn valable(jours: i64) -> InfoCertificat {
    InfoCertificat {
        domaine: DOMAINE.to_owned(),
        debut: MAINTENANT - JOUR,
        fin: MAINTENANT + jours * JOUR,
    }
}

/// Ce que le test garde pour agir sur les faux et regarder ce qu'ils ont fait.
struct Outils {
    journal: Journal,
    horloge: Arc<AtomicI64>,
    moteur_actif: Arc<AtomicBool>,
    relais_actif: Arc<AtomicBool>,
    range: Range,
}

impl Outils {
    fn appels(&self) -> Vec<String> {
        self.journal.lock().unwrap().clone()
    }

    fn avancer(&self, secondes: i64) {
        self.horloge.fetch_add(secondes, Ordering::SeqCst);
    }

    fn compte(&self, appel: &str) -> usize {
        self.appels().iter().filter(|a| a.starts_with(appel)).count()
    }
}

type CoffreDeTest = Coffre<FauxHeritage, FauxMoteur, FauxCertificats, FauxRelais>;

fn coffre(scenario: Scenario) -> (CoffreDeTest, Outils) {
    let journal = Journal::default();
    let horloge = Arc::new(AtomicI64::new(MAINTENANT));
    let moteur_actif = Arc::new(AtomicBool::new(false));
    let relais_actif = Arc::new(AtomicBool::new(false));
    let range: Range = Arc::new(Mutex::new(scenario.certificat.map(|info| {
        (
            info,
            Certificat::nouveau("CHAINE-RANGEE".to_owned(), "CLE-RANGEE".to_owned()),
        )
    })));
    let pour_l_horloge = Arc::clone(&horloge);
    let service = Coffre::new(
        FauxHeritage {
            ancienne: scenario.ancienne,
            reprise: scenario.reprise,
        },
        FauxMoteur {
            journal: Arc::clone(&journal),
            demarrage: scenario.moteur,
            actif: Arc::clone(&moteur_actif),
        },
        FauxCertificats {
            journal: Arc::clone(&journal),
            range: Arc::clone(&range),
            reponses: scenario.reponses,
            maintenant: Arc::clone(&horloge),
        },
        FauxRelais {
            journal: Arc::clone(&journal),
            demarrage: scenario.relais,
            remplacement: scenario.remplacement,
            actif: Arc::clone(&relais_actif),
        },
        Box::new(move || pour_l_horloge.load(Ordering::SeqCst)),
    );
    (
        service,
        Outils {
            journal,
            horloge,
            moteur_actif,
            relais_actif,
            range,
        },
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Démarrage
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn le_moteur_d_abord_puis_le_relais_avec_le_certificat_range() {
    let (mut service, outils) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    assert_eq!(
        outils.appels(),
        ["moteur:demarrer", "relais:demarrer(CHAINE-RANGEE)"]
    );
    let etat = service.etat();
    assert_eq!(
        etat.moteur,
        EtatMoteur::Actif {
            pid: 4242,
            port: 8000
        }
    );
    assert_eq!(etat.relais, EtatRelais::Actif);
    assert_eq!(etat.certificat, Some(valable(60)));
    assert_eq!(etat.attente, None);
}

#[tokio::test]
async fn une_ancienne_version_lancee_empeche_tout_et_est_dite() {
    let (mut service, outils) = coffre(Scenario {
        ancienne: Some("0.8.1".to_owned()),
        ..Scenario::default()
    });
    let erreur = service.demarrer(DOMAINE).await.unwrap_err();
    assert_eq!(erreur, ErreurCoffre::AncienneVersion("0.8.1".to_owned()));
    assert!(
        outils.appels().is_empty(),
        "rien n'est démarré : {:?}",
        outils.appels()
    );
    assert_eq!(
        service.etat().attente,
        Some(Attente::AncienneVersion {
            version: "0.8.1".to_owned()
        })
    );
    assert_eq!(service.etat().moteur, EtatMoteur::Arrete);
}

#[tokio::test]
async fn une_reprise_a_faire_empeche_tout_et_est_dite() {
    let (mut service, outils) = coffre(Scenario {
        reprise: true,
        ..Scenario::default()
    });
    assert_eq!(
        service.demarrer(DOMAINE).await.unwrap_err(),
        ErreurCoffre::RepriseAFaire
    );
    assert!(outils.appels().is_empty());
    assert_eq!(service.etat().attente, Some(Attente::Reprise));
}

#[tokio::test]
async fn l_ancienne_version_passe_avant_la_reprise() {
    let (mut service, _) = coffre(Scenario {
        ancienne: Some("0.8.1".to_owned()),
        reprise: true,
        ..Scenario::default()
    });
    assert!(matches!(
        service.demarrer(DOMAINE).await,
        Err(ErreurCoffre::AncienneVersion(_))
    ));
}

#[tokio::test]
async fn une_fois_la_place_faite_l_attente_disparait() {
    let (mut service, _) = coffre(Scenario {
        reprise: true,
        ..Scenario::default()
    });
    assert!(service.demarrer(DOMAINE).await.is_err());
    assert!(service.etat().attente.is_some());
    service.heritage.reprise = false;
    service.demarrer(DOMAINE).await.unwrap();
    assert_eq!(service.etat().attente, None);
}

#[tokio::test]
async fn un_moteur_qui_ne_demarre_pas_n_ouvre_pas_le_relais() {
    let (mut service, outils) = coffre(Scenario {
        moteur: Err("le port 8000 est déjà pris".to_owned()),
        ..Scenario::default()
    });
    let erreur = service.demarrer(DOMAINE).await.unwrap_err();
    assert_eq!(
        erreur,
        ErreurCoffre::Moteur("le port 8000 est déjà pris".to_owned())
    );
    assert_eq!(
        outils.appels(),
        ["moteur:demarrer"],
        "le relais n'est jamais démarré"
    );
    assert_eq!(
        service.etat().moteur,
        EtatMoteur::EnEchec {
            message: "le port 8000 est déjà pris".to_owned()
        }
    );
    assert_eq!(service.etat().relais, EtatRelais::Arrete);
}

#[tokio::test]
async fn sans_certificat_le_coffre_reste_joignable_en_local() {
    let (mut service, outils) = coffre(Scenario {
        certificat: None,
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert_eq!(outils.appels(), ["moteur:demarrer"]);
    assert_eq!(service.etat().relais, EtatRelais::SansCertificat);
    assert!(matches!(service.etat().moteur, EtatMoteur::Actif { .. }));
}

#[tokio::test]
async fn un_certificat_expire_ou_d_un_autre_domaine_n_est_pas_servi() {
    let expire = InfoCertificat {
        fin: MAINTENANT - 1,
        ..valable(60)
    };
    let futur = InfoCertificat {
        debut: MAINTENANT + 1,
        ..valable(60)
    };
    let autre = InfoCertificat {
        domaine: "autre.exemple.fr".to_owned(),
        ..valable(60)
    };
    for (nom, certificat) in [
        ("expiré", expire),
        ("pas encore valable", futur),
        ("autre domaine", autre),
    ] {
        let (mut service, outils) = coffre(Scenario {
            certificat: Some(certificat),
            ..Scenario::default()
        });
        service.demarrer(DOMAINE).await.unwrap();
        assert_eq!(service.etat().relais, EtatRelais::SansCertificat, "{nom}");
        assert_eq!(outils.compte("relais:demarrer"), 0, "{nom}");
    }
}

#[tokio::test]
async fn un_relais_qui_ne_demarre_pas_laisse_le_moteur_en_marche_et_le_dit() {
    let (mut service, _) = coffre(Scenario {
        relais: Err("le port 443 est déjà pris".to_owned()),
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert_eq!(
        service.etat().relais,
        EtatRelais::EnEchec {
            message: "le port 443 est déjà pris".to_owned()
        }
    );
    assert!(matches!(service.etat().moteur, EtatMoteur::Actif { .. }));
}

// ---------------------------------------------------------------------------------------------------------------
// Surveillance
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn si_vaultwarden_s_arrete_le_relais_s_arrete_aussi() {
    let (mut service, outils) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    outils.moteur_actif.store(false, Ordering::SeqCst);
    let journal = service.surveiller(DOMAINE).await;
    assert_eq!(journal, ["Vaultwarden s'est arrêté : le relais est arrêté aussi"]);
    assert_eq!(
        service.etat().moteur,
        EtatMoteur::EnEchec {
            message: "Vaultwarden s'est arrêté".to_owned()
        }
    );
    assert_eq!(service.etat().relais, EtatRelais::Arrete);
    assert!(!outils.relais_actif.load(Ordering::SeqCst));
    // Le tour suivant n'a plus rien à dire, et ne relance rien.
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(outils.compte("moteur:demarrer"), 1, "aucun redémarrage tout seul");
}

#[tokio::test]
async fn si_le_relais_s_arrete_seul_le_moteur_reste_et_l_etat_le_dit() {
    let (mut service, outils) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    outils.relais_actif.store(false, Ordering::SeqCst);
    let journal = service.surveiller(DOMAINE).await;
    assert_eq!(journal, ["le relais HTTPS s'est arrêté"]);
    assert_eq!(
        service.etat().relais,
        EtatRelais::EnEchec {
            message: "le relais s'est arrêté".to_owned()
        }
    );
    assert!(matches!(service.etat().moteur, EtatMoteur::Actif { .. }));
}

#[tokio::test]
async fn un_coffre_en_bonne_sante_ne_dit_rien() {
    let (mut service, outils) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(outils.compte("certificats:obtenir"), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Renouvellement
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn un_certificat_a_moins_de_trente_jours_est_renouvele_et_remplace_a_chaud() {
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(valable(30)),
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    let journal = service.surveiller(DOMAINE).await;
    assert_eq!(
        journal,
        [
            format!("renouvellement du certificat de {DOMAINE}"),
            "certificat renouvelé".to_owned()
        ]
    );
    assert_eq!(
        outils.appels(),
        [
            "moteur:demarrer",
            "relais:demarrer(CHAINE-RANGEE)",
            "certificats:obtenir",
            "relais:remplacer(CHAINE-NEUVE)"
        ],
        "remplacé à chaud, sans redémarrer le relais"
    );
    assert_eq!(
        service.etat().certificat.as_ref().map(|c| c.fin),
        Some(MAINTENANT + 90 * JOUR)
    );
    assert_eq!(service.etat().prochaine_tentative, None);
}

#[tokio::test]
async fn un_certificat_valable_plus_de_trente_jours_n_est_pas_touche() {
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(valable(31)),
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(outils.compte("certificats:obtenir"), 0);
}

#[tokio::test]
async fn un_premier_certificat_n_est_jamais_demande_tout_seul() {
    let (mut service, outils) = coffre(Scenario {
        certificat: None,
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(
        outils.compte("certificats:obtenir"),
        0,
        "l'accord d'abonné est un geste de l'utilisateur"
    );
}

#[tokio::test]
async fn le_certificat_d_un_autre_domaine_n_est_pas_renouvele_tout_seul() {
    let autre = InfoCertificat {
        domaine: "autre.exemple.fr".to_owned(),
        ..valable(5)
    };
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(autre),
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(outils.compte("certificats:obtenir"), 0);
}

#[tokio::test]
async fn sans_moteur_en_marche_rien_n_est_renouvele() {
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(valable(5)),
        moteur: Err("raté".to_owned()),
        ..Scenario::default()
    });
    assert!(service.demarrer(DOMAINE).await.is_err());
    assert!(service.surveiller(DOMAINE).await.is_empty());
    assert_eq!(outils.compte("certificats:obtenir"), 0);
}

#[tokio::test]
async fn apres_un_echec_l_attente_grandit_puis_plafonne_et_un_succes_la_remet_a_zero() {
    let echec = || Err("Let's Encrypt : trop de demandes".to_owned());
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(valable(5)),
        reponses: vec![echec(), echec(), echec(), echec(), Ok(Vec::new())],
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();

    // Premier échec : on réessaiera dans 1 h, pas avant.
    let journal = service.surveiller(DOMAINE).await;
    assert_eq!(
        journal.last().map(String::as_str),
        Some("renouvellement raté (Let's Encrypt : trop de demandes) ; nouvel essai dans 1 h")
    );
    assert_eq!(service.etat().prochaine_tentative, Some(MAINTENANT + 3_600));
    assert_eq!(
        service.etat().certificat_message.as_deref(),
        Some("Let's Encrypt : trop de demandes")
    );
    outils.avancer(3_599);
    assert!(service.surveiller(DOMAINE).await.is_empty(), "trop tôt");
    assert_eq!(outils.compte("certificats:obtenir"), 1);

    // Deuxième échec, 6 h ; troisième, 24 h ; quatrième, 24 h encore (plafond).
    for (attendu_apres, heures) in [(21_600, 6), (86_400, 24), (86_400, 24)] {
        outils.avancer(1);
        let avant = (
            service.etat().prochaine_tentative.unwrap(),
            outils.horloge.load(Ordering::SeqCst),
        );
        assert!(avant.1 >= avant.0, "l'attente est passée");
        let journal = service.surveiller(DOMAINE).await;
        assert!(
            journal
                .last()
                .unwrap()
                .ends_with(&format!("nouvel essai dans {heures} h")),
            "{journal:?}"
        );
        assert_eq!(
            service.etat().prochaine_tentative,
            Some(outils.horloge.load(Ordering::SeqCst) + attendu_apres)
        );
        outils.avancer(attendu_apres);
    }
    assert_eq!(outils.compte("certificats:obtenir"), 4);

    // Le cinquième essai réussit : l'attente et le compte des échecs repartent de zéro.
    let journal = service.surveiller(DOMAINE).await;
    assert_eq!(journal.last().map(String::as_str), Some("certificat renouvelé"));
    assert_eq!(service.etat().prochaine_tentative, None);
    assert_eq!(service.etat().certificat_message, None);
    assert_eq!(service.echecs, 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Certificat demandé par l'utilisateur
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn un_premier_certificat_obtenu_demarre_le_relais_derriere_un_moteur_qui_tourne() {
    let (mut service, outils) = coffre(Scenario {
        certificat: None,
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    assert_eq!(service.etat().relais, EtatRelais::SansCertificat);
    service.obtenir_le_certificat(DOMAINE).await.unwrap();
    assert_eq!(
        outils.appels(),
        [
            "moteur:demarrer",
            "certificats:obtenir",
            "relais:demarrer(CHAINE-NEUVE)"
        ]
    );
    assert_eq!(service.etat().relais, EtatRelais::Actif);
    assert!(service.etat().certificat.is_some());
}

#[tokio::test]
async fn un_certificat_obtenu_sans_moteur_n_ouvre_pas_le_relais() {
    let (mut service, outils) = coffre(Scenario {
        certificat: None,
        ..Scenario::default()
    });
    // Le coffre n'est pas démarré : le certificat est rangé, rien n'écoute.
    service.obtenir_le_certificat(DOMAINE).await.unwrap();
    assert_eq!(outils.appels(), ["certificats:obtenir"]);
    assert_eq!(service.etat().relais, EtatRelais::Arrete);
    assert!(service.etat().certificat.is_some());
}

#[tokio::test]
async fn un_certificat_non_obtenu_garde_l_ancien_et_dit_pourquoi() {
    let (mut service, outils) = coffre(Scenario {
        certificat: Some(valable(5)),
        reponses: vec![Err("le fournisseur DNS refuse le jeton".to_owned())],
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    let erreur = service.obtenir_le_certificat(DOMAINE).await.unwrap_err();
    assert_eq!(erreur, "le fournisseur DNS refuse le jeton");
    assert_eq!(
        service.etat().certificat_message.as_deref(),
        Some("le fournisseur DNS refuse le jeton")
    );
    assert_eq!(
        service.etat().relais,
        EtatRelais::Actif,
        "l'ancien certificat reste servi"
    );
    assert_eq!(outils.compte("relais:remplacer"), 0);
    assert_eq!(
        outils.range.lock().unwrap().as_ref().map(|(i, _)| i.fin),
        Some(MAINTENANT + 5 * JOUR)
    );
}

#[tokio::test]
async fn un_remplacement_refuse_par_le_relais_garde_l_ancien_et_le_dit() {
    let (mut service, _) = coffre(Scenario {
        certificat: Some(valable(5)),
        remplacement: Err("la clé ne va pas avec le certificat".to_owned()),
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    service.obtenir_le_certificat(DOMAINE).await.unwrap();
    assert_eq!(
        service.etat().relais,
        EtatRelais::Actif,
        "le relais continue avec l'ancien"
    );
    let message = service.etat().certificat_message.clone().unwrap();
    // Messages fixes : un échec de test ne recopie rien de ce qui touche à un certificat dans le journal des tests.
    assert!(
        message.contains("refusé par le relais"),
        "l'état ne dit pas que le relais a refusé le certificat"
    );
    assert!(
        message.contains("la clé ne va pas avec le certificat"),
        "l'état ne donne pas la raison du refus"
    );
}

#[tokio::test]
async fn les_avertissements_d_une_emission_reussie_sont_gardes() {
    let (mut service, _) = coffre(Scenario {
        certificat: None,
        reponses: vec![Ok(vec![
            "le TXT _acme-challenge est à supprimer chez le fournisseur".to_owned(),
        ])],
        ..Scenario::default()
    });
    service.demarrer(DOMAINE).await.unwrap();
    service.obtenir_le_certificat(DOMAINE).await.unwrap();
    assert_eq!(
        service.etat().certificat_message.as_deref(),
        Some("le TXT _acme-challenge est à supprimer chez le fournisseur")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Arrêt et forme de l'état
// ---------------------------------------------------------------------------------------------------------------

#[tokio::test]
async fn l_arret_ferme_le_relais_avant_le_moteur_et_ne_se_repete_pas() {
    let (mut service, outils) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    service.arreter().await;
    let appels = outils.appels();
    assert_eq!(&appels[appels.len() - 2..], ["relais:arreter", "moteur:arreter"]);
    assert_eq!(service.etat().moteur, EtatMoteur::Arrete);
    assert_eq!(service.etat().relais, EtatRelais::Arrete);
    assert!(
        service.etat().certificat.is_some(),
        "le certificat rangé reste connu"
    );
    let avant = outils.appels().len();
    service.arreter().await;
    assert_eq!(outils.appels().len(), avant, "un second arrêt ne fait rien");
}

#[tokio::test]
async fn l_etat_a_la_forme_que_l_interface_lira() {
    let (mut service, _) = coffre(Scenario::default());
    service.demarrer(DOMAINE).await.unwrap();
    let json = serde_json::to_value(service.etat()).unwrap();
    assert_eq!(
        json["moteur"],
        serde_json::json!({ "etat": "actif", "pid": 4242, "port": 8000 })
    );
    assert_eq!(json["relais"], serde_json::json!({ "etat": "actif" }));
    assert_eq!(json["certificat"]["domaine"], DOMAINE);
    assert!(json["certificat"]["fin"].is_i64());
    assert_eq!(json["attente"], serde_json::Value::Null);
    assert_eq!(json["prochaineTentative"], serde_json::Value::Null);
    assert!(json.get("certificatMessage").is_some());

    let (mut en_attente, _) = coffre(Scenario {
        ancienne: Some("0.8.1".to_owned()),
        ..Scenario::default()
    });
    let _ = en_attente.demarrer(DOMAINE).await;
    let json = serde_json::to_value(en_attente.etat()).unwrap();
    assert_eq!(
        json["attente"],
        serde_json::json!({ "quoi": "ancienneVersion", "version": "0.8.1" })
    );
    assert_eq!(json["moteur"], serde_json::json!({ "etat": "arrete" }));
}

#[test]
fn les_erreurs_se_lisent_en_francais_sans_rien_de_secret() {
    assert_eq!(
        ErreurCoffre::AncienneVersion("0.8.1".to_owned()).to_string(),
        "une ancienne version d'Aria Vault (0.8.1) tourne encore : ferme-la d'abord"
    );
    assert_eq!(
        ErreurCoffre::RepriseAFaire.to_string(),
        "les données de la 0.8.x attendent d'être reprises"
    );
    assert_eq!(
        ErreurCoffre::Moteur("port pris".to_owned()).to_string(),
        "Vaultwarden ne démarre pas : port pris"
    );
}

#[tokio::test]
async fn reevaluer_l_attente_la_pose_ou_la_leve_sans_rien_demarrer() {
    let (mut service, outils) = coffre(Scenario {
        ancienne: Some("0.8.1".to_owned()),
        reprise: true,
        ..Scenario::default()
    });
    service.reevaluer_l_attente();
    assert_eq!(
        service.etat().attente,
        Some(Attente::AncienneVersion {
            version: "0.8.1".to_owned()
        })
    );
    // L'ancienne version est fermée : reste la reprise.
    service.heritage.ancienne = None;
    service.reevaluer_l_attente();
    assert_eq!(service.etat().attente, Some(Attente::Reprise));
    // La reprise est faite : plus rien n'attend.
    service.heritage.reprise = false;
    service.reevaluer_l_attente();
    assert_eq!(service.etat().attente, None);
    assert!(
        outils.appels().is_empty(),
        "réévaluer ne démarre rien : {:?}",
        outils.appels()
    );
    assert_eq!(service.etat().moteur, EtatMoteur::Arrete);
}

#[test]
fn les_bornes_du_renouvellement_et_du_service_a_la_seconde() {
    // La règle de renouvellement est ici, et nulle part ailleurs : 30 jours de la fin, ou un autre domaine, ou pas
    // encore valable. Servir demande un certificat pour ce domaine, ni expiré ni pas encore valable.
    let c = valable(90);
    let (debut, fin) = (c.debut, c.fin);
    assert!(!c.a_renouveler(DOMAINE, debut + JOUR), "au début de la validité");
    assert!(
        !c.a_renouveler(DOMAINE, fin - AVANT_FIN - 1),
        "une seconde de plus que 30 jours avant la fin"
    );
    assert!(c.a_renouveler(DOMAINE, fin - AVANT_FIN), "à 30 jours pile");
    assert!(c.a_renouveler(DOMAINE, fin + 1), "expiré");
    assert!(
        c.a_renouveler(DOMAINE, debut - 1),
        "pas encore valable : l'horloge ment ou le certificat est faux"
    );
    assert!(
        c.a_renouveler("autre.exemple.fr", debut + JOUR),
        "un autre domaine"
    );

    assert!(c.servable(DOMAINE, debut), "dès la première seconde");
    assert!(c.servable(DOMAINE, fin - 1), "jusqu'à la dernière");
    assert!(!c.servable(DOMAINE, fin), "plus à la seconde de la fin");
    assert!(!c.servable(DOMAINE, debut - 1), "pas avant le début");
    assert!(
        !c.servable("autre.exemple.fr", debut + JOUR),
        "pas pour un autre domaine"
    );
    // On peut servir un certificat qu'on renouvelle déjà : c'est le but du renouvellement à 30 jours.
    assert!(c.servable(DOMAINE, fin - AVANT_FIN) && c.a_renouveler(DOMAINE, fin - AVANT_FIN));
}
