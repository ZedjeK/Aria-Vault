// Ce que la page Services dit : les régions du push, et si des réglages attendent d'être appliqués. Que de la
// présentation, sans Tauri ni composant : c'est ce qui se teste (services.test.ts).
import type { EtatCoffre } from '../api';

/** Les régions du relais de notifications de Bitwarden, l'Union européenne d'abord. */
export const REGIONS_DU_PUSH = [
  { id: 'eu', nom: 'Union européenne' },
  { id: 'us', nom: 'États-Unis' },
] as const;

export const nomDeLaRegion = (id: string): string => REGIONS_DU_PUSH.find((r) => r.id === id)?.nom ?? id;

/** Le numéro du processus Vaultwarden qui tourne, ou rien s'il ne tourne pas. */
export const processusDuMoteur = (etat: EtatCoffre | null): number | null =>
  etat?.moteur.etat === 'actif' ? etat.moteur.pid : null;

/**
 * Des réglages attendent-ils d'être appliqués ? Vaultwarden les lit à son démarrage : ils attendent si Vaultwarden
 * tourne toujours sous le numéro de processus qu'il avait quand ils ont été changés. Un autre numéro, c'est un autre
 * démarrage : il les a lus. Changés pendant qu'il ne tournait pas, il n'y a rien à appliquer (`null`).
 */
export const reglagesAAppliquer = (etat: EtatCoffre | null, processusAuChangement: number | null): boolean =>
  processusAuChangement !== null && processusDuMoteur(etat) === processusAuChangement;

/** Pourquoi le bouton « Appliquer » est grisé, ou rien s'il ne l'est pas. */
export function raisonDeLApplication(etat: EtatCoffre | null, aAppliquer: boolean): string | null {
  if (etat === null) return 'Lecture de l’état du coffre…';
  if (etat.operation !== null) return `${etat.operation}…`;
  if (processusDuMoteur(etat) === null) {
    return 'Le coffre est arrêté : tes réglages serviront à son prochain démarrage.';
  }
  if (!aAppliquer) return 'Aucun changement à appliquer.';
  return null;
}

// ---------------------------------------------------------------------------------------------------------------
// Les e-mails
// ---------------------------------------------------------------------------------------------------------------
export const SERVEUR_GMAIL = 'smtp.gmail.com';

/** Les sécurités du serveur d'e-mails, avec le port que chacune prend d'habitude. */
export const SECURITES_SMTP = [
  { id: 'starttls', nom: 'STARTTLS', port: 587 },
  { id: 'force_tls', nom: 'TLS', port: 465 },
  { id: 'off', nom: 'Aucune', port: 25 },
] as const;

export const nomDeLaSecurite = (id: string): string => SECURITES_SMTP.find((s) => s.id === id)?.nom ?? id;

/** Le port que l'utilisateur voit quand il n'en a pas choisi : celui de la sécurité. */
export const portParDefaut = (securite: string): number => SECURITES_SMTP.find((s) => s.id === securite)?.port ?? 587;

/**
 * Le port du formulaire quand l'utilisateur change de sécurité : il suit la sécurité tant qu'il est celui d'une
 * sécurité (ou vide), et reste tel quel s'il l'a choisi lui-même.
 */
export function portApresChangementDeSecurite(portActuel: number, nouvelle: string): number {
  const estUnPortHabituel = portActuel === 0 || SECURITES_SMTP.some((s) => s.port === portActuel);
  return estUnPortHabituel ? portParDefaut(nouvelle) : portActuel;
}

/** Le port tapé dans le champ, en nombre ; 0 quand il est vide ou n'en est pas un (le Rust prend alors celui de la sécurité). */
export function portSaisi(texte: string): number {
  const n = Number(texte.trim());
  return Number.isInteger(n) && n > 0 ? n : 0;
}

/** Le serveur tel qu'il s'affiche : `smtp.gmail.com:587 · STARTTLS`. */
export const serveurAffiche = (smtp: { hote: string; port: number; securite: string }): string =>
  `${smtp.hote}:${smtp.port} · ${nomDeLaSecurite(smtp.securite)}`;
