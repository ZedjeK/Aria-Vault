// Ce que la page HTTPS et l'accueil disent de l'adresse IP : à jour ou pas, depuis quand, quoi faire. Que de la
// présentation, sans Tauri ni composant : c'est ce qui se teste (ip.test.ts).
import type { VueDeLIp } from '../api';
import { ilYa } from './sauvegardes';

export type TonDeLIp = 'actif' | 'attention' | 'repos';

/** Le domaine pointe-t-il vers ce PC ? */
export function ipAJour(vue: VueDeLIp | null): boolean {
  return vue !== null && vue.publiee !== null && vue.locale !== null && vue.publiee === vue.locale.ip;
}

/** L'adresse de ce PC, ou pourquoi on n'en a pas. */
export function adresseDeCePc(vue: VueDeLIp | null): string {
  if (vue === null) return 'Lecture…';
  return vue.locale?.ip ?? 'Aucune carte réseau';
}

/** Où en est la publication, en une phrase, avec son ton. */
export function etatDeLaPublication(vue: VueDeLIp | null, maintenantMs: number): { texte: string; ton: TonDeLIp } {
  if (vue === null) return { texte: 'Lecture…', ton: 'repos' };
  if (vue.domaine === '') return { texte: 'Règle d’abord ton domaine.', ton: 'repos' };
  if (!vue.configure) return { texte: 'Enregistre aussi les identifiants de ton fournisseur DNS.', ton: 'repos' };
  if (vue.erreur !== null) return { texte: vue.erreur, ton: 'attention' };
  if (vue.publiee === null) {
    return {
      texte: vue.verifie === null ? 'Pas encore vérifiée.' : `Aucune adresse n’est publiée pour ${vue.domaine}.`,
      ton: vue.verifie === null ? 'repos' : 'attention',
    };
  }
  const quand = vue.verifie === null ? '' : ` · vérifiée ${ilYa((maintenantMs - Date.parse(vue.verifie)) / 1000)}`;
  if (ipAJour(vue)) return { texte: `${vue.domaine} pointe vers ce PC${quand}`, ton: 'actif' };
  return { texte: `${vue.domaine} pointe vers ${vue.publiee}, pas vers ce PC${quand}`, ton: 'attention' };
}

/** Un conseil quand la publication est coupée et que le domaine ne pointe pas vers ce PC ; rien sinon. */
export function conseilDeLIp(vue: VueDeLIp | null): string | null {
  if (vue === null || vue.actif || vue.publiee === null || ipAJour(vue)) return null;
  return 'Ton domaine ne pointe pas vers ce PC : active la publication automatique, ou corrige l’adresse chez ton fournisseur.';
}

/** Pourquoi on ne peut pas vérifier maintenant, ou rien si on le peut. */
export function raisonDeLaVerification(vue: VueDeLIp | null): string | null {
  if (vue === null) return 'Lecture…';
  if (!vue.configure) return 'Règle d’abord ton domaine et les identifiants de ton fournisseur DNS.';
  return null;
}
