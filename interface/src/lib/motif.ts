// Le fond animé d'Aria Vault, « Verrouillage » : des blocs de données chiffrées traversent la zone, puis chacun se
// verrouille en cadenas orange avant de s'éteindre. Les règles du fond (coupé, en pause, vitesse, nombre d'éléments)
// sont celles du socle ; ce motif ne fait que dessiner un bloc à un instant donné, sans rien garder d'une image à la
// suivante : tout vient de son avancée et de ce qui a été tiré au hasard pour lui.
import type { ElementFond, MotifFond } from 'aria-interface';

/** L'orange de la palette Aria : le socle ne donne au motif que le cyan et le bleu. */
const ORANGE = '#ff8a1f';
const NUIT = '#030812';

/** Combien de fois les chiffres d'un bloc changent pendant sa traversée. */
const CHANGEMENTS = 60;

/** De 0 à 1, en douceur, entre `debut` et `fin` ; 0 avant, 1 après. */
export function palier(valeur: number, debut: number, fin: number): number {
  const x = Math.min(1, Math.max(0, (valeur - debut) / (fin - debut)));
  return x * x * (3 - 2 * x);
}

/** Le moment où le bloc commence à se verrouiller, entre la moitié et un peu après : tous ne le font pas ensemble. */
export const seuilDeVerrou = (tire: number): number => 0.5 + tire * 0.12;

/** Les six octets affichés par un bloc, en hexadécimal : ils changent avec l'avancée, puis se figent au verrouillage. */
export function octets(graine: readonly [number, number, number], avance: number, seuil: number): string[] {
  const instant = Math.floor(Math.min(avance, seuil) * CHANGEMENTS);
  return Array.from({ length: 6 }, (_, i) => {
    const base = Math.floor(graine[i % 3 === 0 ? 0 : i % 3 === 1 ? 1 : 2] * 251);
    const n = (base + (instant + 1) * (37 + i * 29)) % 256;
    return n.toString(16).toUpperCase().padStart(2, '0');
  });
}

export const verrouillage: MotifFond = ({ contexte: c, x, y, avance, couleur, ratio: u, hasard }: ElementFond) => {
  const seuil = seuilDeVerrou(hasard.valeurs[0]);
  const ferme = palier(avance, seuil, seuil + 0.1);
  const eteint = 1 - palier(avance, 0.88, 1);
  c.translate(x, y);

  // Le bloc chiffré, qui s'efface quand le cadenas se ferme.
  if (ferme < 1) {
    const largeur = 74 * u;
    const hauteur = 36 * u;
    c.globalAlpha = 0.55 * eteint * (1 - ferme);
    c.strokeStyle = couleur;
    c.lineWidth = 1.2 * u;
    c.strokeRect(-largeur / 2, -hauteur / 2, largeur, hauteur);
    c.fillStyle = couleur;
    c.font = `${11 * u}px 'IBM Plex Mono', Consolas, monospace`;
    c.textAlign = 'center';
    const lus = octets(hasard.valeurs, avance, seuil);
    c.fillText(lus.slice(0, 3).join(' '), 0, -3 * u);
    c.fillText(lus.slice(3).join(' '), 0, 11 * u);
  }
  if (ferme === 0) return;

  // Le cadenas : le corps, puis l'anse qui descend en se fermant.
  const centre = -9 * u - (1 - ferme) * 6 * u;
  c.globalAlpha = 0.9 * eteint * ferme;
  c.shadowColor = ORANGE;
  c.shadowBlur = 14 * u * ferme;
  c.fillStyle = ORANGE;
  c.strokeStyle = ORANGE;
  c.lineWidth = 3.2 * u;
  c.lineCap = 'round';
  c.fillRect(-17 * u, -2 * u, 34 * u, 18 * u);
  c.beginPath();
  c.moveTo(-9 * u, -2 * u);
  c.lineTo(-9 * u, centre);
  c.arc(0, centre, 9 * u, Math.PI, 0);
  c.lineTo(9 * u, -2 * u - (1 - ferme) * 5 * u);
  c.stroke();

  // Le trou de serrure.
  c.shadowBlur = 0;
  c.fillStyle = NUIT;
  c.beginPath();
  c.arc(0, 6 * u, 2.6 * u, 0, Math.PI * 2);
  c.fill();
  c.fillRect(-1.2 * u, 6 * u, 2.4 * u, 6 * u);
};
