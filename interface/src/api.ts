// Les commandes Rust de l'appli que l'interface peut appeler (appli\src\commandes.rs), avec leurs types. Celles du
// socle viennent du paquet aria-interface. Une commande ajoutée ici doit aussi l'être dans appli\build.rs et dans
// appli\capabilities\principale.json.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

/** Place libre et taille du disque, en octets. */
export interface Espace {
  libre: number;
  total: number;
}

export const mesurerDisque = (): Promise<Espace> => invoke<Espace>('mesurer_disque');

/** Exemple à retirer : une tâche de 10 secondes, pour vérifier la progression et l'annulation pendant la recette. */
export const essayerTacheLongue = (): Promise<string> => invoke<string>('essayer_tache_longue');

// ---------------------------------------------------------------------------------------------------------------
// Le coffre (appli\src\coffre\commandes.rs et reglages.rs). Les types reprennent, champ pour champ, ce que le Rust
// sérialise : `camelCase`, et un champ `etat` ou `quoi` pour distinguer les variantes d'une énumération.
// ---------------------------------------------------------------------------------------------------------------
/** Ce qui attend l'utilisateur avant que le coffre démarre. */
export type Attente = { quoi: 'ancienneVersion'; version: string } | { quoi: 'reprise' };

export type EtatMoteur =
  | { etat: 'arrete' }
  | { etat: 'actif'; pid: number; port: number }
  | { etat: 'enEchec'; message: string };

export type EtatRelais =
  | { etat: 'arrete' }
  | { etat: 'actif' }
  /** Pas de certificat valable pour ce domaine : le coffre n'est joignable qu'en local. */
  | { etat: 'sansCertificat' }
  | { etat: 'enEchec'; message: string };

/** Un certificat rangé ; les dates sont en secondes depuis 1970. */
export interface InfoCertificat {
  domaine: string;
  debut: number;
  fin: number;
}

/** Tout ce que l'interface montre du coffre, et l'opération en cours s'il y en a une. */
export interface EtatCoffre {
  attente: Attente | null;
  moteur: EtatMoteur;
  relais: EtatRelais;
  certificat: InfoCertificat | null;
  /** La prochaine tentative de renouvellement, après un échec (secondes depuis 1970). */
  prochaineTentative: number | null;
  /** Le dernier échec de renouvellement, ou les avertissements du dernier succès. */
  certificatMessage: string | null;
  operation: string | null;
}

/** Ce que la reprise des données de la 0.8.x a fait. */
export interface BilanDeReprise {
  ancien: string;
  copie: string;
  repris: string[];
  nonRepris: string[];
}

export const etatDuCoffre = (): Promise<EtatCoffre> => invoke<EtatCoffre>('etat_du_coffre');

/** Ferme une ancienne version encore lancée : à la demande de l'utilisateur, jamais de soi-même. */
export const fermerLAncienneVersion = (): Promise<string> => invoke<string>('fermer_l_ancienne_version');

/** Reprend les données de la 0.8.x : à la demande de l'utilisateur. Rien si la reprise était déjà faite. */
export const reprendreLesDonnees = (): Promise<BilanDeReprise | null> =>
  invoke<BilanDeReprise | null>('reprendre_les_donnees');

export const demarrerLeCoffre = (): Promise<EtatCoffre> => invoke<EtatCoffre>('demarrer_le_coffre');

export const arreterLeCoffre = (): Promise<EtatCoffre> => invoke<EtatCoffre>('arreter_le_coffre');

/** Obtient un certificat. `cguAcceptees` : l'utilisateur a accepté l'accord d'abonné de Let's Encrypt. */
export const obtenirLeCertificat = (cguAcceptees: boolean): Promise<EtatCoffre> =>
  invoke<EtatCoffre>('obtenir_le_certificat', { cguAcceptees });

/** L'état du coffre à chaque changement, y compris pendant une opération longue. */
export const ecouterLeCoffre = (rappel: (etat: EtatCoffre) => void): Promise<UnlistenFn> =>
  listen<EtatCoffre>('coffre-etat', (e) => rappel(e.payload));

/** Les réglages propres au coffre, sans aucun secret. */
export interface Parametres {
  domaine: string;
  fournisseur: string;
  email: string;
  inscriptions: boolean;
  invitations: boolean;
  ipAuto: boolean;
  dossierSauvegarde: string;
  sauvegardeAuto: boolean;
  sauvegardesChiffrees: boolean;
  derniereSauvegarde: string | null;
  empecherVeille: boolean;
  certificatDeTest: boolean;
  push: { region: string; id: string } | null;
  smtp: { hote: string; port: number; securite: string; utilisateur: string; de: string } | null;
}

export interface ReglagesDuCoffre {
  parametres: Parametres;
  /** Des identifiants du fournisseur DNS sont rangés, se relisent et sont valides pour le fournisseur réglé. */
  identifiantsDnsValides: boolean;
}

