//! Une requête DNS vers des résolveurs publics (Cloudflare, Quad9, Google), pour savoir vers quelle adresse un nom
//! pointe **vu d'Internet**.
//!
//! Pourquoi pas le résolveur de Windows : la box filtre souvent les réponses en adresse privée (protection contre le
//! « DNS rebinding »), si bien qu'un domaine qui pointe vers `192.168.1.20` n'y donnerait rien. Les résolveurs publics
//! répondent ; c'est ce que faisait la 0.8.x. DuckDNS ne laisse pas lire son enregistrement sans le modifier : c'est son
//! seul usage ici.
//!
//! Le protocole est minimal : une question `A`, en UDP, une réponse de 512 octets au plus. Une réponse qui ne se lit
//! pas, qui n'est pas celle de la question ou qui est tronquée est une erreur : on passe au résolveur suivant.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::Duration;

use ring::rand::{SecureRandom, SystemRandom};

/// Les résolveurs publics, dans l'ordre où on les essaie.
pub const RESOLVEURS: [&str; 3] = ["1.1.1.1:53", "9.9.9.9:53", "8.8.8.8:53"];
/// Le temps laissé à chaque résolveur.
const DELAI: Duration = Duration::from_secs(5);
/// Le plus grand nombre d'étiquettes lues dans un nom : un nom de 253 caractères en a 127 au plus. Un renvoi de
/// compression termine le nom sans être suivi : un message ne peut donc pas boucler.
const ETIQUETTES_MAX: usize = 128;

/// Ce que dit un résolveur d'un nom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reponse {
    /// Les adresses IPv4 du nom (aucune s'il n'a pas d'enregistrement A).
    Adresses(Vec<Ipv4Addr>),
    /// Le nom n'existe pas (NXDOMAIN) : inutile de demander à un autre.
    Inconnu,
}

/// La question « quelles sont les adresses IPv4 de ce nom ? », avec cet identifiant.
///
/// # Errors
/// Le nom est vide, trop long, a une étiquette vide ou de plus de 63 octets, ou n'est pas de l'ASCII.
pub fn question(identifiant: u16, nom: &str) -> Result<Vec<u8>, String> {
    let nom = nom.trim_end_matches('.');
    if nom.is_empty() || nom.len() > 253 || !nom.is_ascii() {
        return Err("nom de domaine invalide".to_owned());
    }
    let mut octets = Vec::with_capacity(18 + nom.len());
    octets.extend_from_slice(&identifiant.to_be_bytes());
    // Récursion demandée, une question, rien d'autre.
    octets.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for etiquette in nom.split('.') {
        let longueur = u8::try_from(etiquette.len()).map_err(|_| "nom de domaine invalide".to_owned())?;
        if longueur == 0 || longueur > 63 {
            return Err("nom de domaine invalide".to_owned());
        }
        octets.push(longueur);
        octets.extend_from_slice(etiquette.as_bytes());
    }
    // Fin du nom, type A, classe IN.
    octets.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x01]);
    Ok(octets)
}

fn u16_en(octets: &[u8], place: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*octets.get(place)?, *octets.get(place + 1)?]))
}

/// La place qui suit un nom (étiquettes, ou renvoi de compression sur deux octets), ou rien si le message est coupé ou
/// boucle.
fn apres_le_nom(octets: &[u8], mut place: usize) -> Option<usize> {
    for _ in 0..ETIQUETTES_MAX {
        let longueur = *octets.get(place)?;
        match longueur {
            0 => return Some(place + 1),
            // Un renvoi : deux octets, et le nom s'arrête là.
            l if l & 0xC0 == 0xC0 => {
                octets.get(place + 1)?;
                return Some(place + 2);
            }
            l if l & 0xC0 == 0 => place += 1 + usize::from(l),
            _ => return None,
        }
    }
    None
}

