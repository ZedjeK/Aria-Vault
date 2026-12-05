//! Le chiffrement des sauvegardes par une phrase de passe : scrypt pour dériver la clé, AES-256-GCM pour chiffrer et
//! authentifier. **Le format est celui de la 0.8.x** (paquet Go `chiffre`) : une sauvegarde chiffrée par la 0.8.x se
//! restaure ici, et réciproquement.
//!
//! ```text
//! magie (8 o) | log2(N) | r | p | sel (16 o) | préfixe de nonce (7 o) | bloc 0 | bloc 1 | …
//! ```
//!
//! Chaque bloc porte 64 Kio de clair (le dernier, moins : il peut même être vide) et son étiquette de 16 octets. Le
//! nonce de chaque bloc est `préfixe | compteur (4 o, grand-boutiste) | dernier (1 o)` ; l'en-tête entier est la donnée
//! authentifiée de chaque bloc. Un bloc retiré, déplacé ou ajouté, un fichier tronqué, le moindre octet changé :
//! le déchiffrement échoue. Rien n'est écrit avant que son bloc soit authentifié.
//!
//! Le même en-tête sert aux **réglages exportés** (`.ariavault`, magie `ARIAVLT2`), en un seul bloc : `sceller` et
//! `ouvrir`. L'en-tête y porte un nonce de 12 octets au lieu du préfixe de 7, et le contenu suit, étiquette comprise.

use std::io::{self, Read, Write};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

/// La phrase de passe la plus courte permise, en caractères.
pub const PHRASE_MIN: usize = 8;

/// Le premier mot d'une sauvegarde chiffrée.
pub const MAGIE_SAUVEGARDE: &[u8; 8] = b"ARIABAK1";
/// Le premier mot d'un fichier de réglages exporté.
pub const MAGIE_REGLAGES: &[u8; 8] = b"ARIAVLT2";

/// Les paramètres de scrypt qu'on écrit : recommandés pour un usage interactif (~0,3 s, 128 Mo).
const LOG_N: u8 = 17;
const R: u8 = 8;
const P: u8 = 1;

/// La mémoire que scrypt peut demander à un fichier qu'on lit : de quoi relire tout ce qu'on écrit (128 Mo), pas plus.
/// Un fichier piégé ne doit pas faire exploser la mémoire.
const MEMOIRE_MAX: u128 = 256 << 20;

const TAILLE_BASE: usize = 8 + 3 + 16;
const TAILLE_ENTETE: usize = TAILLE_BASE + 7;
/// L'en-tête d'un contenu scellé en un bloc : le nonce complet (12 octets) remplace le préfixe de 7.
const TAILLE_ENTETE_SCELLE: usize = TAILLE_BASE + 12;
const TAILLE_BLOC: usize = 64 << 10;
const TAILLE_ETIQUETTE: usize = 16;

/// Pourquoi un chiffrement ou un déchiffrement a échoué.
#[derive(Debug, thiserror::Error)]
pub enum ErreurChiffre {
    #[error("la phrase de passe doit faire au moins {PHRASE_MIN} caractères")]
    PhraseTropCourte,
    #[error("la phrase de passe est obligatoire")]
    PhraseAbsente,
    #[error("phrase de passe incorrecte (ou fichier modifié)")]
    Phrase,
    #[error("format de fichier inconnu")]
    Format,
    #[error("fichier tronqué")]
    Tronque,
    #[error("fichier altéré ou tronqué")]
    Altere,
    #[error("paramètres de chiffrement invalides dans le fichier")]
    Parametres,
    #[error("fichier trop volumineux")]
    TropVolumineux,
    #[error("le hasard du système n'est pas disponible")]
    Hasard,
    #[error("{0}")]
    Es(String),
}

impl From<io::Error> for ErreurChiffre {
    fn from(erreur: io::Error) -> Self {
        Self::Es(erreur.to_string())
    }
}

type Resultat<T> = Result<T, ErreurChiffre>;

/// Refuse une phrase trop courte.
///
/// # Errors
/// La phrase fait moins de [`PHRASE_MIN`] caractères.
pub fn verifier_la_phrase(phrase: &str) -> Resultat<()> {
    if phrase.chars().count() < PHRASE_MIN {
        Err(ErreurChiffre::PhraseTropCourte)
    } else {
        Ok(())
    }
}

/// Les données commencent-elles par la magie donnée ?
pub fn est_chiffre(debut: &[u8], magie: &[u8; 8]) -> bool {
    debut.starts_with(magie)
}

