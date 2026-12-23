/** Ce qui réunit les deux sources d'un état : les changements poussés par Rust, et la lecture à la demande. */
export interface Suivi<T> {
  /** Un changement poussé : il est toujours le plus récent. */
  readonly recevoir: (etat: T) => void;
  /** Lit l'état ; un changement arrivé pendant la lecture l'emporte sur elle. */
  readonly relire: (lire: () => Promise<T>) => Promise<void>;
}

/**
 * Suit un état poussé par événements et relu à la demande. L'appelant s'abonne **avant** de lire : un changement
 * survenu entre la lecture et l'abonnement serait perdu, et la fenêtre dirait « arrêté » d'un coffre qui tourne.
 */
export function suivre<T>(appliquer: (etat: T) => void): Suivi<T> {
  let recus = 0;
  return {
    recevoir(etat: T): void {
      recus += 1;
      appliquer(etat);
    },
    async relire(lire: () => Promise<T>): Promise<void> {
      const avant = recus;
      const lu = await lire();
      if (recus === avant) appliquer(lu);
    },
  };
}
