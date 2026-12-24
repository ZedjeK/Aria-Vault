<!--
  Sauvegardes : le coffre, copié, relu et chiffré si on le veut, dans le dossier de ton choix. Le bouton orange
  sauvegarde maintenant ; chaque ligne de la liste se restaure, derrière un dialogue.

  Le coffre est mis en pause quelques secondes pendant la copie ou le remplacement, puis relancé. Une restauration ne
  supprime rien : le coffre en place est mis de côté. La phrase de passe des sauvegardes est un secret : le Rust ne la
  renvoie jamais, ces champs ne sont donc jamais préremplis, et ce qu'on y tape est effacé de la page dès que c'est rangé.
-->
<script lang="ts">
  import { ASavoir, Bouton, Dialogue, Panneau, TacheEnCours, messageErreur, taches } from 'aria-interface';
  import {
    exporterLesReglages,
    importerLesReglages,
    importerUnAncienCoffre,
    lireLesSauvegardes,
    ouvrirLeDossierDesSauvegardes,
    reglerLeChiffrementDesSauvegardes,
    reglerLeDossierDesSauvegardes,
    reglerUnInterrupteurDuCoffre,
    restaurerUneSauvegarde,
    sauvegarderMaintenant,
    type ErreursDeSaisie,
    type EtatCoffre,
    type InfoSauvegarde,
    type ReglagesDuCoffre,
    type VueDesSauvegardes,
  } from '../api';
  import { erreursDeSaisie } from '../lib/coffre';
  import {
    PHRASE_MIN,
    dateLisible,
    formaterLaTaille,
    phraseValide,
    raisonDeLaSauvegarde,
    texteDeLaDerniere,
  } from '../lib/sauvegardes';

  interface Props {
    reglages: ReglagesDuCoffre | null;
    etat: EtatCoffre | null;
    /** Les secondes depuis 1970, mises à jour toutes les minutes par l'appli. */
    maintenant: number;
    /** Dit à l'appli qu'un réglage lu au démarrage de Vaultwarden vient de changer. */
    marquer: () => void;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { reglages, etat, maintenant, marquer, signaler, rafraichir }: Props = $props();

  let vue = $state<VueDesSauvegardes | null>(null);
  let enCours = $state(false);

  // Le dossier : rempli une seule fois avec ce qui est rangé ; ensuite, c'est ce que l'utilisateur tape qui compte.
  let dossierSaisi = $state('');
  let dossierRempli = false;
  let erreurs = $state<ErreursDeSaisie>({});

  // Le chiffrement : le formulaire de la phrase ne s'ouvre que quand on veut l'activer.
  let formulaireDeLaPhrase = $state(false);
  let phrase = $state('');
  let confirmation = $state('');
  let notee = $state(false);

  // La restauration, derrière un dialogue.
  let aRestaurer = $state<InfoSauvegarde | null>(null);
  let phraseDeRestauration = $state('');
  let messageDePhrase = $state<string | null>(null);

  // L'import d'un ancien dossier data, derrière un dialogue.
  let cheminImport = $state('');
  let importDemande = $state(false);

  // L'export et l'import des réglages d'Aria (un fichier .ariavault chiffré par une phrase).
  let cheminExport = $state('');
  let phraseExport = $state('');
  let confirmationExport = $state('');
  let noteeExport = $state(false);
  let cheminReglages = $state('');
  let phraseReglages = $state('');
  let importDesReglagesDemande = $state(false);

  const operations = $derived(
    Object.values(taches).filter((t) =>
      ['Sauvegarde du coffre', 'Restauration du coffre', "Import d'un ancien coffre"].includes(t.libelle),
    ),
  );
  const restaurationLancee = $derived(operations.some((t) => t.libelle === 'Restauration du coffre' && t.etape === 'en-cours'));
  const raison = $derived(raisonDeLaSauvegarde(vue, etat));
  const peutSauvegarder = $derived(raison === null && !enCours);
  const occupe = $derived(enCours || (etat?.operation ?? null) !== null);
  const phraseOk = $derived(phraseValide(phrase, confirmation, notee));
  const exportPret = $derived(cheminExport.trim() !== '' && phraseValide(phraseExport, confirmationExport, noteeExport));
  /** Une sauvegarde chiffrée sans phrase rangée sur ce PC : la phrase est à donner à la restauration. */
  const phraseObligatoire = $derived(aRestaurer?.chiffree === true && (vue?.chiffrees !== true || messageDePhrase !== null));

  async function recharger() {
    try {
      vue = await lireLesSauvegardes();
      if (!dossierRempli) {
        dossierRempli = true;
        dossierSaisi = vue.dossier;
        // Le fichier de réglages se propose dans le dossier des sauvegardes, s'il est choisi.
        if (vue.dossier !== '' && cheminExport === '') cheminExport = `${vue.dossier}\\`;
      }
    } catch (e) {
      signaler(messageErreur(e), true);
    }
  }

  // La liste se relit au chargement, quand les réglages changent, et quand une opération finit.
  $effect(() => {
    void reglages;
    void etat?.operation;
    void recharger();
  });

  /** Un geste : l'erreur va dans la ligne d'état, tout est relu ensuite quoi qu'il arrive. */
  async function faire(geste: () => Promise<void>, siErreurDeSaisie?: (e: ErreursDeSaisie) => void) {
    enCours = true;
    try {
      await geste();
    } catch (e) {
      const par = erreursDeSaisie(e);
      if (par !== null && siErreurDeSaisie) {
        siErreurDeSaisie(par);
        signaler(par.general ?? 'Corrige les champs signalés.', true);
      } else {
        signaler(par?.general ?? messageErreur(e), true);
      }
    } finally {
      enCours = false;
      await rafraichir();
      await recharger();
    }
  }

  const choisirLeDossier = () =>
    faire(
      async () => {
        erreurs = {};
        await reglerLeDossierDesSauvegardes(dossierSaisi);
        signaler('Dossier des sauvegardes enregistré.');
      },
      (par) => (erreurs = par),
    );

  const ouvrirLeDossier = () =>
    faire(async () => {
      await ouvrirLeDossierDesSauvegardes();
    });

  /** La case de la sauvegarde quotidienne : réglée tout de suite ; si le Rust refuse, la case revient. */
  async function reglerLaQuotidienne(case_: HTMLInputElement) {
    const actif = case_.checked;
    await faire(async () => {
      try {
        await reglerUnInterrupteurDuCoffre('sauvegardeAuto', actif);
      } catch (e) {
        case_.checked = !actif;
        throw e;
      }
      signaler(actif ? 'Sauvegarde quotidienne activée.' : 'Sauvegarde quotidienne désactivée.');
    });
  }

  /** La case du chiffrement : cochée, elle ouvre le formulaire de la phrase ; décochée, elle désactive. */
  async function basculerLeChiffrement(case_: HTMLInputElement) {
    if (case_.checked) {
      formulaireDeLaPhrase = true;
      return;
    }
    formulaireDeLaPhrase = false;
    if (vue?.chiffrees !== true) return;
    await faire(async () => {
      try {
        await reglerLeChiffrementDesSauvegardes(false, '');
      } catch (e) {
        case_.checked = true;
        throw e;
      }
      signaler('Les prochaines sauvegardes ne seront plus chiffrées. Les anciennes ne changent pas.');
    });
  }

  const activerLeChiffrement = () =>
    faire(async () => {
      await reglerLeChiffrementDesSauvegardes(true, phrase);
      // Rangée chiffrée : plus rien de secret ne reste dans la page.
      phrase = confirmation = '';
      notee = false;
      formulaireDeLaPhrase = false;
      signaler('Les prochaines sauvegardes seront chiffrées. Garde ta phrase en lieu sûr : sans elle, elles sont irrécupérables.');
    });

  const sauvegarder = () =>
    faire(async () => {
      const info = await sauvegarderMaintenant();
      signaler(`Sauvegarde faite et relue : ${info.nom}`);
    });

  function demanderLaRestauration(sauvegarde: InfoSauvegarde) {
    aRestaurer = sauvegarde;
    phraseDeRestauration = '';
    messageDePhrase = null;
  }

  function fermerLaRestauration() {
    aRestaurer = null;
    phraseDeRestauration = '';
    messageDePhrase = null;
  }

  async function restaurer() {
    const cible = aRestaurer;
    if (cible === null) return;
    await faire(async () => {
      let issue;
      try {
        issue = await restaurerUneSauvegarde(cible.nom, phraseDeRestauration);
      } catch (erreur) {
        // L'écran « en cours » garde la raison d'un échec : le dialogue ne revient pas devant lui.
        fermerLaRestauration();
        throw erreur;
      }
      if (issue.quoi === 'phraseDemandee') {
        // Rien n'a été modifié : le dialogue reste ouvert, avec la phrase à donner.
        messageDePhrase = issue.message ?? 'Cette sauvegarde est chiffrée : donne sa phrase de passe.';
        return;
      }
      fermerLaRestauration();
      signaler(
        issue.ancien === null
          ? 'Coffre restauré.'
          : `Coffre restauré. L’ancien est mis de côté, rien n’est supprimé : ${issue.ancien}`,
      );
    });
  }

  const exporterLesReglagesDAria = () =>
    faire(async () => {
      const ecrit = await exporterLesReglages(cheminExport, phraseExport);
      // La phrase ne reste pas dans la page.
      phraseExport = confirmationExport = '';
      noteeExport = false;
      signaler(`Réglages exportés dans un fichier entièrement chiffré : ${ecrit}`);
    });

  async function importerLesReglagesDAria() {
    importDesReglagesDemande = false;
    await faire(async () => {
      const resultat = await importerLesReglages(cheminReglages, phraseReglages);
      cheminReglages = '';
      phraseReglages = '';
      // Vaultwarden lit le push, les e-mails et les invitations à son démarrage.
      marquer();
      signaler(`Réglages importés pour ${resultat.domaine}, identifiants DNS compris. Applique-les depuis la page Services.`);
    });
  }

  async function importer() {
    importDemande = false;
    await faire(async () => {
      const ancien = await importerUnAncienCoffre(cheminImport);
      cheminImport = '';
      signaler(
        ancien === null
          ? 'Ancien coffre importé.'
          : `Ancien coffre importé. Le précédent est mis de côté, rien n’est supprimé : ${ancien}`,
      );
    });
  }
</script>

<h1>Sauvegardes</h1>
<p class="sous-titre">Le coffre, copié, relu et chiffré si tu le veux, dans le dossier de ton choix.</p>

<ASavoir>
  Le coffre est mis en pause quelques secondes pendant la copie. Une restauration ne supprime rien : le coffre actuel est
  renommé <span class="code">data.avant-restauration-&lt;date&gt;</span>.
</ASavoir>

<Panneau titre="Dossier">
  {#if vue && vue.dossier === ''}
    <p class="gros orange">Pas encore de dossier</p>
    <p class="discret">Tant qu’aucun dossier n’est choisi, aucune sauvegarde n’est faite.</p>
  {/if}
  <div class="champ">
    <label for="dossier-sauvegardes">{vue && vue.dossier !== '' ? 'Dossier des sauvegardes' : 'Chemin du dossier'}</label>
    <input id="dossier-sauvegardes" type="text" bind:value={dossierSaisi} placeholder="D:\Sauvegardes\Aria-Vault" autocomplete="off" spellcheck="false" />
    <small class="discret">Un chemin complet, que tu peux coller. Idéalement un autre disque, ou un dossier OneDrive. Il est créé s’il n’existe pas.</small>
    {#if erreurs.general}<small class="erreur-champ">{erreurs.general}</small>{/if}
  </div>
  {#if vue?.memeDisque}
    <p class="attention">
      Ce dossier est sur le même disque que le coffre : si le disque tombe en panne, tu perds les deux. Choisis plutôt un
      autre disque, ou OneDrive.
    </p>
  {/if}
  <div class="actions">
    {#if vue && vue.dossier !== ''}
      <Bouton genre="discret" desactive={occupe} onclick={ouvrirLeDossier}>Ouvrir le dossier</Bouton>
    {/if}
    <Bouton desactive={occupe || dossierSaisi.trim() === '' || dossierSaisi.trim() === vue?.dossier} onclick={choisirLeDossier}>
      {vue && vue.dossier !== '' ? 'Changer de dossier' : 'Choisir ce dossier'}
    </Bouton>
  </div>
</Panneau>

<Panneau titre="Réglages">
  <label class="case">
    <input type="checkbox" checked={vue?.auto ?? true} disabled={occupe || vue === null} onchange={(e) => reglerLaQuotidienne(e.currentTarget)} />
    <span>
      Sauvegarde quotidienne
      <small class="discret">
        Une fois par jour tant que l’appli tourne (la première, deux minutes après son lancement) ; {vue?.garder ?? 10} sauvegardes gardées.
      </small>
    </span>
  </label>
  <label class="case">
    <input
      type="checkbox"
      checked={(vue?.chiffrees ?? false) || formulaireDeLaPhrase}
      disabled={occupe || vue === null}
      onchange={(e) => basculerLeChiffrement(e.currentTarget)}
    />
    <span>
      Chiffrer les sauvegardes
      <small class="discret">
        scrypt et AES-256-GCM, par une phrase de passe. Sans elle, une sauvegarde chiffrée ne se restaure pas.
        {#if vue?.chiffrees}Les prochaines le sont ; les anciennes ne changent pas.{/if}
      </small>
    </span>
  </label>
  {#if formulaireDeLaPhrase}
    <div class="champs">
      <div class="champ">
        <label for="phrase">Phrase de passe</label>
        <input id="phrase" type="password" bind:value={phrase} autocomplete="new-password" spellcheck="false" />
        <small class="discret">Au moins {PHRASE_MIN} caractères.</small>
      </div>
      <div class="champ">
        <label for="phrase-confirmation">Même phrase, encore une fois</label>
        <input id="phrase-confirmation" type="password" bind:value={confirmation} autocomplete="new-password" spellcheck="false" />
        {#if confirmation !== '' && confirmation !== phrase}<small class="erreur-champ">Les deux phrases ne sont pas les mêmes.</small>{/if}
      </div>
    </div>
    <label class="case">
      <input type="checkbox" bind:checked={notee} />
      <span>J’ai noté cette phrase en lieu sûr : sans elle, mes sauvegardes chiffrées sont perdues.</span>
    </label>
    <div class="actions">
      <Bouton genre="discret" desactive={occupe} onclick={() => ((formulaireDeLaPhrase = false), (phrase = confirmation = ''), (notee = false))}>Annuler</Bouton>
      <Bouton desactive={occupe || !phraseOk} onclick={activerLeChiffrement}>Activer le chiffrement</Bouton>
    </div>
  {/if}
</Panneau>

<Panneau titre="Sauvegardes" accentue>
  <p class="gros">{texteDeLaDerniere(vue, maintenant * 1000)}</p>
  {#if vue?.erreur}<p class="erreur-champ">{vue.erreur}</p>{/if}
  {#each operations as tache (tache.id)}
    <TacheEnCours {tache} {signaler} />
  {/each}
  {#if raison}<p class="discret">{raison}</p>{/if}
  <div class="actions pas-de-marge">
    <Bouton genre="principal" desactive={!peutSauvegarder} onclick={sauvegarder}>Sauvegarder maintenant</Bouton>
  </div>
  {#if vue && vue.liste.length > 0}
    <ul class="liste">
      {#each vue.liste as s (s.nom)}
        <li>
          <span class="grand">
            <span class="code">{s.nom}</span><br />
            <span class="discret">{dateLisible(s.date)} · {formaterLaTaille(s.taille)}{s.chiffree ? ' · chiffrée' : ''}</span>
          </span>
          <Bouton petit desactive={occupe || (etat?.attente ?? null) !== null} onclick={() => demanderLaRestauration(s)}>Restaurer</Bouton>
        </li>
      {/each}
    </ul>
  {:else if vue && vue.dossier !== ''}
    <p class="discret">Aucune sauvegarde pour l’instant.</p>
  {/if}
</Panneau>

<Panneau titre="Importer un ancien coffre">
  <p class="discret">
    Pour reprendre le coffre d’un autre Vaultwarden (par exemple l’ancien <span class="code">C:\Vaultwarden\data</span>). Seul
    l’essentiel est copié : la base, les clés, les pièces jointes et les Sends. Le coffre actuel est mis de côté, rien n’est supprimé.
  </p>
  <div class="champ">
    <label for="chemin-import">Dossier data à importer</label>
    <input id="chemin-import" type="text" bind:value={cheminImport} placeholder="C:\Vaultwarden\data" autocomplete="off" spellcheck="false" />
  </div>
  <div class="actions">
    <Bouton desactive={occupe || cheminImport.trim() === '' || (etat?.attente ?? null) !== null} onclick={() => (importDemande = true)}>Importer…</Bouton>
  </div>
</Panneau>

<Panneau titre="Réglages d’Aria">
  <p class="discret">
    Pour passer ton domaine, tes identifiants DNS, la synchronisation instantanée et les e-mails d’un PC à l’autre : un
    fichier <span class="code">.ariavault</span>, <b>entièrement chiffré</b> par une phrase de passe. Sans elle, rien n’y est
    lisible.
  </p>
  <div class="champ">
    <label for="chemin-export">Où écrire le fichier</label>
    <input id="chemin-export" type="text" bind:value={cheminExport} placeholder="D:\Sauvegardes\reglages.ariavault" autocomplete="off" spellcheck="false" />
    <small class="discret">Un chemin complet, ou un dossier (le fichier s’appelle alors reglages.ariavault). Un fichier qui existe déjà n’est jamais écrasé.</small>
  </div>
  <div class="champs">
    <div class="champ">
      <label for="phrase-export">Phrase de passe du fichier</label>
      <input id="phrase-export" type="password" bind:value={phraseExport} autocomplete="new-password" spellcheck="false" />
      <small class="discret">Au moins {PHRASE_MIN} caractères.</small>
    </div>
    <div class="champ">
      <label for="phrase-export-confirmation">Même phrase, encore une fois</label>
      <input id="phrase-export-confirmation" type="password" bind:value={confirmationExport} autocomplete="new-password" spellcheck="false" />
      {#if confirmationExport !== '' && confirmationExport !== phraseExport}<small class="erreur-champ">Les deux phrases ne sont pas les mêmes.</small>{/if}
    </div>
  </div>
  <label class="case">
    <input type="checkbox" bind:checked={noteeExport} />
    <span>J’ai noté cette phrase en lieu sûr : sans elle, le fichier est illisible.</span>
  </label>
  <div class="actions">
    <Bouton desactive={occupe || !exportPret} onclick={exporterLesReglagesDAria}>Exporter mes réglages</Bouton>
  </div>
  <hr class="separation" />
  <div class="champs">
    <div class="champ">
      <label for="chemin-reglages">Fichier de réglages à importer</label>
      <input id="chemin-reglages" type="text" bind:value={cheminReglages} placeholder="D:\Sauvegardes\reglages.ariavault" autocomplete="off" spellcheck="false" />
    </div>
    <div class="champ">
      <label for="phrase-reglages">Phrase de passe du fichier</label>
      <input id="phrase-reglages" type="password" bind:value={phraseReglages} autocomplete="off" spellcheck="false" />
    </div>
  </div>
  <p class="discret">
    L’import remplace ton domaine, ton fournisseur DNS et ses identifiants ; la synchronisation instantanée et les e-mails ne
    sont remplacés que si le fichier les contient. Un fichier refusé ne change rien.
  </p>
  <div class="actions">
    <Bouton desactive={occupe || cheminReglages.trim() === '' || phraseReglages === ''} onclick={() => (importDesReglagesDemande = true)}>Importer…</Bouton>
  </div>
</Panneau>

<!-- Le dialogue s'efface dès que la restauration commence : ouvert, il couvrirait l'écran « en cours ». -->
{#if aRestaurer && !restaurationLancee}
  <Dialogue titre="Restaurer cette sauvegarde ?" fermer={fermerLaRestauration}>
    <ASavoir>
      Le coffre actuel est renommé <span class="code">data.avant-restauration-&lt;date&gt;</span> : rien n’est supprimé. Le
      coffre redémarre ensuite sur la sauvegarde.
    </ASavoir>
    <Panneau titre="Sauvegarde">
      <p class="code">{aRestaurer.nom}</p>
      <p class="discret">{dateLisible(aRestaurer.date)} · {formaterLaTaille(aRestaurer.taille)}{aRestaurer.chiffree ? ' · chiffrée' : ''}</p>
    </Panneau>
    {#if aRestaurer.chiffree}
      <div class="champ">
        <label for="phrase-restauration">Phrase de passe de cette sauvegarde</label>
        <input id="phrase-restauration" type="password" bind:value={phraseDeRestauration} autocomplete="off" spellcheck="false" />
        <small class="discret">
          {#if phraseObligatoire}Aucune phrase n’est rangée sur ce PC pour elle : saisis celle de l’époque.{:else}Laisse vide pour utiliser la phrase rangée sur ce PC.{/if}
        </small>
        {#if messageDePhrase}<small class="erreur-champ">{messageDePhrase}</small>{/if}
      </div>
    {/if}
    {#snippet pied()}
      <Bouton genre="discret" desactive={enCours} onclick={fermerLaRestauration}>Annuler</Bouton>
      <Bouton genre="principal" desactive={enCours || (phraseObligatoire && phraseDeRestauration === '')} onclick={restaurer}>Restaurer</Bouton>
    {/snippet}
  </Dialogue>
{:else if importDesReglagesDemande}
  <Dialogue titre="Importer ces réglages ?" fermer={() => (importDesReglagesDemande = false)}>
    <ASavoir>
      Ton domaine, ton fournisseur DNS et ses identifiants sont remplacés par ceux du fichier. Ceux d’avant ne sont pas
      gardés : exporte-les d’abord si tu veux pouvoir y revenir.
    </ASavoir>
    <p class="code">{cheminReglages.trim()}</p>
    {#snippet pied()}
      <Bouton genre="discret" onclick={() => (importDesReglagesDemande = false)}>Annuler</Bouton>
      <Bouton genre="principal" onclick={importerLesReglagesDAria}>Importer</Bouton>
    {/snippet}
  </Dialogue>
{:else if importDemande}
  <Dialogue titre="Importer cet ancien coffre ?" fermer={() => (importDemande = false)}>
    <ASavoir>
      Le coffre actuel est renommé <span class="code">data.avant-restauration-&lt;date&gt;</span> : rien n’est supprimé. Le
      coffre redémarre ensuite sur le dossier importé, qui lui n’est pas modifié.
    </ASavoir>
    <p class="code">{cheminImport.trim()}</p>
    {#snippet pied()}
      <Bouton genre="discret" onclick={() => (importDemande = false)}>Annuler</Bouton>
      <Bouton genre="principal" onclick={importer}>Importer</Bouton>
    {/snippet}
  </Dialogue>
{/if}

<style>
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 16px;
  }

  .actions.pas-de-marge {
    margin: 8px 0 14px;
  }

  .champs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px 18px;
    margin: 10px 0 6px;
  }

  .champ {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 8px;
  }

  .champ label {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--texte-2);
  }

  .champ input {
    width: 100%;
  }

  .case {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 6px 0;
    cursor: pointer;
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

  .attention {
    margin: 10px 0 0;
    color: var(--orange);
    font-size: 13px;
  }

  .gros {
    margin: 2px 0 6px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .gros.orange {
    color: var(--orange);
  }

  .liste {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
  }

  .liste li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 10px 0;
    border-top: 1px solid var(--ligne);
  }

  .grand {
    min-width: 0;
    word-break: break-all;
  }

  .separation {
    margin: 18px 0 8px;
    border: 0;
    border-top: 1px solid var(--ligne);
  }
</style>
