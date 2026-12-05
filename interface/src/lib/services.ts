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