/// Dérive la clé de l'en-tête. Les paramètres lus sont bornés : un fichier piégé ne doit pas faire exploser la mémoire.
fn cle_de(phrase: &str, entete: &[u8]) -> Resultat<LessSafeKey> {
    let (log_n, r, p) = match entete.get(8..11) {
        Some(&[log_n, r, p]) => (log_n, r, p),
        _ => return Err(ErreurChiffre::Format),
    };
    let memoire = (128u128 * u128::from(r)) << log_n;
    if !(14..=20).contains(&log_n) || !(1..=16).contains(&r) || !(1..=4).contains(&p) || memoire > MEMOIRE_MAX
    {
        return Err(ErreurChiffre::Parametres);
    }
    let sel = entete.get(11..27).ok_or(ErreurChiffre::Format)?;
    let parametres =
        scrypt::Params::new(log_n, u32::from(r), u32::from(p)).map_err(|_| ErreurChiffre::Parametres)?;
    let mut cle = [0u8; 32];
    scrypt::scrypt(phrase.as_bytes(), sel, &parametres, &mut cle).map_err(|_| ErreurChiffre::Parametres)?;
    let brute = UnboundKey::new(&AES_256_GCM, &cle).map_err(|_| ErreurChiffre::Parametres)?;
    Ok(LessSafeKey::new(brute))
}

/// Le nonce d'un bloc : préfixe, compteur, et « dernier ».
fn nonce_du_bloc(prefixe: &[u8], compteur: u32, dernier: bool) -> Resultat<Nonce> {
    let mut nonce = [0u8; 12];
    nonce
        .get_mut(..7)
        .ok_or(ErreurChiffre::Format)?
        .copy_from_slice(prefixe.get(..7).ok_or(ErreurChiffre::Format)?);
    nonce
        .get_mut(7..11)
        .ok_or(ErreurChiffre::Format)?
        .copy_from_slice(&compteur.to_be_bytes());
    if let Some(octet) = nonce.get_mut(11) {
        *octet = u8::from(dernier);
    }
    Ok(Nonce::assume_unique_for_key(nonce))
}