/** Un champ à saisir pour un fournisseur DNS. */
export interface ChampDuFournisseur {
  cle: string;
  libelle: string;
  /** Un secret : le champ se saisit masqué. */
  secret: boolean;
  /** Les valeurs permises si la liste est fermée ; vide sinon. */
  choix: string[];
  defaut: string | null;
}

export interface Fournisseur {
  id: string;
  nom: string;
  exemple: string;
  /** Le domaine imposé par le fournisseur (`.duckdns.org`), s'il y en a un. */
  suffixe: string | null;
  champs: ChampDuFournisseur[];
}

export interface SaisieDuDomaine {
  domaine: string;
  fournisseur: string;
  email: string;
  certificatDeTest: boolean;
}

/** Les erreurs d'une saisie, par champ ; la clé `general` pour ce qui n'est pas d'un champ. */
export type ErreursDeSaisie = Record<string, string>;

export const listeDesFournisseurs = (): Promise<Fournisseur[]> => invoke<Fournisseur[]>('liste_des_fournisseurs');

export const lireLesReglagesDuCoffre = (): Promise<ReglagesDuCoffre> =>
  invoke<ReglagesDuCoffre>('lire_les_reglages_du_coffre');

/** Range le domaine, le fournisseur, l'e-mail et le choix du certificat de test. Refus : `ErreursDeSaisie`. */
export const enregistrerLeDomaine = (saisie: SaisieDuDomaine): Promise<Parametres> =>
  invoke<Parametres>('enregistrer_le_domaine', { saisie });

/** Range les identifiants du fournisseur DNS (chiffrés, jamais renvoyés). Refus : `ErreursDeSaisie`. */
export const enregistrerLesIdentifiantsDns = (valeurs: Record<string, string>): Promise<void> =>
  invoke<void>('enregistrer_les_identifiants_dns', { valeurs });

// ---------------------------------------------------------------------------------------------------------------
// Les services (appli\src\coffre\services.rs) : la synchronisation instantanée, les inscriptions, les invitations, la
// veille du PC. Les réglages sont lus avec `lireLesReglagesDuCoffre` ; la clé du push n'est jamais renvoyée.
// ---------------------------------------------------------------------------------------------------------------
/** Ce que l'utilisateur saisit pour la synchronisation instantanée ; une clé vide garde celle qui est rangée. */
export interface SaisieDuPush {
  region: string;
  id: string;
  cle: string;
}

/** Un réglage que l'on coche ou décoche. */
export type Interrupteur = 'inscriptions' | 'invitations' | 'veille';

/** Range le push (région, identifiant, clé chiffrée). Refus : `ErreursDeSaisie`. */
export const enregistrerLePush = (saisie: SaisieDuPush): Promise<Parametres> =>
  invoke<Parametres>('enregistrer_le_push', { saisie });

/** Désactive le push et efface sa clé. */
export const desactiverLePush = (): Promise<Parametres> => invoke<Parametres>('desactiver_le_push');

/** Règle un interrupteur. La veille s'applique tout de suite, le reste au prochain démarrage de Vaultwarden. */
export const reglerUnInterrupteurDuCoffre = (interrupteur: Interrupteur, actif: boolean): Promise<Parametres> =>
  invoke<Parametres>('regler_un_interrupteur_du_coffre', { interrupteur, actif });

/** Redémarre Vaultwarden pour qu'il lise les réglages ; sans effet s'il ne tourne pas. */
export const appliquerLesReglages = (): Promise<EtatCoffre> => invoke<EtatCoffre>('appliquer_les_reglages');

// ---------------------------------------------------------------------------------------------------------------
// Les e-mails (appli\src\coffre\smtp.rs). Le mot de passe n'est jamais renvoyé : on sait seulement qu'il y en a un.
// ---------------------------------------------------------------------------------------------------------------
/** La sécurité de la connexion au serveur d'e-mails. */
export type SecuriteSmtp = 'starttls' | 'force_tls' | 'off';

/** Ce que l'utilisateur saisit pour les e-mails ; un mot de passe vide garde celui qui est rangé. */
export interface SaisieDuSmtp {
  hote: string;
  /** 0 : le port de la sécurité choisie. */
  port: number;
  securite: SecuriteSmtp;
  utilisateur: string;
  motDePasse: string;
  de: string;
}

/** Range le serveur d'e-mails (mot de passe chiffré). Refus : `ErreursDeSaisie`. */
export const enregistrerLeSmtp = (saisie: SaisieDuSmtp): Promise<Parametres> =>
  invoke<Parametres>('enregistrer_le_smtp', { saisie });

/** Désactive les e-mails et efface le mot de passe. */
export const desactiverLeSmtp = (): Promise<Parametres> => invoke<Parametres>('desactiver_le_smtp');

/** Envoie un e-mail de test avec les réglages rangés ; un destinataire vide, c'est l'adresse d'expédition. */
export const testerLeSmtp = (destinataire: string): Promise<void> => invoke<void>('tester_le_smtp', { destinataire });
