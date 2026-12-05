// Ce que la page Sauvegardes et l'accueil disent : tailles, dates, « il y a », pourquoi un bouton est grisé. Que de la
// présentation, sans Tauri ni composant : c'est ce qui se teste (sauvegardes.test.ts).
import type { EtatCoffre, Parametres, VueDesSauvegardes } from '../api';

/** La phrase de passe la plus courte permise, en caractères (comme le Rust). */
export const PHRASE_MIN = 8;

/** `48,3 Mo`, `812,0 Ko` : comme le journal du Rust. */
export function formaterLaTaille(octets: number): string {
  const KO = 1024;
  const MO = KO * 1024;
  const GO = MO * 1024;
  const [valeur, unite] = octets >= GO ? [octets / GO, 'Go'] : octets >= MO ? [octets / MO, 'Mo'] : [octets / KO, 'Ko'];
  return `${(valeur ?? 0).toFixed(1).replace('.', ',')} ${unite ?? 'Ko'}`;
}

/** `12/10/2026 21:30` d'une heure locale sans fuseau (`2026-10-12T21:30:00`) ; le texte tel quel s'il n'a pas cette forme. */
export function dateLisible(iso: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(iso);
  return m ? `${m[3]}/${m[2]}/${m[1]} ${m[4]}:${m[5]}` : iso;
}

/** « il y a 3 h » pour `secondes` écoulées ; « à l'instant » pour moins d'une minute ou une date dans le futur. */
export function ilYa(secondes: number): string {
  if (!Number.isFinite(secondes) || secondes < 60) return 'à l’instant';
  const minutes = Math.floor(secondes / 60);
  if (minutes < 60) return `il y a ${minutes} min`;
  const heures = Math.floor(minutes / 60);
  if (heures < 48) return `il y a ${heures} h`;
  return `il y a ${Math.floor(heures / 24)} jours`;
}

/** La dernière sauvegarde, en une phrase : `il y a 3 h`, ou pourquoi il n'y en a pas. */
function resumeDeLaDerniere(dossier: string, derniere: string | null, enAvaitDes: boolean, maintenantMs: number): string {
  if (dossier === '') return 'Dossier à choisir';
  const dateMs = derniere === null ? Number.NaN : Date.parse(derniere);
  if (Number.isNaN(dateMs)) return enAvaitDes ? 'Date inconnue' : 'Aucune sauvegarde';
  return ilYa((maintenantMs - dateMs) / 1000);
}

/** Pour la page Sauvegardes, qui a la liste. */
export function texteDeLaDerniere(vue: VueDesSauvegardes | null, maintenantMs: number): string {
  if (vue === null) return 'Lecture…';
  return resumeDeLaDerniere(vue.dossier, vue.derniere, vue.liste.length > 0, maintenantMs);
}

/** Pour l'accueil, qui n'a que les réglages. */
export function texteDeLaDerniereDesReglages(parametres: Parametres | null, maintenantMs: number): string {
  if (parametres === null) return 'Lecture…';
  return resumeDeLaDerniere(parametres.dossierSauvegarde, parametres.derniereSauvegarde, false, maintenantMs);
}

/** Une phrase de passe à enregistrer : assez longue, confirmée, et notée par l'utilisateur. */
export function phraseValide(phrase: string, confirmation: string, notee: boolean): boolean {
  return [...phrase].length >= PHRASE_MIN && phrase === confirmation && notee;
}

/** Pourquoi on ne peut pas sauvegarder maintenant, ou rien si on le peut. */
export function raisonDeLaSauvegarde(vue: VueDesSauvegardes | null, etat: EtatCoffre | null): string | null {
  if (vue === null || etat === null) return 'Lecture…';
  if (vue.dossier === '') return 'Choisis d’abord le dossier des sauvegardes.';
  if (etat.operation !== null) return `${etat.operation}…`;
  if (etat.attente !== null) {
    return 'Une ancienne version d’Aria Vault tient le coffre, ou ses données attendent d’être reprises : termine d’abord sur l’accueil.';
  }
  return null;
}
