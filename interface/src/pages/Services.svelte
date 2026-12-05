<!--
  Services : ce que Vaultwarden fait en plus de garder les mots de passe. Les inscriptions, les invitations et la
  veille se règlent d'un clic ; la synchronisation instantanée et les e-mails (Courriels.svelte) se règlent par un
  formulaire. Vaultwarden lit ces réglages à son démarrage : le bouton orange le redémarre pour qu'il les applique.

  La clé d'installation du push est un secret : le Rust ne la renvoie jamais, ce champ n'est donc jamais prérempli, et
  ce qu'on y tape est effacé de la page dès que c'est rangé.
-->
<script lang="ts">
  import { ASavoir, Bouton, CarteChoix, Panneau, messageErreur } from 'aria-interface';
  import {
    appliquerLesReglages,
    desactiverLePush,
    enregistrerLePush,
    reglerUnInterrupteurDuCoffre,
    type ErreursDeSaisie,
    type EtatCoffre,
    type Interrupteur,
    type ReglagesDuCoffre,
  } from '../api';
  import { erreursDeSaisie } from '../lib/coffre';
  import { REGIONS_DU_PUSH, nomDeLaRegion, raisonDeLApplication } from '../lib/services';
  import Courriels from './Courriels.svelte';

  interface Props {
    reglages: ReglagesDuCoffre | null;
    etat: EtatCoffre | null;
    /** Des réglages changés attendent que Vaultwarden redémarre. */
    aAppliquer: boolean;
    /** Dit à l'appli qu'un réglage lu au démarrage vient de changer. */
    marquer: () => void;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { reglages, etat, aAppliquer, marquer, signaler, rafraichir }: Props = $props();

  const rangees = $derived(reglages?.parametres ?? null);
  const push = $derived(rangees?.push ?? null);

  let modification = $state(false);
  let region = $state('eu');
  let id = $state('');
  let cle = $state('');
  let voirCle = $state(false);
  let erreurs = $state<ErreursDeSaisie>({});
  let enCours = $state(false);

  /** Le formulaire du push : quand il n'est pas réglé, ou que l'utilisateur veut le modifier. */
  const formulaire = $derived(push === null || modification);
  const raison = $derived(raisonDeLApplication(etat, aAppliquer));
  const peutAppliquer = $derived(raison === null && !enCours);

  function modifier() {
    region = push?.region ?? 'eu';
    id = push?.id ?? '';
    cle = '';
    erreurs = {};
    modification = true;
  }

  /** Un geste sur les réglages : l'erreur va dans la ligne d'état, les réglages sont relus quoi qu'il arrive. */
  async function faire(geste: () => Promise<void>, siErreurDeSaisie?: (e: ErreursDeSaisie) => void) {
    enCours = true;
    try {
      await geste();
    } catch (e) {
      const par = erreursDeSaisie(e);
      if (par !== null && siErreurDeSaisie) {
        siErreurDeSaisie(par);
        signaler('Corrige les champs signalés.', true);
      } else {
        signaler(par?.general ?? messageErreur(e), true);
      }
    } finally {
      enCours = false;
      await rafraichir();
    }
  }

  const enregistrer = () =>
    faire(
      async () => {
        erreurs = {};
        await enregistrerLePush({ region, id, cle });
        // Rangée chiffrée : plus rien de secret ne reste dans la page.
        cle = '';
        voirCle = false;
        modification = false;
        marquer();
        signaler('Synchronisation instantanée enregistrée. Applique pour que Vaultwarden la prenne en compte.');
      },
      (par) => (erreurs = par),
    );

  const desactiver = () =>
    faire(async () => {
      await desactiverLePush();
      marquer();
      signaler('Synchronisation instantanée désactivée. Applique pour que Vaultwarden la coupe.');
    });

  /** Une case du panneau « Comptes » ou « Ce PC » : réglée tout de suite ; si le Rust refuse, la case revient. */
  async function regler(interrupteur: Interrupteur, case_: HTMLInputElement) {
    const actif = case_.checked;
    await faire(async () => {
      try {
        await reglerUnInterrupteurDuCoffre(interrupteur, actif);
      } catch (e) {
        case_.checked = !actif;
        throw e;
      }
      // La veille s'applique tout de suite ; les deux autres au prochain démarrage de Vaultwarden.
      if (interrupteur !== 'veille') {
        marquer();
        signaler('Enregistré. Applique pour que Vaultwarden en tienne compte.');
      } else {
        signaler(actif ? 'Le PC ne se mettra plus en veille tant que le coffre sert.' : 'Le PC peut de nouveau se mettre en veille.');
      }
    });
  }

  const appliquer = () =>
    faire(async () => {
      await appliquerLesReglages();
      signaler('Réglages appliqués : Vaultwarden a redémarré.');
    });
</script>

<h1>Services</h1>
<p class="sous-titre">Ce que Vaultwarden fait en plus de garder tes mots de passe.</p>

<Panneau titre="Synchronisation instantanée">
  <p>
    Avec elle, Vaultwarden prévient ton téléphone tout de suite quand le coffre change, par le relais de notifications de
    Bitwarden (gratuit). Sans elle, les téléphones se mettent à jour à l’ouverture de l’appli. Tes mots de passe ne
    passent jamais par ce relais.
  </p>
  {#if formulaire}
    <div class="cartes">
      {#each REGIONS_DU_PUSH as r (r.id)}
        <CarteChoix groupe="region-push" valeur={r.id} titre={r.nom} bind:choisie={region}>
          {r.id === 'eu' ? 'Les serveurs de Bitwarden en Europe.' : 'Les serveurs de Bitwarden aux États-Unis.'}
        </CarteChoix>
      {/each}
    </div>
    {#if erreurs.region}<p class="erreur-champ">{erreurs.region}</p>{/if}
    <div class="champs">
      <div class="champ">
        <label for="push-id">Installation ID</label>
        <input id="push-id" type="text" bind:value={id} placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" autocomplete="off" spellcheck="false" />
        {#if erreurs.id}<small class="erreur-champ">{erreurs.id}</small>{/if}
      </div>
      <div class="champ">
        <label for="push-cle">Installation Key</label>
        <input
          id="push-cle"
          type={voirCle ? 'text' : 'password'}
          bind:value={cle}
          placeholder={push ? 'Laisse vide pour garder la clé actuelle' : 'Clé reçue sur bitwarden.com/host'}
          autocomplete="off"
          spellcheck="false"
        />
        <label class="case petite">
          <input type="checkbox" bind:checked={voirCle} />
          <span>Afficher la clé</span>
        </label>
        {#if erreurs.cle}<small class="erreur-champ">{erreurs.cle}</small>{/if}
      </div>
    </div>
    {#if erreurs.general}<p class="erreur-champ">{erreurs.general}</p>{/if}
    <div class="actions">
      {#if modification}<Bouton genre="discret" desactive={enCours} onclick={() => (modification = false)}>Annuler</Bouton>{/if}
      <Bouton desactive={enCours || rangees === null} onclick={enregistrer}>Enregistrer</Bouton>
    </div>
  {:else if push}
    <dl class="resume">
      <dt>Région</dt>
      <dd>{nomDeLaRegion(push.region)}</dd>
      <dt>Installation ID</dt>
      <dd class="code">{push.id}</dd>
      <dt>Installation Key</dt>
      <dd>chiffrée sur ce PC</dd>
    </dl>
    <div class="actions">
      <Bouton genre="discret" desactive={enCours} onclick={desactiver}>Désactiver</Bouton>
      <Bouton desactive={enCours} onclick={modifier}>Modifier</Bouton>
    </div>
  {/if}
</Panneau>

<Panneau titre="Tutoriel : synchronisation instantanée">
  <ol class="tuto">
    <li>
      Ouvre la page d’hébergement de Bitwarden et saisis ton adresse e-mail : tu reçois, gratuitement, un
      <em>Installation ID</em> et une <em>Installation Key</em>.
      <span class="code discret lien-externe">https://bitwarden.com/host/</span>
    </li>
    <li>Choisis la même région des données ici et là-bas (Union européenne ou États-Unis).</li>
    <li>Colle l’ID et la clé ci-dessus et enregistre, puis applique : Vaultwarden redémarre quelques secondes.</li>
    <li>Sur ton téléphone, déconnecte-toi puis reconnecte-toi dans l’appli Bitwarden pour qu’elle s’inscrive aux notifications.</li>
    <li>Pour vérifier : renomme un dossier dans le coffre web, il change sur le téléphone en quelques secondes.</li>
  </ol>
  <p class="discret">
    Ça marche avec l’appli Bitwarden du Play Store ou de l’App Store, pas avec celle de F-Droid. Si ton téléphone ne reçoit
    rien après la reconnexion, vider les données de l’appli (ou la réinstaller) puis se reconnecter règle le problème.
  </p>
</Panneau>

<Courriels smtp={rangees?.smtp ?? null} occupe={enCours} {marquer} {signaler} {rafraichir} />

<Panneau titre="Comptes">
  <label class="case">
    <input
      type="checkbox"
      checked={rangees?.inscriptions ?? false}
      disabled={enCours || rangees === null}
      onchange={(e) => regler('inscriptions', e.currentTarget)}
    />
    <span>
      Autoriser la création de comptes
      <small class="discret">À laisser décoché une fois tes comptes créés : sinon n’importe qui qui joint le coffre peut s’y inscrire.</small>
    </span>
  </label>
  <label class="case">
    <input
      type="checkbox"
      checked={rangees?.invitations ?? false}
      disabled={enCours || rangees === null}
      onchange={(e) => regler('invitations', e.currentTarget)}
    />
    <span>
      Autoriser les invitations
      <small class="discret">Organisations et accès d’urgence : un compte peut en inviter un autre, même sans inscription ouverte.</small>
    </span>
  </label>
</Panneau>

<Panneau titre="Ce PC">
  <label class="case">
    <input
      type="checkbox"
      checked={rangees?.empecherVeille ?? false}
      disabled={enCours || rangees === null}
      onchange={(e) => regler('veille', e.currentTarget)}
    />
    <span>
      Empêcher la mise en veille tant que le coffre sert
      <small class="discret">Sinon le téléphone ne trouve plus le coffre quand le PC dort. L’écran peut s’éteindre, et une mise en veille demandée reste possible.</small>
    </span>
  </label>
</Panneau>

<Panneau titre="Appliquer" accentue>
  <ASavoir>
    Vaultwarden lit ces réglages à son démarrage. L’appliquer le redémarre quelques secondes ; les applis Bitwarden
    gardent une copie hors ligne en attendant.
  </ASavoir>
  {#if raison}<p class="discret">{raison}</p>{/if}
  <div class="actions">
    <Bouton genre="principal" desactive={!peutAppliquer} onclick={appliquer}>Appliquer et redémarrer le coffre</Bouton>
  </div>
</Panneau>

<style>
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 16px;
  }

  .cartes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 14px;
    margin: 12px 0;
  }

  .champs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px 18px;
    margin-bottom: 6px;
  }

  .champ {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .champ > label:not(.case) {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--texte-2);
  }

  .champ input[type='text'],
  .champ input[type='password'] {
    width: 100%;
  }

  .case {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 6px 0;
    cursor: pointer;
  }

  .case.petite {
    padding: 2px 0;
    font-size: 12.5px;
  }

  .case small {
    display: block;
    font-size: 12px;
    font-weight: 400;
  }

  .erreur-champ {
    margin: 2px 0 0;
    color: var(--rouge);
    font-size: 12.5px;
  }

  .resume {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 18px;
    margin: 12px 0 0;
  }

  .resume dt {
    color: var(--texte-2);
    font-size: 12px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .resume dd {
    margin: 0;
    word-break: break-all;
  }

  .tuto {
    margin: 0;
    padding-left: 20px;
    color: var(--texte-2);
    font-size: 13px;
  }

  .tuto li {
    margin: 4px 0;
  }

  .lien-externe {
    display: block;
    margin-top: 2px;
    word-break: break-all;
  }
</style>
