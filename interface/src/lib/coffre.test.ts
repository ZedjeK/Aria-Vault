import { describe, expect, it } from 'vitest';
import type { EtatCoffre } from '../api';
import {
  JOURS_AVANT_RENOUVELLEMENT,
  actionPrincipale,
  dateDuCertificat,
  erreursDeSaisie,
  etatDuCertificat,
  joursRestants,
  liensActifs,
  noeudsDuFlux,
  pastillesDuCoffre,
  phraseDeLAttente,
  resumeDeLEtat,
} from './coffre';

const JOUR = 86_400;
const MAINTENANT = 1_800_000_000;

/** Un état au repos, dont chaque test change ce qui l'intéresse. */
function etat(modifs: Partial<EtatCoffre> = {}): EtatCoffre {
  return {
    attente: null,
    moteur: { etat: 'arrete' },
    relais: { etat: 'arrete' },
    certificat: null,
    prochaineTentative: null,
    certificatMessage: null,
    operation: null,
    ...modifs,
  };
}

const certificat = (jours: number) => ({
  domaine: 'vault.exemple.fr',
  debut: MAINTENANT - JOUR,
  fin: MAINTENANT + jours * JOUR,
});

/** Un coffre qui sert : Vaultwarden et le relais tournent, avec un certificat de `jours` jours. */
const enMarche = (jours = 60) =>
  etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'actif' }, certificat: certificat(jours) });

describe('joursRestants', () => {
  it('compte les jours entiers, et devient négatif une fois la fin passée', () => {
    expect(joursRestants(MAINTENANT + 10 * JOUR, MAINTENANT)).toBe(10);
    expect(joursRestants(MAINTENANT + 10 * JOUR - 1, MAINTENANT)).toBe(9);
    expect(joursRestants(MAINTENANT, MAINTENANT)).toBe(0);
    expect(joursRestants(MAINTENANT - 1, MAINTENANT)).toBe(-1);
  });
});

describe('etatDuCertificat', () => {
  it('ne suppose rien tant que l’état n’est pas lu, et dit « aucun » sans certificat', () => {
    expect(etatDuCertificat(null, MAINTENANT)).toEqual({ texte: 'à lire', ton: 'repos', jours: null });
    expect(etatDuCertificat(etat(), MAINTENANT)).toEqual({ texte: 'aucun', ton: 'attention', jours: null });
  });

  it('passe de actif à « à renouveler » à 30 jours, comme le coffre', () => {
    expect(JOURS_AVANT_RENOUVELLEMENT).toBe(30);
    expect(etatDuCertificat(etat({ certificat: certificat(31) }), MAINTENANT)).toEqual({ texte: '31 jours', ton: 'actif', jours: 31 });
    expect(etatDuCertificat(etat({ certificat: certificat(30) }), MAINTENANT)).toEqual({
      texte: '30 j, à renouveler',
      ton: 'attention',
      jours: 30,
    });
  });

  it('dit « expiré » une fois la fin passée', () => {
    const c = { ...certificat(0), fin: MAINTENANT - 1 };
    expect(etatDuCertificat(etat({ certificat: c }), MAINTENANT)).toEqual({ texte: 'expiré', ton: 'attention', jours: -1 });
  });
});

