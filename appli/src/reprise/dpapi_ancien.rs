//! DPAPI comme la 0.8.x l'utilisait : pour le compte de l'utilisateur, **sans entropie**, avec la description
//! « Aria Vault ». Le socle, lui, ajoute le nom de l'appli comme entropie : ses fichiers ne se déchiffrent pas ici,
//! et ceux de la 0.8.x ne se déchiffrent pas avec le socle. Ce type ne sert donc qu'à relire les secrets de
//! l'ancien `config.json` avant de les ranger dans `secrets\` avec la protection du socle.

use std::io;

use aria_coeur::secrets::Protection;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::w;

/// La description que la 0.8.x donnait à ses blocs.
const DESCRIPTION_ANCIENNE: windows::core::PCWSTR = w!("Aria Vault");

/// DPAPI de la 0.8.x.
pub struct DpapiAncien;

/// Un bloc d'octets à donner à DPAPI, qui ne fait que le lire.
fn bloc(octets: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    let taille = u32::try_from(octets.len()).map_err(|_| io::Error::other("secret trop long"))?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: taille,
        pbData: octets.as_ptr().cast_mut(),
    })
}

/// Recopie ce que DPAPI a alloué, puis le rend au système.
#[allow(unsafe_code)]
fn recopier(sortie: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if sortie.pbData.is_null() {
        return Vec::new();
    }
    let taille = usize::try_from(sortie.cbData).unwrap_or(0);
    // SAFETY : DPAPI a rempli `sortie` avec un bloc de `cbData` octets alloué par LocalAlloc, lu ici une seule
    // fois puis libéré par LocalFree, comme le demande sa documentation.
    unsafe {
        let copie = std::slice::from_raw_parts(sortie.pbData, taille).to_vec();
        let _ = LocalFree(Some(HLOCAL(sortie.pbData.cast())));
        copie
    }
}

impl Protection for DpapiAncien {
    /// Chiffre comme la 0.8.x. Seuls les tests s'en servent, pour fabriquer des blocs d'avant.
    #[allow(unsafe_code)]
    fn proteger(&self, clair: &[u8]) -> io::Result<Vec<u8>> {
        let entree = bloc(clair)?;
        let mut sortie = CRYPT_INTEGER_BLOB::default();
        // SAFETY : le bloc d'entrée pointe sur une tranche vivante pendant l'appel, que DPAPI ne modifie pas ; la
        // description est une chaîne constante ; la sortie est un bloc vide que DPAPI remplit, rendu par `recopier`.
        unsafe {
            CryptProtectData(
                &raw const entree,
                DESCRIPTION_ANCIENNE,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut sortie,
            )
        }
        .map_err(io::Error::other)?;
        Ok(recopier(sortie))
    }

    #[allow(unsafe_code)]
    fn deproteger(&self, chiffre: &[u8]) -> io::Result<Vec<u8>> {
        let entree = bloc(chiffre)?;
        let mut sortie = CRYPT_INTEGER_BLOB::default();
        // SAFETY : comme pour `proteger` ; aucune entropie, aucune description demandée en retour.
        unsafe {
            CryptUnprotectData(
                &raw const entree,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut sortie,
            )
        }
        .map_err(io::Error::other)?;
        Ok(recopier(sortie))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aria_coeur::secrets::Dpapi;

    #[test]
    fn un_bloc_de_la_0_8_se_relit() {
        let chiffre = DpapiAncien.proteger("jeton é".as_bytes()).unwrap();
        assert!(!chiffre.windows(5).any(|w| w == b"jeton"));
        assert_eq!(DpapiAncien.deproteger(&chiffre).unwrap(), "jeton é".as_bytes());
    }

    #[test]
    fn un_bloc_du_socle_ne_se_relit_pas_a_l_ancienne() {
        let nom = "un_bloc_du_socle_ne_se_relit_pas_a_l_ancienne";
        crate::essais::avec_l_identite_de_l_appli(module_path!(), nom, || {
            // L'entropie du socle (le nom de l'appli) est la raison d'être de ce module.
            let chiffre = Dpapi.proteger(b"secret").unwrap();
            assert!(DpapiAncien.deproteger(&chiffre).is_err());
        });
    }

    #[test]
    fn un_bloc_de_la_0_8_ne_se_relit_pas_avec_le_socle() {
        let chiffre = DpapiAncien.proteger(b"secret").unwrap();
        assert!(Dpapi.deproteger(&chiffre).is_err());
    }

    #[test]
    fn un_bloc_abime_est_refuse() {
        let mut chiffre = DpapiAncien.proteger(b"abc").unwrap();
        if let Some(dernier) = chiffre.last_mut() {
            *dernier ^= 0xff;
        }
        assert!(DpapiAncien.deproteger(&chiffre).is_err());
    }
}
