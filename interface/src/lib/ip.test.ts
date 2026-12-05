import { describe, expect, it } from 'vitest';
import type { VueDeLIp } from '../api';
import { BOXES, NOTES_DES_BOXES, boxDeId } from './boxes';
import { adresseDeCePc, conseilDeLIp, etatDeLaPublication, ipAJour, raisonDeLaVerification } from './ip';

const maintenant = Date.parse('2026-12-05T21:30:00Z');

const vue = (surcharge: Partial<VueDeLIp> = {}): VueDeLIp => ({
  actif: true,
  locale: { ip: '192.168.1.77', interface: 'Ethernet', mac: '3C-52-82-AA-BB-CC' },
  publiee: '192.168.1.77',
  verifie: '2026-12-05T21:00:00Z',
  modifie: null,
  erreur: null,
  avertissement: null,
  configure: true,
  domaine: 'vault.exemple.fr',
  ...surcharge,
});

describe('ipAJour', () => {
  it('compare l’adresse publiée à celle de ce PC', () => {
    expect(ipAJour(vue())).toBe(true);
    expect(ipAJour(vue({ publiee: '192.168.1.20' }))).toBe(false);
    expect(ipAJour(vue({ publiee: null }))).toBe(false);
    expect(ipAJour(vue({ locale: null }))).toBe(false);
    expect(ipAJour(null)).toBe(false);
  });
});

describe('adresseDeCePc', () => {
  it('donne l’adresse, ou dit pourquoi il n’y en a pas', () => {
    expect(adresseDeCePc(vue())).toBe('192.168.1.77');
    expect(adresseDeCePc(vue({ locale: null }))).toBe('Aucune carte réseau');
    expect(adresseDeCePc(null)).toBe('Lecture…');
  });
});

describe('etatDeLaPublication', () => {
  it('dit que le domaine pointe vers ce PC, et depuis quand c’est vérifié', () => {
    expect(etatDeLaPublication(vue(), maintenant)).toEqual({
      texte: 'vault.exemple.fr pointe vers ce PC · vérifiée il y a 30 min',
      ton: 'actif',
    });
  });

  it('dit vers où le domaine pointe quand ce n’est pas ce PC', () => {
    expect(etatDeLaPublication(vue({ publiee: '192.168.1.20' }), maintenant)).toEqual({
      texte: 'vault.exemple.fr pointe vers 192.168.1.20, pas vers ce PC · vérifiée il y a 30 min',
      ton: 'attention',
    });
  });

  it('dit ce qui manque avant de pouvoir publier', () => {
    expect(etatDeLaPublication(null, maintenant).texte).toBe('Lecture…');
    expect(etatDeLaPublication(vue({ domaine: '', configure: false }), maintenant).texte).toContain('domaine');
    expect(etatDeLaPublication(vue({ configure: false }), maintenant).texte).toContain('identifiants');
  });

  it('montre l’erreur telle quelle, en attention', () => {
    expect(etatDeLaPublication(vue({ erreur: 'lecture de l’adresse publiée : délai dépassé' }), maintenant)).toEqual({
      texte: 'lecture de l’adresse publiée : délai dépassé',
      ton: 'attention',
    });
  });

  it('distingue « pas encore vérifiée » de « aucune adresse publiée »', () => {
    expect(etatDeLaPublication(vue({ publiee: null, verifie: null }), maintenant)).toEqual({
      texte: 'Pas encore vérifiée.',
      ton: 'repos',
    });
    expect(etatDeLaPublication(vue({ publiee: null }), maintenant)).toEqual({
      texte: 'Aucune adresse n’est publiée pour vault.exemple.fr.',
      ton: 'attention',
    });
  });

  it('ne plante pas sans date de vérification', () => {
    expect(etatDeLaPublication(vue({ verifie: null }), maintenant).texte).toBe('vault.exemple.fr pointe vers ce PC');
  });
});

describe('conseilDeLIp', () => {
  it('conseille d’activer la publication quand elle est coupée et que le domaine pointe ailleurs', () => {
    expect(conseilDeLIp(vue({ actif: false, publiee: '192.168.1.20' }))).toContain('active la publication automatique');
  });

  it('ne dit rien quand tout va bien, quand elle est active, ou quand il n’y a rien de publié', () => {
    expect(conseilDeLIp(vue({ actif: false }))).toBeNull();
    expect(conseilDeLIp(vue({ publiee: '192.168.1.20' }))).toBeNull();
    expect(conseilDeLIp(vue({ actif: false, publiee: null }))).toBeNull();
    expect(conseilDeLIp(null)).toBeNull();
  });
});

describe('raisonDeLaVerification', () => {
  it('grise la vérification tant que rien n’est réglé', () => {
    expect(raisonDeLaVerification(null)).toBe('Lecture…');
    expect(raisonDeLaVerification(vue({ configure: false }))).toContain('domaine');
    expect(raisonDeLaVerification(vue())).toBeNull();
  });
});

describe('les box', () => {
  it('sont cinq, chacune avec ses étapes, la dernière sans adresse connue', () => {
    expect(BOXES.map((b) => b.id)).toEqual(['freebox', 'livebox', 'bbox', 'sfr', 'autre']);
    for (const box of BOXES) {
      expect(box.etapes.length).toBeGreaterThanOrEqual(3);
      expect(box.nom).not.toBe('');
    }
    expect(boxDeId('autre')?.lien).toBeUndefined();
    expect(boxDeId('freebox')?.lien).toBe('http://mafreebox.freebox.fr');
    expect(boxDeId('inconnue')).toBeUndefined();
  });

  it('renvoient toutes à l’encadré « Ce PC » pour l’adresse et la MAC', () => {
    for (const box of BOXES) expect(box.etapes.join(' ')).toContain('Ce PC');
  });

  it('ont deux notes communes', () => {
    expect(NOTES_DES_BOXES).toHaveLength(2);
    expect(NOTES_DES_BOXES[0]).toContain('adresse matérielle aléatoire');
    expect(NOTES_DES_BOXES[1]).toContain('toutes les 10 minutes');
  });
});
