//! Le service du coffre : ce qui enchaîne la relève, la reprise, Vaultwarden, le certificat et le relais HTTPS, dans
//! l'ordre qui garde le coffre sûr, et ce qui les surveille ensuite.
//!
//! Ce module ne fait rien d'autre que décider : il pilote les pièces par quatre petits traits ([`Heritage`],
//! [`Moteur`], [`Certificats`], [`Relais`]), que les tests remplacent par des faux. Les pièces réelles (processus,
//! Let's Encrypt, port 443) sont branchées par la PR suivante.
//!
//! Les règles, que les tests vérifient :
//! 1. **Rien ne démarre tant qu'une ancienne version tourne ou que la reprise est à faire.** Ce sont des gestes que
//!    l'utilisateur doit accepter (fermer sa 0.8.x, copier ses données) : le service dit ce qui attend, il ne le fait
//!    pas de lui-même.
//! 2. **Le moteur d'abord.** Le relais ne démarre que derrière un moteur qui tourne, et seulement avec un certificat
//!    valide pour le domaine. Sans certificat, le coffre reste joignable en local et le dit.
//! 3. **Si Vaultwarden s'arrête, le relais s'arrête** : il ne relaierait plus que des 502.
//! 4. **Le certificat se renouvelle tout seul seulement s'il en existe déjà un.** En obtenir un premier passe par
//!    l'accord de l'utilisateur (l'accord d'abonné de Let's Encrypt). Après un échec, l'attente grandit (1 h, 6 h,
//!    24 h) : Let's Encrypt limite les validations ratées.
//! 5. **À l'arrêt, le relais d'abord**, puis le moteur : plus personne n'arrive au moment où Vaultwarden s'éteint.
//!
//! Aucun message d'état ne contient de secret : les erreurs des pièces sont déjà celles qu'on peut journaliser.

use serde::Serialize;

use crate::certificat::Certificat;

/// Les attentes après un échec de renouvellement, en secondes : 1 h, 6 h, puis 24 h.
const ATTENTES_APRES_ECHEC: [i64; 3] = [3_600, 21_600, 86_400];

/// On renouvelle à 30 jours de la fin, comme `certificat::stockage` (une seule règle).
const AVANT_FIN: i64 = crate::certificat::stockage::AVANT_FIN;

/// Ce qui reste d'une version précédente.
pub trait Heritage {
    /// La version d'une ancienne Aria Vault encore lancée, sans rien fermer.
    fn ancienne_version_lancee(&mut self) -> Option<String>;
    /// Les données de la 0.8.x attendent d'être reprises (`config.json` présent, reprise pas encore faite).
    fn reprise_a_faire(&self) -> bool;
}

/// Ce que le moteur dit de lui quand il tourne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoMoteur {
    pub pid: u32,
    pub port: u16,
}

/// Vaultwarden.
pub trait Moteur {
    /// Démarre Vaultwarden et attend qu'il réponde.
    ///
    /// # Errors
    /// Le message à montrer : port pris, moteur altéré, Vaultwarden qui s'arrête ou ne répond pas.
    async fn demarrer(&mut self) -> Result<InfoMoteur, String>;
    async fn arreter(&mut self);
    /// Vrai tant que le processus tourne.
    fn est_actif(&mut self) -> bool;
}

/// Un certificat rangé, tel que le service le voit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoCertificat {
    pub domaine: String,
    /// Secondes depuis 1970.
    pub debut: i64,
    pub fin: i64,
}

impl InfoCertificat {
    /// Renouveler : autre domaine, pas encore valable, ou fin dans 30 jours ou moins.
    fn a_renouveler(&self, domaine: &str, maintenant: i64) -> bool {
        self.domaine != domaine || maintenant < self.debut || self.fin - maintenant <= AVANT_FIN
    }

    /// Servir : pour ce domaine, et ni expiré ni pas encore valable.
    fn servable(&self, domaine: &str, maintenant: i64) -> bool {
        self.domaine == domaine && maintenant >= self.debut && maintenant < self.fin
    }
}

