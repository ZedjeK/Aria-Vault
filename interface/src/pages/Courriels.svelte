<!--
  Les e-mails de Vaultwarden (alertes de connexion, double authentification par e-mail, invitations) : le serveur
  d'envoi, son mot de passe, et un e-mail de test. Deux panneaux de la page Services : le réglage, puis son tutoriel.

  Le mot de passe est un secret : le Rust ne le renvoie jamais, ce champ n'est donc jamais prérempli, et ce qu'on y tape
  est effacé de la page dès que c'est rangé. Le réglage est lu par Vaultwarden à son démarrage : la page Services
  propose de l'appliquer.
-->
<script lang="ts">
  import { Bouton, CarteChoix, Panneau, messageErreur } from 'aria-interface';
  import {
    desactiverLeSmtp,
    enregistrerLeSmtp,
    testerLeSmtp,
    type ErreursDeSaisie,
    type Parametres,
    type SecuriteSmtp,
  } from '../api';
  import { erreursDeSaisie } from '../lib/coffre';
  import {
    SECURITES_SMTP,
    SERVEUR_GMAIL,
    portApresChangementDeSecurite,
    portSaisi,
    serveurAffiche,
  } from '../lib/services';

  interface Props {
    /** Le serveur d'e-mails rangé, ou rien s'il n'y en a pas. */
    smtp: Parametres['smtp'];
    /** Un autre geste de la page est en cours. */
    occupe: boolean;
    /** Dit à l'appli qu'un réglage lu au démarrage vient de changer. */
    marquer: () => void;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { smtp, occupe, marquer, signaler, rafraichir }: Props = $props();

  let modification = $state(false);
  let modele = $state<'gmail' | 'autre'>('gmail');
  let hote = $state(SERVEUR_GMAIL);
  let port = $state('');
  let securite = $state<SecuriteSmtp>('starttls');
  let utilisateur = $state('');
  let motDePasse = $state('');
  let voirMotDePasse = $state(false);
  let de = $state('');
  let erreurs = $state<ErreursDeSaisie>({});
  let enCours = $state(false);

  let destinataire = $state('');
  let envoye = $state<string | null>(null);
  let echecDuTest = $state<string | null>(null);

  /** Le formulaire : quand rien n'est réglé, ou que l'utilisateur veut modifier. */
  const formulaire = $derived(smtp === null || modification);
  const gmail = $derived(modele === 'gmail');
  const hoteEffectif = $derived(gmail ? SERVEUR_GMAIL : hote);
  /** Le mot de passe rangé sera gardé si on le laisse vide : même serveur, même identifiant. */
  const garderLeMotDePasse = $derived(
    smtp !== null && smtp.utilisateur !== '' && smtp.hote === hoteEffectif.trim().toLowerCase() && smtp.utilisateur === utilisateur.trim(),
  );
  const occupe_ = $derived(occupe || enCours);

  function modifier() {
    if (smtp === null) return;
    modele = smtp.hote === SERVEUR_GMAIL ? 'gmail' : 'autre';
    hote = smtp.hote;
    port = String(smtp.port);
    securite = (SECURITES_SMTP.find((s) => s.id === smtp.securite)?.id ?? 'starttls') as SecuriteSmtp;
    utilisateur = smtp.utilisateur;
    de = smtp.de;
    motDePasse = '';
    erreurs = {};
    modification = true;
  }

  function choisirLeModele(choix: 'gmail' | 'autre') {
    if (choix === 'gmail') {
      hote = SERVEUR_GMAIL;
      securite = 'starttls';
      port = '';
    }
  }

  function changerDeSecurite(nouvelle: SecuriteSmtp) {
    const actuel = portSaisi(port);
    const suivant = portApresChangementDeSecurite(actuel, nouvelle);
    securite = nouvelle;
    // Un port habituel suit la sécurité ; un port choisi à la main reste.
    port = actuel === 0 ? '' : String(suivant);
  }

  async function faire(geste: () => Promise<void>) {
    enCours = true;
    try {
      await geste();
    } catch (e) {
      const par = erreursDeSaisie(e);
      if (par !== null) {
        erreurs = par;
        signaler(par.general ?? 'Corrige les champs signalés.', true);
      } else {
        signaler(messageErreur(e), true);
      }
    } finally {
      enCours = false;
      await rafraichir();
    }
  }

  const enregistrer = () =>
    faire(async () => {
      erreurs = {};
      envoye = null;
      echecDuTest = null;
      // Chez Gmail, l'expéditeur est l'adresse du compte.
      const expediteur = gmail && de.trim() === '' ? utilisateur : de;
      await enregistrerLeSmtp({
        hote: hoteEffectif,
        port: gmail ? 0 : portSaisi(port),
        securite: gmail ? 'starttls' : securite,
        utilisateur,
        motDePasse,
        de: expediteur,
      });
      // Rangé chiffré : plus rien de secret ne reste dans la page.
      motDePasse = '';
      voirMotDePasse = false;
      modification = false;
      marquer();
      signaler('E-mails enregistrés. Applique pour que Vaultwarden les prenne en compte.');
    });

  const desactiver = () =>
    faire(async () => {
      await desactiverLeSmtp();
      envoye = null;
      echecDuTest = null;
      marquer();
      signaler('E-mails désactivés. Applique pour que Vaultwarden les coupe.');
    });

  async function tester() {
    enCours = true;
    envoye = null;
    echecDuTest = null;
    try {
      await testerLeSmtp(destinataire);
      envoye = destinataire.trim() === '' ? (smtp?.de ?? '') : destinataire.trim();
      signaler('E-mail de test envoyé.');
    } catch (e) {
      echecDuTest = messageErreur(e);
      signaler('L’e-mail de test n’est pas parti.', true);
    } finally {
      enCours = false;
    }
  }
</script>

<Panneau titre="E-mails">
  <p>
    Vaultwarden peut alors t’alerter d’une connexion depuis un nouvel appareil, proposer la double authentification par
    e-mail et envoyer les invitations (partage en famille, accès d’urgence).
  </p>
  {#if formulaire}
    <div class="cartes">
      <CarteChoix groupe="messagerie" valeur="gmail" titre="Gmail" bind:choisie={modele} onchange={() => choisirLeModele('gmail')}>
        Un compte Google, avec un mot de passe d’application.
      </CarteChoix>
      <CarteChoix groupe="messagerie" valeur="autre" titre="Autre" bind:choisie={modele} onchange={() => choisirLeModele('autre')}>
        Le serveur d’une autre messagerie ou de ton fournisseur d’accès.
      </CarteChoix>
    </div>
    {#if !gmail}
      <div class="champs">
        <div class="champ">
          <label for="smtp-hote">Serveur</label>
          <input id="smtp-hote" type="text" bind:value={hote} placeholder="smtp.exemple.fr" autocomplete="off" spellcheck="false" />
          {#if erreurs.hote}<small class="erreur-champ">{erreurs.hote}</small>{/if}
        </div>
        <div class="champ">
          <label for="smtp-port">Port</label>
          <input id="smtp-port" type="text" inputmode="numeric" bind:value={port} placeholder={String(SECURITES_SMTP.find((s) => s.id === securite)?.port ?? '')} autocomplete="off" />
          <small class="discret">Vide : celui de la sécurité choisie.</small>
          {#if erreurs.port}<small class="erreur-champ">{erreurs.port}</small>{/if}
        </div>
      </div>
      <div class="cartes trois">
        {#each SECURITES_SMTP as s (s.id)}
          <CarteChoix groupe="securite-smtp" valeur={s.id} titre={s.nom} bind:choisie={securite} onchange={() => changerDeSecurite(s.id)}>
            Port {s.port}
          </CarteChoix>
        {/each}
      </div>
      {#if erreurs.securite}<p class="erreur-champ">{erreurs.securite}</p>{/if}
    {/if}
    <div class="champs">
      <div class="champ">
        <label for="smtp-utilisateur">{gmail ? 'Adresse Gmail' : 'Identifiant'}</label>
        <input
          id="smtp-utilisateur"
          type="text"
          bind:value={utilisateur}
          placeholder={gmail ? 'moi@gmail.com' : 'Souvent ton adresse e-mail'}
          autocomplete="off"
          spellcheck="false"
        />
        {#if erreurs.utilisateur}<small class="erreur-champ">{erreurs.utilisateur}</small>{/if}
      </div>
      <div class="champ">
        <label for="smtp-mdp">{gmail ? 'Mot de passe d’application' : 'Mot de passe'}</label>
        <input
          id="smtp-mdp"
          type={voirMotDePasse ? 'text' : 'password'}
          bind:value={motDePasse}
          placeholder={garderLeMotDePasse ? 'Laisse vide pour garder le mot de passe actuel' : gmail ? '16 lettres, espaces compris ou non' : ''}
          autocomplete="new-password"
          spellcheck="false"
        />
        <label class="case petite">
          <input type="checkbox" bind:checked={voirMotDePasse} />
          <span>Afficher le mot de passe</span>
        </label>
        {#if erreurs.motDePasse}<small class="erreur-champ">{erreurs.motDePasse}</small>{/if}
      </div>
      {#if !gmail}
        <div class="champ">
          <label for="smtp-de">Adresse d’expédition</label>
          <input id="smtp-de" type="text" bind:value={de} placeholder="moi@exemple.fr" autocomplete="off" spellcheck="false" />
          {#if erreurs.de}<small class="erreur-champ">{erreurs.de}</small>{/if}
        </div>
      {/if}
    </div>
    {#if gmail && erreurs.de}<p class="erreur-champ">{erreurs.de}</p>{/if}
    {#if erreurs.general}<p class="erreur-champ">{erreurs.general}</p>{/if}
    <p class="discret">Le mot de passe est chiffré avec DPAPI : seul ton compte Windows peut le relire.</p>
    <div class="actions">
      {#if modification}<Bouton genre="discret" desactive={occupe_} onclick={() => (modification = false)}>Annuler</Bouton>{/if}
      <Bouton desactive={occupe_} onclick={enregistrer}>Enregistrer</Bouton>
    </div>
  {:else if smtp}
    <dl class="resume">
      <dt>Serveur</dt>
      <dd class="code">{serveurAffiche(smtp)}</dd>
      <dt>Expéditeur</dt>
      <dd class="code">{smtp.de}</dd>
      <dt>Identifiant</dt>
      <dd class="code">{smtp.utilisateur || '—'}</dd>
    </dl>
    <div class="actions">
      <Bouton genre="discret" desactive={occupe_} onclick={desactiver}>Désactiver</Bouton>
      <Bouton desactive={occupe_} onclick={modifier}>Modifier</Bouton>
    </div>
    <div class="champ test">
      <label for="smtp-test">Envoyer un e-mail de test</label>
      <div class="ligne">
        <input id="smtp-test" type="text" bind:value={destinataire} placeholder={smtp.de} autocomplete="off" spellcheck="false" />
        <Bouton desactive={occupe_} onclick={tester}>{enCours ? 'Envoi…' : 'Envoyer'}</Bouton>
      </div>
      {#if envoye !== null}<p class="reussite">E-mail envoyé à {envoye} : regarde ta boîte, et les indésirables.</p>{/if}
      {#if echecDuTest !== null}<p class="erreur-champ">{echecDuTest}</p>{/if}
    </div>
  {/if}
</Panneau>

<Panneau titre={`Tutoriel : e-mails${formulaire ? (gmail ? ' (Gmail)' : '') : smtp?.hote === SERVEUR_GMAIL ? ' (Gmail)' : ''}`}>
  {#if formulaire ? gmail : smtp?.hote === SERVEUR_GMAIL}
    <ol class="tuto">
      <li>Active la validation en deux étapes sur ton compte Google, si ce n’est pas déjà fait.</li>
      <li>
        Crée un mot de passe d’application nommé « Aria Vault » et recopie ses 16 lettres.
        <span class="code discret lien-externe">https://myaccount.google.com/apppasswords</span>
      </li>
      <li>Saisis ton adresse Gmail et ce mot de passe d’application (pas celui de ton compte), puis enregistre.</li>
      <li>Envoie-toi un e-mail de test.</li>
    </ol>
    <p class="discret">
      Un mot de passe d’application est révoqué si tu changes le mot de passe de ton compte Google : il faudra en créer un
      autre. Tu ne trouves pas l’option ? Elle n’existe pas sur les comptes professionnels ou scolaires, ni avec la
      Protection Avancée.
    </p>
  {:else}
    <ol class="tuto">
      <li>Cherche « paramètres SMTP » dans l’aide de ta messagerie : serveur, port et sécurité y sont indiqués.</li>
      <li>STARTTLS va avec le port 587, TLS avec le port 465. « Aucune » n’est permis que sans mot de passe (relais local).</li>
      <li>Enregistre, puis envoie-toi un e-mail de test.</li>
    </ol>
    <p class="discret">
      Outlook.com et Hotmail n’acceptent plus de mot de passe pour envoyer depuis une autre appli (Microsoft exige OAuth) :
      utilise plutôt Gmail ou la messagerie de ton fournisseur d’accès.
    </p>
  {/if}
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

  .cartes.trois {
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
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

  .test {
    margin-top: 18px;
  }

  .ligne {
    display: flex;
    gap: 10px;
    align-items: center;
  }

  .ligne input {
    flex: 1;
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

  .erreur-champ {
    margin: 2px 0 0;
    color: var(--rouge);
    font-size: 12.5px;
  }

  .reussite {
    margin: 4px 0 0;
    color: var(--cyan);
    font-size: 13px;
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