/// Lit jusqu'à `max` octets dans `tampon` (qui peut déjà en contenir), jusqu'à la fin de la source.
fn remplir(src: &mut impl Read, tampon: &mut Vec<u8>, max: usize) -> io::Result<()> {
    let mut morceau = [0u8; 8192];
    while tampon.len() < max {
        let voulu = (max - tampon.len()).min(morceau.len());
        let Some(zone) = morceau.get_mut(..voulu) else {
            break;
        };
        match src.read(zone) {
            Ok(0) => break,
            Ok(n) => tampon.extend_from_slice(zone.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Un en-tête neuf : magie, paramètres, sel et préfixe de nonce tirés au hasard.
///
/// `en_plus` : les octets tirés au hasard après le sel de 16 octets (7 pour un flux, 12 pour un contenu scellé).
fn entete_neuf(magie: &[u8; 8], log_n: u8, en_plus: usize) -> Resultat<Vec<u8>> {
    let mut entete = Vec::with_capacity(TAILLE_BASE + en_plus);
    entete.extend_from_slice(magie);
    entete.extend_from_slice(&[log_n, R, P]);
    let mut alea = vec![0u8; 16 + en_plus];
    SystemRandom::new()
        .fill(&mut alea)
        .map_err(|_| ErreurChiffre::Hasard)?;
    entete.extend_from_slice(&alea);
    Ok(entete)
}

/// Chiffre tout `src` dans `dst`.
///
/// # Errors
/// Phrase trop courte, lecture ou écriture impossible.
pub fn chiffrer(dst: &mut impl Write, src: &mut impl Read, phrase: &str, magie: &[u8; 8]) -> Resultat<()> {
    chiffrer_avec(dst, src, phrase, magie, LOG_N)
}

/// `chiffrer`, avec un coût de scrypt choisi (les essais en prennent un petit ; on n'écrit jamais autre chose que
/// [`LOG_N`] pour de vrai).
fn chiffrer_avec(
    dst: &mut impl Write,
    src: &mut impl Read,
    phrase: &str,
    magie: &[u8; 8],
    log_n: u8,
) -> Resultat<()> {
    verifier_la_phrase(phrase)?;
    let entete = entete_neuf(magie, log_n, 7)?;
    let cle = cle_de(phrase, &entete)?;
    dst.write_all(&entete)?;
    let prefixe = entete.get(TAILLE_BASE..).ok_or(ErreurChiffre::Format)?;
    // On lit un octet de plus que le bloc : savoir s'il y en a encore dit si le bloc est le dernier.
    let mut tampon: Vec<u8> = Vec::with_capacity(TAILLE_BLOC + TAILLE_ETIQUETTE + 1);
    remplir(src, &mut tampon, TAILLE_BLOC + 1)?;
    let mut compteur: u32 = 0;
    loop {
        let dernier = tampon.len() <= TAILLE_BLOC;
        let n = tampon.len().min(TAILLE_BLOC);
        let mut bloc: Vec<u8> = tampon.get(..n).unwrap_or_default().to_vec();
        cle.seal_in_place_append_tag(
            nonce_du_bloc(prefixe, compteur, dernier)?,
            Aad::from(entete.as_slice()),
            &mut bloc,
        )
        .map_err(|_| ErreurChiffre::Parametres)?;
        dst.write_all(&bloc)?;
        if dernier {
            return Ok(());
        }
        tampon.drain(..TAILLE_BLOC);
        remplir(src, &mut tampon, TAILLE_BLOC + 1)?;
        compteur = compteur.checked_add(1).ok_or(ErreurChiffre::TropVolumineux)?;
    }
}

/// Déchiffre tout `src` dans `dst`. En cas d'erreur, ce qui a déjà été écrit dans `dst` ne doit pas être utilisé.
///
/// # Errors
/// Format inconnu, phrase incorrecte, fichier tronqué ou altéré, lecture ou écriture impossible.
pub fn dechiffrer(dst: &mut impl Write, src: &mut impl Read, phrase: &str, magie: &[u8; 8]) -> Resultat<()> {
    let mut entete = Vec::with_capacity(TAILLE_ENTETE);
    remplir(src, &mut entete, TAILLE_ENTETE)?;
    if entete.len() < TAILLE_ENTETE || !est_chiffre(&entete, magie) {
        return Err(ErreurChiffre::Format);
    }
    if phrase.is_empty() {
        return Err(ErreurChiffre::PhraseAbsente);
    }
    let cle = cle_de(phrase, &entete)?;
    let prefixe = entete.get(TAILLE_BASE..).ok_or(ErreurChiffre::Format)?;
    let taille_scellee = TAILLE_BLOC + TAILLE_ETIQUETTE;
    let mut tampon: Vec<u8> = Vec::with_capacity(taille_scellee + 1);
    remplir(src, &mut tampon, taille_scellee + 1)?;
    let mut compteur: u32 = 0;
    loop {
        let dernier = tampon.len() <= taille_scellee;
        let n = tampon.len().min(taille_scellee);
        if n < TAILLE_ETIQUETTE {
            return Err(ErreurChiffre::Tronque);
        }
        let mut bloc: Vec<u8> = tampon.get(..n).unwrap_or_default().to_vec();
        let clair = cle
            .open_in_place(
                nonce_du_bloc(prefixe, compteur, dernier)?,
                Aad::from(entete.as_slice()),
                &mut bloc,
            )
            .map_err(|_| {
                if compteur == 0 {
                    ErreurChiffre::Phrase
                } else {
                    ErreurChiffre::Altere
                }
            })?;
        dst.write_all(clair)?;
        if dernier {
            return Ok(());
        }
        tampon.drain(..taille_scellee);
        remplir(src, &mut tampon, taille_scellee + 1)?;
        compteur = compteur.checked_add(1).ok_or(ErreurChiffre::TropVolumineux)?;
    }
}

/// Chiffre un petit contenu en un seul bloc (un fichier de réglages).
///
/// # Errors
/// Phrase trop courte, ou chiffrement impossible.
pub fn sceller(phrase: &str, magie: &[u8; 8], clair: &[u8]) -> Resultat<Vec<u8>> {
    sceller_avec(phrase, magie, clair, LOG_N)
}

/// `sceller`, avec un coût de scrypt choisi (les essais en prennent un petit).
fn sceller_avec(phrase: &str, magie: &[u8; 8], clair: &[u8], log_n: u8) -> Resultat<Vec<u8>> {
    verifier_la_phrase(phrase)?;
    let entete = entete_neuf(magie, log_n, 12)?;
    let cle = cle_de(phrase, &entete)?;
    let nonce = nonce_scelle(&entete)?;
    let mut contenu = clair.to_vec();
    cle.seal_in_place_append_tag(nonce, Aad::from(entete.as_slice()), &mut contenu)
        .map_err(|_| ErreurChiffre::Parametres)?;
    let mut sortie = entete;
    sortie.extend_from_slice(&contenu);
    Ok(sortie)
}

/// Le nonce d'un contenu scellé : les 12 octets qui suivent le sel dans l'en-tête.
fn nonce_scelle(entete: &[u8]) -> Resultat<Nonce> {
    let octets: [u8; 12] = entete
        .get(TAILLE_BASE..TAILLE_ENTETE_SCELLE)
        .and_then(|n| n.try_into().ok())
        .ok_or(ErreurChiffre::Format)?;
    Ok(Nonce::assume_unique_for_key(octets))
}

/// Déchiffre un contenu produit par [`sceller`].
///
/// # Errors
/// Format inconnu, phrase absente ou incorrecte, contenu altéré.
pub fn ouvrir(phrase: &str, magie: &[u8; 8], donnees: &[u8]) -> Resultat<Vec<u8>> {
    if donnees.len() <= TAILLE_ENTETE_SCELLE || !est_chiffre(donnees, magie) {
        return Err(ErreurChiffre::Format);
    }
    if phrase.is_empty() {
        return Err(ErreurChiffre::PhraseAbsente);
    }
    let (entete, corps) = donnees.split_at(TAILLE_ENTETE_SCELLE);
    let cle = cle_de(phrase, entete)?;
    let mut contenu = corps.to_vec();
    let clair = cle
        .open_in_place(nonce_scelle(entete)?, Aad::from(entete), &mut contenu)
        .map_err(|_| ErreurChiffre::Phrase)?;
    Ok(clair.to_vec())
}

#[cfg(test)]
#[path = "chiffre_tests.rs"]
mod tests;
