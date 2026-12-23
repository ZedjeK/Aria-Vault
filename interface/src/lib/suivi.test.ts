import { describe, expect, it } from 'vitest';
import { suivre } from './suivi';

describe('suivre', () => {
  it('applique ce qui est lu quand rien n’est poussé', async () => {
    const vus: string[] = [];
    await suivre<string>((etat) => vus.push(etat)).relire(() => Promise.resolve('arrêté'));
    expect(vus).toEqual(['arrêté']);
  });

  it('garde un changement arrivé pendant la lecture, plus récent qu’elle', async () => {
    const vus: string[] = [];
    const suivi = suivre<string>((etat) => vus.push(etat));
    await suivi.relire(() => {
      suivi.recevoir('actif');
      return Promise.resolve('arrêté');
    });
    expect(vus).toEqual(['actif']);
  });

  it('relit de nouveau après un changement déjà reçu', async () => {
    const vus: string[] = [];
    const suivi = suivre<string>((etat) => vus.push(etat));
    suivi.recevoir('actif');
    await suivi.relire(() => Promise.resolve('arrêté'));
    expect(vus).toEqual(['actif', 'arrêté']);
  });
});
