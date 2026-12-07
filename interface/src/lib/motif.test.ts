import { describe, expect, it } from 'vitest';
import { octets, palier, seuilDeVerrou, verrouillage } from './motif';

/** Un faux canvas qui note ce qu'on lui demande de dessiner. */
function toile(): { contexte: CanvasRenderingContext2D; appels: string[] } {
  const appels: string[] = [];
  const faux = new Proxy({} as Record<string, unknown>, {
    get: (valeurs, nom: string) =>
      nom in valeurs ? valeurs[nom] : (..._arguments: unknown[]) => void appels.push(nom),
    set: (valeurs, nom: string, valeur: unknown) => {
      valeurs[nom] = valeur;
      return true;
    },
  });
  return { contexte: faux as unknown as CanvasRenderingContext2D, appels };
}

const dessiner = (avance: number): string[] => {
  const { contexte, appels } = toile();
  verrouillage({
    contexte,
    x: 100,
    y: 50,
    taille: 2,
    avance,
    couleur: '#7df9ff',
    ratio: 1,
    largeur: 800,
    hauteur: 600,
    hasard: { ligne: 0.5, retard: 0, angle: 0, sens: 1, valeurs: [0.5, 0.2, 0.8] },
  });
  return appels;
};

describe('le motif Verrouillage', () => {
  it('va de 0 à 1 entre les deux bornes d’un palier', () => {
    expect(palier(0.2, 0.5, 0.6)).toBe(0);
    expect(palier(0.55, 0.5, 0.6)).toBeCloseTo(0.5);
    expect(palier(0.9, 0.5, 0.6)).toBe(1);
  });

  it('verrouille entre la moitié et un peu après', () => {
    expect(seuilDeVerrou(0)).toBeCloseTo(0.5);
    expect(seuilDeVerrou(0.999)).toBeLessThan(0.63);
  });

  it('montre des chiffres qui changent, puis se figent au verrouillage', () => {
    const graine = [0.1, 0.4, 0.7] as const;
    expect(octets(graine, 0.1, 0.55)).toHaveLength(6);
    expect(octets(graine, 0.1, 0.55).every((o) => /^[0-9A-F]{2}$/.test(o))).toBe(true);
    expect(octets(graine, 0.1, 0.55)).not.toEqual(octets(graine, 0.3, 0.55));
    expect(octets(graine, 0.7, 0.55)).toEqual(octets(graine, 0.9, 0.55));
  });

  it('dessine un bloc chiffré au départ, sans cadenas', () => {
    const appels = dessiner(0.1);
    expect(appels).toContain('strokeRect');
    expect(appels).toContain('fillText');
    expect(appels).not.toContain('arc');
  });

  it('dessine le cadenas seul une fois verrouillé', () => {
    const appels = dessiner(0.8);
    expect(appels).toContain('arc');
    expect(appels).not.toContain('fillText');
  });
});
