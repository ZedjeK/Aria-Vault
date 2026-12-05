import { describe, expect, it } from 'vitest';
import type { EtatCoffre } from '../api';
import {
  nomDeLaRegion,
  nomDeLaSecurite,
  portApresChangementDeSecurite,
  portParDefaut,
  portSaisi,
  processusDuMoteur,
  raisonDeLApplication,
  reglagesAAppliquer,
  serveurAffiche,
} from './services';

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

describe('les e-mails', () => {
  it('nomme les sécurités et leur port', () => {
    expect(nomDeLaSecurite('starttls')).toBe('STARTTLS');
    expect(nomDeLaSecurite('force_tls')).toBe('TLS');
    expect(nomDeLaSecurite('off')).toBe('Aucune');
    expect(nomDeLaSecurite('autre')).toBe('autre');
    expect(portParDefaut('starttls')).toBe(587);
    expect(portParDefaut('force_tls')).toBe(465);
    expect(portParDefaut('off')).toBe(25);
    expect(portParDefaut('inconnue')).toBe(587);
  });

  it('suit la sécurité pour le port tant que le port est un port habituel', () => {
    expect(portApresChangementDeSecurite(587, 'force_tls')).toBe(465);
    expect(portApresChangementDeSecurite(465, 'off')).toBe(25);
    expect(portApresChangementDeSecurite(0, 'force_tls')).toBe(465);
  });

  it('laisse le port que l’utilisateur a choisi lui-même', () => {
    expect(portApresChangementDeSecurite(2525, 'force_tls')).toBe(2525);
    expect(portApresChangementDeSecurite(8587, 'off')).toBe(8587);
  });

  it('lit le port tapé : un nombre entier positif, sinon 0', () => {
    expect(portSaisi('2525')).toBe(2525);
    expect(portSaisi(' 587 ')).toBe(587);
    for (const mauvais of ['', '  ', 'abc', '-1', '0', '12.5', '1e3x']) expect(portSaisi(mauvais)).toBe(0);
  });

  it('affiche le serveur avec son port et sa sécurité', () => {
    expect(serveurAffiche({ hote: 'smtp.gmail.com', port: 587, securite: 'starttls' })).toBe('smtp.gmail.com:587 · STARTTLS');
  });
});