/// Le certificat HTTPS.
pub trait Certificats {
    /// Le certificat rangé, s'il y en a un qui se lit.
    fn range(&self) -> Option<(InfoCertificat, Certificat)>;
    /// Obtient un certificat pour `domaine` et le range. Rend les avertissements (un TXT à supprimer à la main).
    ///
    /// # Errors
    /// Le message à montrer : fournisseur DNS, Let's Encrypt, rangement.
    async fn obtenir(&mut self, domaine: &str) -> Result<Vec<String>, String>;
}

/// Le relais HTTPS.
pub trait Relais {
    /// Écoute sur le 443 et sert ce certificat.
    ///
    /// # Errors
    /// Le message à montrer : port pris, certificat refusé.
    async fn demarrer(&mut self, certificat: &Certificat) -> Result<(), String>;
    /// Les nouvelles connexions prendront ce certificat.
    ///
    /// # Errors
    /// Le certificat est refusé : l'ancien reste servi.
    fn remplacer(&mut self, certificat: &Certificat) -> Result<(), String>;
    async fn arreter(&mut self);
    /// Vrai tant que le relais sert.
    fn est_actif(&self) -> bool;
}

/// Ce que l'utilisateur doit faire avant que le coffre démarre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "quoi", rename_all = "camelCase")]
pub enum Attente {
    /// Une ancienne version tourne : la fermer.
    AncienneVersion { version: String },
    /// Les données de la 0.8.x sont à reprendre.
    Reprise,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "etat", rename_all = "camelCase")]
pub enum EtatMoteur {
    Arrete,
    Actif { pid: u32, port: u16 },
    EnEchec { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "etat", rename_all = "camelCase")]
pub enum EtatRelais {
    Arrete,
    Actif,
    /// Pas de certificat valide pour ce domaine : le coffre n'est joignable qu'en local.
    SansCertificat,
    EnEchec {
        message: String,
    },
}

/// Tout ce que l'interface montre du coffre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EtatCoffre {
    pub attente: Option<Attente>,
    pub moteur: EtatMoteur,
    pub relais: EtatRelais,
    pub certificat: Option<InfoCertificat>,
    /// La prochaine tentative de renouvellement, s'il y a eu un échec (secondes depuis 1970).
    pub prochaine_tentative: Option<i64>,
    /// Le dernier échec de renouvellement, ou les avertissements du dernier succès.
    pub certificat_message: Option<String>,
}

impl EtatCoffre {
    const fn arrete() -> Self {
        Self {
            attente: None,
            moteur: EtatMoteur::Arrete,
            relais: EtatRelais::Arrete,
            certificat: None,
            prochaine_tentative: None,
            certificat_message: None,
        }
    }
}

/// Pourquoi le coffre ne démarre pas.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCoffre {
    #[error("une ancienne version d'Aria Vault ({0}) tourne encore : ferme-la d'abord")]
    AncienneVersion(String),
    #[error("les données de la 0.8.x attendent d'être reprises")]
    RepriseAFaire,
    #[error("Vaultwarden ne démarre pas : {0}")]
    Moteur(String),
}

/// Le service du coffre.
pub struct Coffre<H, M, C, R> {
    heritage: H,
    moteur: M,
    certificats: C,
    relais: R,
    etat: EtatCoffre,
    maintenant: Box<dyn Fn() -> i64 + Send>,
    /// Les échecs de renouvellement de suite.
    echecs: usize,
}

impl<H: Heritage, M: Moteur, C: Certificats, R: Relais> Coffre<H, M, C, R> {
    pub fn new(
        heritage: H,
        moteur: M,
        certificats: C,
        relais: R,
        maintenant: Box<dyn Fn() -> i64 + Send>,
    ) -> Self {
        Self {
            heritage,
            moteur,
            certificats,
            relais,
            etat: EtatCoffre::arrete(),
            maintenant,
            echecs: 0,
        }
    }

    pub const fn etat(&self) -> &EtatCoffre {
        &self.etat
    }

