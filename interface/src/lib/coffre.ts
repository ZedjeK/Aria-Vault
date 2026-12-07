// Ce que l'interface dit de l'état du coffre : tons des pastilles, nœuds du schéma, phrase sous le schéma, action
// principale. Que de la présentation, sans Tauri ni composant : c'est ce qui se teste (coffre.test.ts).
import type { Pastille } from 'aria-interface';
import type { Attente, EtatCoffre, ErreursDeSaisie } from '../api';

export type Ton = Pastille['ton'];

const SECONDES_PAR_JOUR = 86_400;
/** Le coffre renouvelle son certificat à 30 jours de la fin (appli\src\coffre). */
export const JOURS_AVANT_RENOUVELLEMENT = 30;

/** Les jours entiers entre `maintenant` et `fin` (secondes depuis 1970) ; négatif si la fin est passée. */
export function joursRestants(fin: number, maintenant: number): number {
  return Math.floor((fin - maintenant) / SECONDES_PAR_JOUR);
}

export const moteurEnMarche = (etat: EtatCoffre | null): boolean => etat?.moteur.etat === 'actif';
export const relaisEnMarche = (etat: EtatCoffre | null): boolean => etat?.relais.etat === 'actif';

/** Le certificat, en un texte, un ton et les jours qui lui restent ; rien de supposé quand il n'y en a pas. */
export function etatDuCertificat(
  etat: EtatCoffre | null,
  maintenant: number,
): { texte: string; ton: Ton; jours: number | null } {
  if (etat === null) return { texte: 'à lire', ton: 'repos', jours: null };
  if (etat.certificat === null) return { texte: 'aucun', ton: 'attention', jours: null };
  const jours = joursRestants(etat.certificat.fin, maintenant);
  if (jours < 0) return { texte: 'expiré', ton: 'attention', jours };
  if (jours <= JOURS_AVANT_RENOUVELLEMENT) return { texte: `${jours} j, à renouveler`, ton: 'attention', jours };
  return { texte: `${jours} jours`, ton: 'actif', jours };
}

/** Les pastilles d'état en haut à droite : Vaultwarden, le relais HTTPS, le certificat. */
export function pastillesDuCoffre(etat: EtatCoffre | null, maintenant: number): Pastille[] {
  let vaultwarden: Pick<Pastille, 'detail' | 'ton'> = { detail: 'à lire', ton: 'repos' };
  let relais: Pick<Pastille, 'detail' | 'ton'> = { detail: 'à lire', ton: 'repos' };
  if (etat !== null) {
    const m = etat.moteur;
    vaultwarden =
      m.etat === 'actif'
        ? { detail: `port ${m.port}`, ton: 'actif' }
        : m.etat === 'enEchec'
          ? { detail: 'en échec', ton: 'attention' }
          : { detail: 'arrêté', ton: 'repos' };
    const r = etat.relais;
    relais =
      r.etat === 'actif'
        ? { detail: ':443', ton: 'actif' }
        : r.etat === 'sansCertificat'
          ? { detail: 'sans certificat', ton: 'attention' }
          : r.etat === 'enEchec'
            ? { detail: 'en échec', ton: 'attention' }
            : { detail: 'arrêté', ton: 'repos' };
  }
  // Un relais qui sert montre les jours qui restent au certificat : c'est ce qu'il y a à surveiller alors.
  if (etat?.relais.etat === 'actif') {
    const certificat = etatDuCertificat(etat, maintenant);
    relais = { detail: certificat.texte, ton: certificat.ton };
  }
  // Deux pastilles seulement : avec celle des mises à jour du socle, elles tiennent à la taille minimale (900 × 600)
  // sans passer sous les boutons de la fenêtre.
  return [
    { nom: 'Coffre', ...vaultwarden },
    { nom: 'HTTPS', ...relais },
  ];
}

/** Une étape du trajet d'une requête, de l'appli Bitwarden jusqu'au coffre. */
export interface Noeud {
  id: 'appli' | 'relais' | 'vaultwarden' | 'coffre';
  titre: string;
  sous: string;
  ton: Ton;
}

/** Le schéma de l'accueil : quatre étapes, chacune avec ce qu'on en sait. */
export function noeudsDuFlux(etat: EtatCoffre | null, maintenant: number): Noeud[] {
  const moteur = moteurEnMarche(etat);
  const relais = relaisEnMarche(etat);
  const pastilles = pastillesDuCoffre(etat, maintenant);
  const jours = etatDuCertificat(etat, maintenant).jours;
  const sousRelais = relais
    ? `:443 · certificat ${jours === null ? '?' : `${jours} j`}`
    : etat?.relais.etat === 'sansCertificat'
      ? 'pas de certificat'
      : 'arrêté';
  return [
    { id: 'appli', titre: 'Appli Bitwarden', sous: 'téléphone, navigateur, PC', ton: relais ? 'actif' : 'repos' },
    { id: 'relais', titre: 'Relais HTTPS', sous: sousRelais, ton: pastilles[1]?.ton ?? 'repos' },
    {
      id: 'vaultwarden',
      titre: 'Vaultwarden',
      sous: etat?.moteur.etat === 'actif' ? `127.0.0.1:${etat.moteur.port}` : 'arrêté',
      ton: pastilles[0]?.ton ?? 'repos',
    },
    { id: 'coffre', titre: 'Coffre', sous: 'chiffré par ton mot de passe maître', ton: moteur ? 'actif' : 'repos' },
  ];
}

