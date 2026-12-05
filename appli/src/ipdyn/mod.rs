//! Faire pointer le domaine vers l'adresse IP locale de ce PC.
//!
//! Toutes les 10 minutes : l'adresse privée de la carte réseau qui mène à Internet est comparée à l'adresse publiée chez
//! le fournisseur DNS ; si elles diffèrent, l'enregistrement A est mis à jour. Réserver l'adresse du PC sur la box reste
//! conseillé : entre deux vérifications, ou le temps que les caches DNS suivent, le téléphone chercherait le coffre à
//! l'ancienne adresse.
//!
//! **Seules les adresses de réseau local** (`192.168.x.x`, `10.x.x.x`, `172.16-31.x.x`) **sont publiées** : une adresse de
//! VPN ou une adresse publique ne doit jamais finir chez le fournisseur DNS par erreur.

pub mod dns_public;
pub mod locale;

use std::net::Ipv4Addr;
use std::time::Duration;

use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::dns::Dns;

/// Le temps entre deux vérifications.
pub const INTERVALLE: Duration = Duration::from_secs(10 * 60);

/// La carte réseau de ce PC qui mène à Internet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Locale {
    pub ip: Ipv4Addr,
    /// Le nom de la carte (`Ethernet`, `Wi-Fi`) ; vide si Windows ne le donne pas.
    pub interface: String,
    /// L'adresse MAC, comme `ipconfig /all` l'écrit ; vide si Windows ne la donne pas.
    pub mac: String,
}

/// Ce que la page montre.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Etat {
    /// La publication automatique est activée.
    pub actif: bool,
    /// La carte réseau de ce PC.
    pub locale: Option<Locale>,
    /// L'adresse enregistrée chez le fournisseur.
    pub publiee: Option<Ipv4Addr>,
    /// La dernière vérification réussie (RFC 3339).
    pub verifie: Option<String>,
    /// La dernière mise à jour faite par Aria (RFC 3339).
    pub modifie: Option<String>,
    /// La dernière erreur.
    pub erreur: Option<String>,
    /// Une adresse non publiable, etc.
    pub avertissement: Option<String>,
}

/// Ce que le veilleur demande au réseau : sa carte, et la vue d'Internet sur un nom.
pub trait Reseau {
    /// La carte réseau qui mène à Internet.
    ///
    /// # Errors
    /// Aucune connexion réseau.
    fn locale(&self) -> Result<Locale, String>;

    /// Les adresses IPv4 d'un nom, vues par des résolveurs publics ; aucune s'il n'existe pas.
    ///
    /// # Errors
    /// Aucun résolveur n'a répondu.
    fn resoudre(&self, hote: &str) -> Result<Vec<Ipv4Addr>, String>;
}

/// Le vrai réseau.
pub struct ReseauReel;

impl Reseau for ReseauReel {
    fn locale(&self) -> Result<Locale, String> {
        locale::trouver_locale()
    }

    fn resoudre(&self, hote: &str) -> Result<Vec<Ipv4Addr>, String> {
        dns_public::resoudre(hote)
    }
}

/// Cette adresse peut-elle servir au coffre ? Une adresse privée du réseau local.
pub const fn publiable(ip: Ipv4Addr) -> bool {
    ip.is_private()
}

fn rfc3339(date: OffsetDateTime) -> Option<String> {
    date.format(&Rfc3339).ok()
}

/// Garde l'état entre deux vérifications.
pub struct Veilleur<R: Reseau> {
    reseau: R,
    etat: Etat,
    /// Après une mise à jour, la lecture DNS peut encore donner l'ancienne adresse (les caches) : on ne republie pas la
    /// même adresse pendant ce délai.
    derniere_ip: Option<Ipv4Addr>,
    modifie_a: Option<OffsetDateTime>,
    maintenant: fn() -> OffsetDateTime,
}

impl<R: Reseau> Veilleur<R> {
    pub fn new(reseau: R) -> Self {
        Self::avec_horloge(reseau, OffsetDateTime::now_utc)
    }

    pub fn avec_horloge(reseau: R, maintenant: fn() -> OffsetDateTime) -> Self {
        Self {
            reseau,
            etat: Etat::default(),
            derniere_ip: None,
            modifie_a: None,
            maintenant,
        }
    }

    pub const fn etat(&self) -> &Etat {
        &self.etat
    }

    fn echec(&mut self, erreur: String) -> String {
        self.etat.erreur = Some(erreur.clone());
        erreur
    }

    /// Fait une passe : relève la carte, lit l'adresse publiée, et publie si besoin. Rend le message d'une mise à jour
    /// faite, s'il y en a une.
    ///
    /// `dns` : le fournisseur, s'il est configuré (domaine et identifiants valides) ; rien sinon, et seule la carte
    /// réseau est relevée. `actif` : la publication est activée ; sinon on lit, on ne touche à rien.
    ///
    /// # Errors
    /// La lecture de l'adresse publiée, la carte réseau ou la mise à jour a échoué ; l'erreur est aussi dans l'état.
    pub fn verifier(
        &mut self,
        dns: Option<&dyn Dns>,
        domaine: &str,
        actif: bool,
    ) -> Result<Option<String>, String> {
        let locale = self.reseau.locale();
        self.etat.actif = actif;
        if let Ok(l) = &locale {
            self.etat.locale = Some(l.clone());
        }
        let Some(dns) = dns else {
            return Ok(None);
        };
        let lue = if dns.lecture_par_dns_public() {
            self.reseau
                .resoudre(domaine)
                .map(|adresses| adresses.first().copied())
        } else {
            dns.lire_a(domaine).map_err(|e| e.to_string())
        };
        let publiee = match lue {
            Ok(publiee) => publiee,
            Err(erreur) => return Err(self.echec(format!("lecture de l'adresse publiée : {erreur}"))),
        };
        let maintenant = (self.maintenant)();
        self.etat.publiee = publiee;
        self.etat.verifie = rfc3339(maintenant);
        self.etat.erreur = None;
        self.etat.avertissement = None;
        if !actif {
            return Ok(None);
        }
        let locale = match locale {
            Ok(locale) => locale,
            Err(erreur) => return Err(self.echec(erreur)),
        };
        if !publiable(locale.ip) {
            self.etat.avertissement = Some(format!(
                "{} n'est pas une adresse de réseau local : rien n'est publié",
                locale.ip
            ));
            return Ok(None);
        }
        if publiee == Some(locale.ip) {
            return Ok(None);
        }
        let recent = self.derniere_ip == Some(locale.ip)
            && self.modifie_a.is_some_and(|m| {
                maintenant - m < time::Duration::try_from(INTERVALLE * 2).unwrap_or_default()
            });
        if recent {
            // Déjà publiée : les caches DNS n'ont pas encore suivi.
            return Ok(None);
        }
        if let Err(erreur) = dns.publier_a(domaine, locale.ip) {
            return Err(self.echec(format!("mise à jour de l'adresse chez le fournisseur : {erreur}")));
        }
        self.derniere_ip = Some(locale.ip);
        self.etat.publiee = Some(locale.ip);
        self.modifie_a = Some(maintenant);
        self.etat.modifie = rfc3339(maintenant);
        Ok(Some(match publiee {
            Some(ancienne) => format!("Adresse de {domaine} mise à jour : {ancienne} → {}", locale.ip),
            None => format!("Adresse de {domaine} publiée : {}", locale.ip),
        }))
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