    /// Relit ce qui attend l'utilisateur (une ancienne version à fermer, des données à reprendre) **sans rien
    /// démarrer** : au lancement, pour que l'interface le voie tout de suite, et après chaque geste que l'utilisateur
    /// vient d'accepter.
    pub fn reevaluer_l_attente(&mut self) {
        self.etat.attente = if let Some(version) = self.heritage.ancienne_version_lancee() {
            Some(Attente::AncienneVersion { version })
        } else if self.heritage.reprise_a_faire() {
            Some(Attente::Reprise)
        } else {
            None
        };
    }

    /// Les certificats du service, pour régler ce que l'utilisateur a accepté avant d'en demander un.
    pub const fn certificats_mut(&mut self) -> &mut C {
        &mut self.certificats
    }

    /// Démarre le coffre pour ce domaine : le moteur, puis le relais si un certificat valide existe.
    ///
    /// # Errors
    /// Une ancienne version tourne, la reprise est à faire, ou Vaultwarden ne démarre pas. Dans tous les cas, rien
    /// d'autre n'est démarré. Un relais qui ne démarre pas n'est pas une erreur : le coffre reste joignable en local,
    /// et l'état le dit.
    pub async fn demarrer(&mut self, domaine: &str) -> Result<(), ErreurCoffre> {
        if let Some(version) = self.heritage.ancienne_version_lancee() {
            self.etat.attente = Some(Attente::AncienneVersion {
                version: version.clone(),
            });
            return Err(ErreurCoffre::AncienneVersion(version));
        }
        if self.heritage.reprise_a_faire() {
            self.etat.attente = Some(Attente::Reprise);
            return Err(ErreurCoffre::RepriseAFaire);
        }
        self.etat.attente = None;
        match self.moteur.demarrer().await {
            Ok(info) => {
                self.etat.moteur = EtatMoteur::Actif {
                    pid: info.pid,
                    port: info.port,
                };
            }
            Err(message) => {
                self.etat.moteur = EtatMoteur::EnEchec {
                    message: message.clone(),
                };
                return Err(ErreurCoffre::Moteur(message));
            }
        }
        self.demarrer_le_relais(domaine).await;
        Ok(())
    }

    /// Le relais, derrière un moteur qui tourne, avec le certificat rangé s'il sert pour ce domaine.
    async fn demarrer_le_relais(&mut self, domaine: &str) {
        let maintenant = (self.maintenant)();
        let Some((info, certificat)) = self.certificats.range() else {
            self.etat.certificat = None;
            self.etat.relais = EtatRelais::SansCertificat;
            return;
        };
        self.etat.certificat = Some(info.clone());
        if !info.servable(domaine, maintenant) {
            self.etat.relais = EtatRelais::SansCertificat;
            return;
        }
        self.etat.relais = match self.relais.demarrer(&certificat).await {
            Ok(()) => EtatRelais::Actif,
            Err(message) => EtatRelais::EnEchec { message },
        };
    }

    /// Obtient un premier certificat, ou un nouveau, pour ce domaine, à la demande de l'utilisateur ; puis le fait
    /// servir : en remplaçant celui du relais s'il tourne, en le démarrant sinon (si le moteur tourne).
    ///
    /// # Errors
    /// Le message à montrer si le certificat n'est pas obtenu. L'ancien certificat, s'il y en a un, reste servi.
    pub async fn obtenir_le_certificat(&mut self, domaine: &str) -> Result<(), String> {
        let avertissements = match self.certificats.obtenir(domaine).await {
            Ok(avertissements) => avertissements,
            Err(message) => {
                self.etat.certificat_message = Some(message.clone());
                return Err(message);
            }
        };
        self.echecs = 0;
        self.etat.prochaine_tentative = None;
        self.etat.certificat_message = (!avertissements.is_empty()).then(|| avertissements.join(" ; "));
        self.faire_servir(domaine).await;
        Ok(())
    }

    /// Le certificat rangé, servi : remplacé à chaud si le relais tourne, démarré sinon (si le moteur tourne).
    async fn faire_servir(&mut self, domaine: &str) {
        let Some((info, certificat)) = self.certificats.range() else {
            return;
        };
        self.etat.certificat = Some(info);
        if self.relais.est_actif() {
            if let Err(message) = self.relais.remplacer(&certificat) {
                // L'ancien certificat reste servi : on le dit sans arrêter le relais.
                self.etat.certificat_message = Some(format!(
                    "le nouveau certificat est refusé par le relais : {message}"
                ));
            }
        } else if matches!(self.etat.moteur, EtatMoteur::Actif { .. }) {
            self.demarrer_le_relais(domaine).await;
        }
    }