/** Les trois liens entre les quatre étapes : vrai quand une requête peut les traverser. */
export function liensActifs(etat: EtatCoffre | null): [boolean, boolean, boolean] {
  const passe = relaisEnMarche(etat) && moteurEnMarche(etat);
  return [passe, passe, moteurEnMarche(etat)];
}

/** Ce qui attend l'utilisateur, en une phrase. */
export function phraseDeLAttente(attente: Attente): string {
  return attente.quoi === 'ancienneVersion'
    ? `Une ancienne version d'Aria Vault (${attente.version}) tourne encore : elle doit être fermée avant le démarrage.`
    : 'Les données de ta 0.8.x attendent d’être reprises avant le démarrage.';
}

/** La phrase sous le schéma : ce que fait le coffre en ce moment, sans rien supposer. */
export function resumeDeLEtat(etat: EtatCoffre | null): string {
  if (etat === null) return "Lecture de l'état du coffre…";
  if (etat.operation !== null) return `${etat.operation}…`;
  if (etat.attente !== null) return phraseDeLAttente(etat.attente);
  const m = etat.moteur;
  if (m.etat === 'enEchec') return `Vaultwarden ne tourne pas : ${m.message}`;
  if (m.etat === 'arrete') return 'Le coffre est arrêté : le trajet est coupé.';
  switch (etat.relais.etat) {
    case 'actif':
      return 'Le coffre sert en HTTPS sur le port 443.';
    case 'sansCertificat':
      return `Le coffre tourne en local sur 127.0.0.1:${m.port} ; il lui faut un certificat pour servir en HTTPS.`;
    case 'enEchec':
      return `Vaultwarden tourne, mais le relais HTTPS ne démarre pas : ${etat.relais.message}`;
    case 'arrete':
      return 'Vaultwarden tourne en local ; le relais HTTPS est arrêté.';
  }
}

/** Le bouton orange de l'accueil : démarrer ou arrêter, ou pourquoi il est grisé. */
export interface ActionPrincipale {
  libelle: string;
  action: 'demarrer' | 'arreter';
  desactive: boolean;
  /** Pourquoi le bouton est grisé, quand il l'est. */
  raison: string | null;
}

export function actionPrincipale(etat: EtatCoffre | null, domaine: string): ActionPrincipale {
  if (etat === null) return { libelle: 'Démarrer le coffre', action: 'demarrer', desactive: true, raison: null };
  if (etat.operation !== null) {
    return { libelle: 'Opération en cours', action: 'demarrer', desactive: true, raison: null };
  }
  if (moteurEnMarche(etat)) return { libelle: 'Arrêter le coffre', action: 'arreter', desactive: false, raison: null };
  if (domaine.trim() === '') {
    return {
      libelle: 'Démarrer le coffre',
      action: 'demarrer',
      desactive: true,
      raison: "Règle d'abord ton domaine, dans la page HTTPS.",
    };
  }
  if (etat.attente !== null) {
    return {
      libelle: 'Démarrer le coffre',
      action: 'demarrer',
      desactive: true,
      raison: "Termine d'abord l'étape demandée ci-dessus.",
    };
  }
  return { libelle: 'Démarrer le coffre', action: 'demarrer', desactive: false, raison: null };
}

/**
 * Une erreur de saisie renvoyée par une commande de réglages : un objet dont toutes les valeurs sont du texte. Une
 * erreur ordinaire (texte, `Error`) n'en est pas une : `null`.
 */
export function erreursDeSaisie(erreur: unknown): ErreursDeSaisie | null {
  if (typeof erreur !== 'object' || erreur === null || erreur instanceof Error || Array.isArray(erreur)) return null;
  const entrees = Object.entries(erreur);
  if (entrees.length === 0 || !entrees.every(([, v]) => typeof v === 'string')) return null;
  return Object.fromEntries(entrees) as ErreursDeSaisie;
}

/** Une date en français (`5 décembre 2026`), à partir de secondes depuis 1970. */
export function dateDuCertificat(secondes: number): string {
  return new Date(secondes * 1000).toLocaleDateString('fr-FR', {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  });
}