/// Lit la réponse à la question `identifiant`.
///
/// # Errors
/// Ce n'est pas la réponse attendue, elle est tronquée ou coupée, ou le résolveur dit une erreur (SERVFAIL, REFUSED…).
pub fn analyser(identifiant: u16, octets: &[u8]) -> Result<Reponse, String> {
    let illisible = || "réponse du résolveur illisible".to_owned();
    if octets.len() < 12 {
        return Err(illisible());
    }
    if u16_en(octets, 0) != Some(identifiant) {
        return Err("le résolveur a répondu à une autre question".to_owned());
    }
    let drapeaux = u16_en(octets, 2).ok_or_else(illisible)?;
    if drapeaux & 0x8000 == 0 {
        return Err("ce n'est pas une réponse".to_owned());
    }
    if drapeaux & 0x0200 != 0 {
        return Err("réponse du résolveur tronquée".to_owned());
    }
    match drapeaux & 0x000F {
        0 => {}
        3 => return Ok(Reponse::Inconnu),
        code => return Err(format!("le résolveur a répondu avec l'erreur {code}")),
    }
    let questions = u16_en(octets, 4).ok_or_else(illisible)?;
    let reponses = u16_en(octets, 6).ok_or_else(illisible)?;
    let mut place = 12;
    for _ in 0..questions {
        place = apres_le_nom(octets, place).ok_or_else(illisible)? + 4;
    }
    let mut adresses = Vec::new();
    for _ in 0..reponses {
        place = apres_le_nom(octets, place).ok_or_else(illisible)?;
        let type_ = u16_en(octets, place).ok_or_else(illisible)?;
        let classe = u16_en(octets, place + 2).ok_or_else(illisible)?;
        let longueur = usize::from(u16_en(octets, place + 8).ok_or_else(illisible)?);
        let donnees = place + 10;
        let fin = donnees + longueur;
        let rdata = octets.get(donnees..fin).ok_or_else(illisible)?;
        if type_ == 1
            && classe == 1
            && let [a, b, c, d] = *rdata
        {
            adresses.push(Ipv4Addr::new(a, b, c, d));
        }
        place = fin;
    }
    Ok(Reponse::Adresses(adresses))
}

/// Demande à un résolveur.
fn demander(serveur: SocketAddr, nom: &str, delai: Duration) -> Result<Reponse, String> {
    let mut alea = [0u8; 2];
    SystemRandom::new()
        .fill(&mut alea)
        .map_err(|_| "le hasard du système n'est pas disponible".to_owned())?;
    let identifiant = u16::from_be_bytes(alea);
    let question = question(identifiant, nom)?;
    let prise =
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("réseau indisponible : {e}"))?;
    prise.set_read_timeout(Some(delai)).map_err(|e| e.to_string())?;
    prise.set_write_timeout(Some(delai)).map_err(|e| e.to_string())?;
    // Une prise « connectée » ne reçoit que ce que dit ce résolveur.
    prise
        .connect(serveur)
        .map_err(|e| format!("réseau indisponible : {e}"))?;
    prise
        .send(&question)
        .map_err(|e| format!("réseau indisponible : {e}"))?;
    let mut tampon = [0u8; 4096];
    let lu = prise.recv(&mut tampon).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
            "le résolveur n'a pas répondu".to_owned()
        }
        _ => format!("réseau indisponible : {e}"),
    })?;
    analyser(identifiant, tampon.get(..lu).unwrap_or_default())
}

/// Les adresses IPv4 d'un nom, vues par ces résolveurs : le premier qui répond fait foi. Un nom inconnu n'a pas d'adresse
/// (on ne demande pas aux suivants) ; une erreur renvoie au suivant, et la dernière est rendue si tous échouent.
///
/// # Errors
/// Aucun résolveur n'a répondu.
pub fn resoudre_via(serveurs: &[SocketAddr], nom: &str, delai: Duration) -> Result<Vec<Ipv4Addr>, String> {
    let mut derniere = "aucun résolveur à interroger".to_owned();
    for serveur in serveurs {
        match demander(*serveur, nom, delai) {
            Ok(Reponse::Adresses(adresses)) => return Ok(adresses),
            Ok(Reponse::Inconnu) => return Ok(Vec::new()),
            Err(erreur) => derniere = erreur,
        }
    }
    Err(derniere)
}

/// Les adresses IPv4 d'un nom, vues par les résolveurs publics.
///
/// # Errors
/// Aucun résolveur n'a répondu.
pub fn resoudre(nom: &str) -> Result<Vec<Ipv4Addr>, String> {
    let serveurs: Vec<SocketAddr> = RESOLVEURS
        .iter()
        .filter_map(|s| s.to_socket_addrs().ok().and_then(|mut a| a.next()))
        .collect();
    resoudre_via(&serveurs, nom, DELAI)
}

#[cfg(test)]
#[path = "dns_public_tests.rs"]
mod tests;
