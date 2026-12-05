import { describe, expect, it } from 'vitest';
import type { EtatCoffre, Parametres, VueDesSauvegardes } from '../api';
import {
  dateLisible,
  formaterLaTaille,
  ilYa,
  phraseValide,
  raisonDeLaSauvegarde,
  texteDeLaDerniere,
  texteDeLaDerniereDesReglages,
} from './sauvegardes';

const vue = (surcharge: Partial<VueDesSauvegardes> = {}): VueDesSauvegardes => ({
  dossier: 'D:\\Sauvegardes\\Aria-Vault',
  memeDisque: false,
  auto: true,
  derniere: null,
  liste: [],
  garder: 10,
  chiffrees: false,
  erreur: null,
  ...surcharge,
});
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

describe('formaterLaTaille', () => {
  it('écrit la taille comme le Rust, avec la virgule française', () => {
    expect(formaterLaTaille(0)).toBe('0,0 Ko');
    expect(formaterLaTaille(812 * 1024)).toBe('812,0 Ko');
    expect(formaterLaTaille(1024 * 1024)).toBe('1,0 Mo');
    expect(formaterLaTaille(48 * 1024 * 1024 + 300_000)).toBe('48,3 Mo');
    expect(formaterLaTaille(3 * 1024 ** 3)).toBe('3,0 Go');
  });
});

describe('dateLisible', () => {
  it('met une heure locale sans fuseau en jour/mois/année et heure', () => {
    expect(dateLisible('2026-10-12T21:30:00')).toBe('12/10/2026 21:30');
    expect(dateLisible('2027-01-02T03:04:05')).toBe('02/01/2027 03:04');
  });

  it('rend telle quelle une date d’une autre forme', () => {
    expect(dateLisible('hier')).toBe('hier');
    expect(dateLisible('')).toBe('');
  });
});

describe('ilYa', () => {
  it('dit le temps écoulé à l’unité qui convient', () => {
    expect(ilYa(0)).toBe('à l’instant');
    expect(ilYa(59)).toBe('à l’instant');
    expect(ilYa(60)).toBe('il y a 1 min');
    expect(ilYa(59 * 60 + 59)).toBe('il y a 59 min');
    expect(ilYa(3600)).toBe('il y a 1 h');
    expect(ilYa(47 * 3600 + 3599)).toBe('il y a 47 h');
    expect(ilYa(48 * 3600)).toBe('il y a 2 jours');
    expect(ilYa(10 * 86_400)).toBe('il y a 10 jours');
  });

  it('ne dit rien d’absurde d’une date dans le futur ou d’un nombre invalide', () => {
    expect(ilYa(-500)).toBe('à l’instant');
    expect(ilYa(Number.NaN)).toBe('à l’instant');
    expect(ilYa(Number.POSITIVE_INFINITY)).toBe('à l’instant');
  });
});

describe('texteDeLaDerniere', () => {
  const maintenant = Date.parse('2026-10-12T21:30:00Z');

  it('dit pourquoi il n’y a pas de sauvegarde', () => {
    expect(texteDeLaDerniere(null, maintenant)).toBe('Lecture…');
    expect(texteDeLaDerniere(vue({ dossier: '' }), maintenant)).toBe('Dossier à choisir');
    expect(texteDeLaDerniere(vue(), maintenant)).toBe('Aucune sauvegarde');
  });

  it('dit le temps écoulé depuis la dernière', () => {
    expect(texteDeLaDerniere(vue({ derniere: '2026-10-12T18:30:00Z' }), maintenant)).toBe('il y a 3 h');
    expect(texteDeLaDerniere(vue({ derniere: '2026-10-12T20:30:00+00:00' }), maintenant)).toBe('il y a 1 h');
  });

  it('ne plante pas sur une date illisible', () => {
    expect(texteDeLaDerniere(vue({ derniere: 'hier soir' }), maintenant)).toBe('Aucune sauvegarde');
    const liste = [{ nom: 'aria-vault-2026-10-12_030000.zip', date: '2026-10-12T03:00:00', taille: 1, chiffree: false }];
    expect(texteDeLaDerniere(vue({ derniere: 'hier soir', liste }), maintenant)).toBe('Date inconnue');
  });
});

describe('phraseValide', () => {
  it('exige huit caractères, une confirmation identique et la case cochée', () => {
    expect(phraseValide('une phrase', 'une phrase', true)).toBe(true);
    expect(phraseValide('court', 'court', true)).toBe(false);
    expect(phraseValide('une phrase', 'une phrasE', true)).toBe(false);
    expect(phraseValide('une phrase', 'une phrase', false)).toBe(false);
    expect(phraseValide('', '', true)).toBe(false);
  });

  it('compte des caractères, pas des octets', () => {
    expect(phraseValide('éééééééé', 'éééééééé', true)).toBe(true);
    expect(phraseValide('ééééééé', 'ééééééé', true)).toBe(false);
    expect(phraseValide('😀😀😀😀😀😀😀😀', '😀😀😀😀😀😀😀😀', true)).toBe(true);
  });
});

describe('raisonDeLaSauvegarde', () => {
  it('dit pourquoi le bouton est grisé', () => {
    expect(raisonDeLaSauvegarde(null, etat())).toBe('Lecture…');
    expect(raisonDeLaSauvegarde(vue(), null)).toBe('Lecture…');
    expect(raisonDeLaSauvegarde(vue({ dossier: '' }), etat())).toContain('dossier');
    expect(raisonDeLaSauvegarde(vue(), etat({ operation: 'Démarrage du coffre' }))).toBe('Démarrage du coffre…');
    expect(raisonDeLaSauvegarde(vue(), etat({ attente: { quoi: 'reprise' } }))).toContain('ancienne version');
  });

  it('laisse le bouton libre quand tout est prêt', () => {
    expect(raisonDeLaSauvegarde(vue(), etat())).toBeNull();
  });
});

describe('texteDeLaDerniereDesReglages', () => {
  const maintenant = Date.parse('2026-10-12T21:30:00Z');
  const reglages = (surcharge: Partial<Parametres> = {}): Parametres => ({
    domaine: 'vault.exemple.fr',
    fournisseur: 'duckdns',
    email: '',
    inscriptions: false,
    invitations: false,
    ipAuto: true,
    dossierSauvegarde: 'D:\Sauvegardes',
    sauvegardeAuto: true,
    sauvegardesChiffrees: false,
    derniereSauvegarde: null,
    empecherVeille: false,
    certificatDeTest: false,
    push: null,
    smtp: null,
    ...surcharge,
  });

  it('dit ce que l’accueil montre dans sa tuile', () => {
    expect(texteDeLaDerniereDesReglages(null, maintenant)).toBe('Lecture…');
    expect(texteDeLaDerniereDesReglages(reglages({ dossierSauvegarde: '' }), maintenant)).toBe('Dossier à choisir');
    expect(texteDeLaDerniereDesReglages(reglages(), maintenant)).toBe('Aucune sauvegarde');
    expect(texteDeLaDerniereDesReglages(reglages({ derniereSauvegarde: '2026-10-12T18:30:00Z' }), maintenant)).toBe('il y a 3 h');
  });
});