describe('pastillesDuCoffre', () => {
  it('montre trois pastilles au repos, sans rien inventer avant la lecture', () => {
    const avant = pastillesDuCoffre(null, MAINTENANT);
    expect(avant.map((p) => p.nom)).toEqual(['Vaultwarden', 'Relais HTTPS', 'Certificat']);
    expect(avant.every((p) => p.ton === 'repos' && p.detail === 'à lire')).toBe(true);
    const repos = pastillesDuCoffre(etat(), MAINTENANT);
    expect(repos[0]).toEqual({ nom: 'Vaultwarden', detail: 'arrêté', ton: 'repos' });
    expect(repos[1]).toEqual({ nom: 'Relais HTTPS', detail: 'arrêté', ton: 'repos' });
  });

  it('montre un coffre qui sert', () => {
    const p = pastillesDuCoffre(enMarche(), MAINTENANT);
    expect(p[0]).toEqual({ nom: 'Vaultwarden', detail: 'port 8000', ton: 'actif' });
    expect(p[1]).toEqual({ nom: 'Relais HTTPS', detail: ':443', ton: 'actif' });
    expect(p[2]).toEqual({ nom: 'Certificat', detail: '60 jours', ton: 'actif' });
  });

  it('met en attention ce qui ne va pas, sans le cacher sous « arrêté »', () => {
    const echec = etat({ moteur: { etat: 'enEchec', message: 'port pris' }, relais: { etat: 'enEchec', message: 'x' } });
    const p = pastillesDuCoffre(echec, MAINTENANT);
    expect(p[0]).toEqual({ nom: 'Vaultwarden', detail: 'en échec', ton: 'attention' });
    expect(p[1]).toEqual({ nom: 'Relais HTTPS', detail: 'en échec', ton: 'attention' });
    const sans = pastillesDuCoffre(etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'sansCertificat' } }), MAINTENANT);
    expect(sans[1]).toEqual({ nom: 'Relais HTTPS', detail: 'sans certificat', ton: 'attention' });
  });
});

describe('noeudsDuFlux et liensActifs', () => {
  it('décrit les quatre étapes dans l’ordre du trajet', () => {
    expect(noeudsDuFlux(null, MAINTENANT).map((n) => n.id)).toEqual(['appli', 'relais', 'vaultwarden', 'coffre']);
  });

  it('allume tout et dit le port et les jours quand le coffre sert', () => {
    const n = noeudsDuFlux(enMarche(45), MAINTENANT);
    expect(n.map((x) => x.ton)).toEqual(['actif', 'actif', 'actif', 'actif']);
    expect(n[1]?.sous).toBe(':443 · certificat 45 j');
    expect(n[2]?.sous).toBe('127.0.0.1:8000');
    expect(liensActifs(enMarche())).toEqual([true, true, true]);
  });

  it('coupe le trajet quand le coffre est arrêté, sans rien allumer', () => {
    const n = noeudsDuFlux(etat(), MAINTENANT);
    expect(n.every((x) => x.ton === 'repos')).toBe(true);
    expect(n[1]?.sous).toBe('arrêté');
    expect(n[2]?.sous).toBe('arrêté');
    expect(liensActifs(etat())).toEqual([false, false, false]);
    expect(liensActifs(null)).toEqual([false, false, false]);
  });

  it('montre Vaultwarden sans relais : le dernier lien seul est actif, l’appli n’est pas joignable', () => {
    const local = etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'sansCertificat' } });
    expect(liensActifs(local)).toEqual([false, false, true]);
    const n = noeudsDuFlux(local, MAINTENANT);
    expect(n[0]?.ton).toBe('repos');
    expect(n[1]?.sous).toBe('pas de certificat');
    expect(n[1]?.ton).toBe('attention');
    expect(n[3]?.ton).toBe('actif');
  });
});