    /// Un tour de surveillance : le moteur tourne-t-il encore, le relais aussi, le certificat est-il à renouveler ?
    /// Rend les lignes à écrire au journal.
    pub async fn surveiller(&mut self, domaine: &str) -> Vec<String> {
        let mut journal = Vec::new();
        if matches!(self.etat.moteur, EtatMoteur::Actif { .. }) && !self.moteur.est_actif() {
            self.etat.moteur = EtatMoteur::EnEchec {
                message: "Vaultwarden s'est arrêté".to_owned(),
            };
            journal.push("Vaultwarden s'est arrêté : le relais est arrêté aussi".to_owned());
            if self.relais.est_actif() {
                self.relais.arreter().await;
            }
            self.etat.relais = EtatRelais::Arrete;
            return journal;
        }
        if self.etat.relais == EtatRelais::Actif && !self.relais.est_actif() {
            self.etat.relais = EtatRelais::EnEchec {
                message: "le relais s'est arrêté".to_owned(),
            };
            journal.push("le relais HTTPS s'est arrêté".to_owned());
        }
        if matches!(self.etat.moteur, EtatMoteur::Actif { .. }) {
            self.renouveler_si_besoin(domaine, &mut journal).await;
        }
        journal
    }

    /// Renouvelle le certificat s'il en existe un à renouveler et que l'attente d'un éventuel échec est passée.
    /// Sans certificat, rien : en obtenir un premier est un geste de l'utilisateur.
    async fn renouveler_si_besoin(&mut self, domaine: &str, journal: &mut Vec<String>) {
        let maintenant = (self.maintenant)();
        let Some((info, _)) = self.certificats.range() else {
            return;
        };
        if !info.a_renouveler(domaine, maintenant) {
            return;
        }
        // Un certificat pour un autre domaine n'est pas à renouveler tout seul : le domaine a été changé par
        // l'utilisateur, qui obtiendra le nouveau certificat lui-même.
        if info.domaine != domaine {
            return;
        }
        if self
            .etat
            .prochaine_tentative
            .is_some_and(|quand| maintenant < quand)
        {
            return;
        }
        journal.push(format!("renouvellement du certificat de {domaine}"));
        match self.obtenir_le_certificat(domaine).await {
            Ok(()) => journal.push("certificat renouvelé".to_owned()),
            Err(message) => {
                let attente = ATTENTES_APRES_ECHEC[self.echecs.min(ATTENTES_APRES_ECHEC.len() - 1)];
                self.echecs += 1;
                self.etat.prochaine_tentative = Some(maintenant + attente);
                journal.push(format!(
                    "renouvellement raté ({message}) ; nouvel essai dans {} h",
                    attente / 3_600
                ));
            }
        }
    }

    /// Arrête le relais, puis le moteur.
    pub async fn arreter(&mut self) {
        if self.relais.est_actif() {
            self.relais.arreter().await;
        }
        if matches!(self.etat.moteur, EtatMoteur::Actif { .. }) {
            self.moteur.arreter().await;
        }
        let certificat = self.etat.certificat.take();
        self.etat = EtatCoffre::arrete();
        self.etat.certificat = certificat;
    }
}

#[cfg(windows)]
pub mod avant_moteur;
#[cfg(windows)]
pub mod commandes;
#[cfg(windows)]
pub mod export;
#[cfg(windows)]
pub mod greffon;
#[cfg(windows)]
pub mod ip;

pub mod presence;
#[cfg(windows)]
pub mod reel;
#[cfg(windows)]
pub mod reglages;
#[cfg(windows)]
pub mod sauvegardes;
#[cfg(windows)]
pub mod services;
#[cfg(windows)]
pub mod smtp;

#[cfg(test)]
mod tests;
