//! La carte réseau de ce PC qui mène à Internet : son adresse IPv4, son nom et son adresse MAC.
//!
//! L'adresse se trouve en « connectant » une prise UDP vers un résolveur public : rien n'est envoyé, le système choisit
//! seulement la route, et dit de quelle adresse locale elle part. Le nom de la carte et son adresse MAC (que la box
//! demande pour réserver l'adresse) viennent de Windows (`GetAdaptersAddresses`).

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use super::Locale;

/// L'adresse vers laquelle on « connecte » la prise : un résolveur public, jamais contacté.
const POUR_LA_ROUTE: &str = "1.1.1.1:53";

/// La carte réseau qui mène à Internet.
///
/// # Errors
/// Aucune connexion réseau (pas de route vers Internet, ou pas d'adresse IPv4).
pub fn trouver_locale() -> Result<Locale, String> {
    let prise =
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("aucune connexion réseau : {e}"))?;
    prise
        .connect(POUR_LA_ROUTE)
        .map_err(|e| format!("aucune connexion réseau : {e}"))?;
    let SocketAddr::V4(adresse) = prise.local_addr().map_err(|e| e.to_string())? else {
        return Err("aucune adresse IPv4 sur ce PC".to_owned());
    };
    let ip = *adresse.ip();
    let (interface, mac) = carte_de(ip).unwrap_or_default();
    Ok(Locale { ip, interface, mac })
}

/// L'adresse MAC écrite comme `ipconfig /all` : `3C-52-82-AA-BB-CC`.
pub fn ecrire_la_mac(octets: &[u8]) -> String {
    octets
        .iter()
        .map(|o| format!("{o:02X}"))
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(not(windows))]
fn carte_de(_ip: Ipv4Addr) -> Option<(String, String)> {
    None
}

/// Le nom et l'adresse MAC de la carte qui porte cette adresse IPv4.
#[cfg(windows)]
fn carte_de(ip: Ipv4Addr) -> Option<(String, String)> {
    use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let drapeaux = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut taille: u32 = 16 * 1024;
    // Windows peut demander un tampon plus grand : on réessaie avec la taille qu'il donne, quelques fois.
    for _ in 0..4 {
        // Des mots de 8 octets : le tampon doit être aligné pour les structures que Windows y écrit.
        let mut tampon = vec![0u64; usize::try_from(taille).ok()?.div_ceil(8)];
        let debut = tampon.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY : `debut` pointe vers un tampon de `taille` octets, aligné sur 8, qui vit pendant tout l'appel et la
        // lecture qui suit ; Windows y écrit une liste chaînée de cartes dont chaque pointeur (suivant, adresses,
        // nom) pointe dans ce même tampon, et que le parcours ci-dessous ne suit que s'il n'est pas nul.
        #[allow(unsafe_code)]
        let code = unsafe {
            GetAdaptersAddresses(u32::from(AF_INET.0), drapeaux, None, Some(debut), &raw mut taille)
        };
        if code == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if code != 0 {
            return None;
        }
        // SAFETY : voir ci-dessus ; les pointeurs de la liste sont ceux que Windows vient d'écrire dans `tampon`, qui
        // est encore là. `lpSockaddr` d'une adresse IPv4 (`AF_INET`) pointe vers un `SOCKADDR_IN`.
        #[allow(unsafe_code)]
        unsafe {
            let mut carte = debut.cast_const();
            while !carte.is_null() {
                let c = &*carte;
                let mut adresse = c.FirstUnicastAddress;
                while !adresse.is_null() {
                    let a = &*adresse;
                    let socket = a.Address.lpSockaddr;
                    if !socket.is_null() && (*socket).sa_family == AF_INET {
                        let sin = &*socket.cast::<SOCKADDR_IN>();
                        if Ipv4Addr::from(sin.sin_addr.S_un.S_addr.to_ne_bytes()) == ip {
                            let longueur = usize::try_from(c.PhysicalAddressLength)
                                .ok()?
                                .min(c.PhysicalAddress.len());
                            let nom = c.FriendlyName.to_string().unwrap_or_default();
                            return Some((nom, ecrire_la_mac(c.PhysicalAddress.get(..longueur)?)));
                        }
                    }
                    adresse = a.Next;
                }
                carte = c.Next;
            }
        }
        return None;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_adresse_mac_s_ecrit_comme_ipconfig() {
        assert_eq!(
            ecrire_la_mac(&[0x3C, 0x52, 0x82, 0xAA, 0xBB, 0x0C]),
            "3C-52-82-AA-BB-0C"
        );
        assert_eq!(ecrire_la_mac(&[]), "");
        assert_eq!(ecrire_la_mac(&[0x00]), "00");
    }

    /// Sur une machine branchée, la carte se trouve et son adresse est celle d'une carte réelle. Sans réseau, le test ne
    /// dit rien : il ne s'agit pas de tester la box.
    #[test]
    fn la_carte_de_cette_machine_se_trouve_si_elle_est_en_ligne() {
        if let Ok(locale) = trouver_locale() {
            assert!(
                !locale.ip.is_unspecified() && !locale.ip.is_loopback(),
                "{}",
                locale.ip
            );
            if !locale.mac.is_empty() {
                assert_eq!(locale.mac.split('-').count(), 6, "{}", locale.mac);
                assert!(locale.mac.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
            }
        }
    }

    /// À lancer à la main (`cargo test -- --ignored --nocapture montre_la_carte`) pour comparer avec `ipconfig /all`.
    #[test]
    #[ignore = "montre la carte réelle de cette machine, à comparer à la main avec ipconfig /all"]
    fn montre_la_carte() {
        let locale = trouver_locale().unwrap();
        println!(
            "CARTE ip={} interface={:?} mac={:?}",
            locale.ip, locale.interface, locale.mac
        );
    }
}