describe('resumeDeLEtat', () => {
  it('dit chaque situation sans rien supposer', () => {
    expect(resumeDeLEtat(null)).toBe("Lecture de l'état du coffre…");
    expect(resumeDeLEtat(etat({ operation: 'Démarrage du coffre' }))).toBe('Démarrage du coffre…');
    expect(resumeDeLEtat(etat())).toBe('Le coffre est arrêté : le trajet est coupé.');
    expect(resumeDeLEtat(enMarche())).toBe('Le coffre sert en HTTPS sur le port 443.');
    const local = etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'sansCertificat' } });
    expect(resumeDeLEtat(local)).toContain('127.0.0.1:8000');
    expect(resumeDeLEtat(local)).toContain('il lui faut un certificat');
    expect(resumeDeLEtat(etat({ moteur: { etat: 'enEchec', message: 'le port 8000 est déjà pris' } }))).toBe(
      'Vaultwarden ne tourne pas : le port 8000 est déjà pris',
    );
    const relaisKo = etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'enEchec', message: 'le port 443 est déjà pris' } });
    expect(resumeDeLEtat(relaisKo)).toContain('le relais HTTPS ne démarre pas : le port 443 est déjà pris');
    const relaisArrete = etat({ moteur: { etat: 'actif', pid: 1, port: 8000 }, relais: { etat: 'arrete' } });
    expect(resumeDeLEtat(relaisArrete)).toBe('Vaultwarden tourne en local ; le relais HTTPS est arrêté.');
  });

  it('une attente passe avant l’état du moteur, une opération avant l’attente', () => {
    expect(resumeDeLEtat(etat({ attente: { quoi: 'reprise' } }))).toContain('attendent d’être reprises');
    const v = etat({ attente: { quoi: 'ancienneVersion', version: '0.8.1' } });
    expect(resumeDeLEtat(v)).toContain('(0.8.1)');
    expect(resumeDeLEtat({ ...v, operation: 'Fermeture' })).toBe('Fermeture…');
  });

  it('nomme l’ancienne version et la reprise', () => {
    expect(phraseDeLAttente({ quoi: 'ancienneVersion', version: '0.8.1' })).toContain('0.8.1');
    expect(phraseDeLAttente({ quoi: 'reprise' })).toContain('0.8.x');
  });
});

describe('actionPrincipale', () => {
  it('attend la lecture de l’état avant de proposer quoi que ce soit', () => {
    expect(actionPrincipale(null, 'vault.exemple.fr').desactive).toBe(true);
  });

  it('propose de démarrer un coffre arrêté dont le domaine est réglé', () => {
    expect(actionPrincipale(etat(), 'vault.exemple.fr')).toEqual({
      libelle: 'Démarrer le coffre',
      action: 'demarrer',
      desactive: false,
      raison: null,
    });
  });

  it('propose d’arrêter un coffre qui tourne, même sans domaine lu', () => {
    const a = actionPrincipale(enMarche(), 'vault.exemple.fr');
    expect([a.libelle, a.action, a.desactive]).toEqual(['Arrêter le coffre', 'arreter', false]);
  });

  it('grise le bouton et dit pourquoi : pas de domaine, attente, opération en cours', () => {
    const sansDomaine = actionPrincipale(etat(), '   ');
    expect(sansDomaine.desactive).toBe(true);
    expect(sansDomaine.raison).toContain('domaine');
    const attente = actionPrincipale(etat({ attente: { quoi: 'reprise' } }), 'vault.exemple.fr');
    expect(attente.desactive).toBe(true);
    expect(attente.raison).toContain("Termine d'abord");
    const occupe = actionPrincipale(etat({ operation: 'Démarrage du coffre' }), 'vault.exemple.fr');
    expect(occupe).toMatchObject({ libelle: 'Opération en cours', desactive: true });
  });
});

describe('erreursDeSaisie', () => {
  it('reconnaît ce que les commandes de réglages renvoient quand une saisie est refusée', () => {
    expect(erreursDeSaisie({ domaine: 'domaine invalide', email: 'e-mail invalide' })).toEqual({
      domaine: 'domaine invalide',
      email: 'e-mail invalide',
    });
  });

  it('ne prend pas une erreur ordinaire pour une erreur de saisie', () => {
    expect(erreursDeSaisie('le coffre ne démarre pas')).toBeNull();
    expect(erreursDeSaisie(new Error('réseau'))).toBeNull();
    expect(erreursDeSaisie(null)).toBeNull();
    expect(erreursDeSaisie(undefined)).toBeNull();
    expect(erreursDeSaisie({})).toBeNull();
    expect(erreursDeSaisie({ domaine: 3 })).toBeNull();
    expect(erreursDeSaisie(['a'])).toBeNull();
  });
});

describe('dateDuCertificat', () => {
  it('écrit la date en français, en UTC', () => {
    expect(dateDuCertificat(Date.UTC(2026, 11, 5, 12) / 1000)).toBe('5 décembre 2026');
    expect(dateDuCertificat(Date.UTC(2027, 0, 1) / 1000)).toBe('1 janvier 2027');
  });
});
