import { describe, expect, it } from 'vitest';
import type { EtatCoffre } from '../api';
import { nomDeLaRegion, processusDuMoteur, raisonDeLApplication, reglagesAAppliquer } from './services';

const etat = (surcharge: Partial<EtatCoffre> = {}): EtatCoffre => ({
  attente: null,
  moteur: { etat: 'arrete' },
  relais: { etat: 'arrete' },
  certificat: null,
  prochaineTentative: null,
  certificatMessage: null,
  operation: null,
  ...surcharge,
});
const enMarche = (pid: number): EtatCoffre => etat({ moteur: { etat: 'actif', pid, port: 8000 } });

describe('processusDuMoteur', () => {
  it('donne le numéro de processus quand Vaultwarden tourne, rien sinon', () => {
    expect(processusDuMoteur(enMarche(4242))).toBe(4242);
    expect(processusDuMoteur(etat())).toBeNull();
    expect(processusDuMoteur(etat({ moteur: { etat: 'enEchec', message: 'port pris' } }))).toBeNull();
    expect(processusDuMoteur(null)).toBeNull();
  });
});

describe('reglagesAAppliquer', () => {
  it('attend tant que le même Vaultwarden tourne', () => {
    expect(reglagesAAppliquer(enMarche(7), 7)).toBe(true);
  });

  it('tombe quand Vaultwarden a redémarré : il a lu les réglages', () => {
    expect(reglagesAAppliquer(enMarche(8), 7)).toBe(false);
  });

  it('tombe quand Vaultwarden est arrêté', () => {
    expect(reglagesAAppliquer(etat(), 7)).toBe(false);
  });

  it('n’attend jamais quand les réglages ont changé sans Vaultwarden', () => {
    expect(reglagesAAppliquer(enMarche(7), null)).toBe(false);
    expect(reglagesAAppliquer(etat(), null)).toBe(false);
  });
});

describe('raisonDeLApplication', () => {
  it('dit pourquoi le bouton est grisé', () => {
    expect(raisonDeLApplication(null, false)).toContain('Lecture');
    expect(raisonDeLApplication(etat({ operation: 'Démarrage du coffre' }), true)).toBe('Démarrage du coffre…');
    expect(raisonDeLApplication(etat(), true)).toContain('prochain démarrage');
    expect(raisonDeLApplication(enMarche(7), false)).toBe('Aucun changement à appliquer.');
  });

  it('laisse le bouton libre quand Vaultwarden tourne avec des changements en attente', () => {
    expect(raisonDeLApplication(enMarche(7), true)).toBeNull();
  });
});

describe('nomDeLaRegion', () => {
  it('nomme les deux régions et rend telle quelle une région inconnue', () => {
    expect(nomDeLaRegion('eu')).toBe('Union européenne');
    expect(nomDeLaRegion('us')).toBe('États-Unis');
    expect(nomDeLaRegion('asie')).toBe('asie');
  });
});
