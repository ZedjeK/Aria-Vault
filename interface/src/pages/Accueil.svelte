<!--
  L'accueil : le chemin d'une requête, de l'appli Bitwarden jusqu'au coffre, et ce qui l'empêche s'il est coupé.
  Le bouton orange démarre ou arrête le coffre. Fermer l'ancienne version (0.8.x) et reprendre ses données sont des
  gestes que l'utilisateur accepte dans un dialogue : le coffre ne les fait jamais de lui-même.
-->
<script lang="ts">
  import { ASavoir, Bouton, Dialogue, Panneau, messageErreur, type Identite } from 'aria-interface';
  import {
    lireLIp,
    arreterLeCoffre,
    demarrerLeCoffre,
    fermerLAncienneVersion,
    ouvrirLeCoffre,
    reprendreLesDonnees,
    type BilanDeReprise,
    type EtatCoffre,
    type Parametres,
    type VueDeLIp,
  } from '../api';
  import { adresseDeCePc, etatDeLaPublication } from '../lib/ip';
  import { texteDeLaDerniereDesReglages } from '../lib/sauvegardes';
  import {
    actionPrincipale,
    liensActifs,
    noeudsDuFlux,
    phraseDeLAttente,
    resumeDeLEtat,
    type Ton,
  } from '../lib/coffre';

  interface Props {
    identite: Identite | null;
    etat: EtatCoffre | null;
    parametres: Parametres | null;
    /** Les secondes depuis 1970, mises à jour toutes les minutes par l'appli. */
    maintenant: number;
    /** Pourquoi l'état n'a pas pu être lu, s'il ne l'a pas été. */
    erreurDeLecture: string | null;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { identite, etat, parametres, maintenant, erreurDeLecture, signaler, rafraichir }: Props = $props();

  let dialogue = $state<'fermer' | 'reprendre' | null>(null);
  let enCours = $state(false);
  let bilan = $state<BilanDeReprise | null>(null);
  /** L'adresse IP de ce PC et celle que le domaine publie ; relue chaque minute. */
  let ip = $state<VueDeLIp | null>(null);

  $effect(() => {
    void maintenant;
    lireLIp().then(
      (vue) => (ip = vue),
      // L'adresse est une indication de l'accueil : si elle ne se lit pas, la tuile reste à « Lecture… ».
      () => undefined,
    );
  });

  const etatDeLIp = $derived(etatDeLaPublication(ip, maintenant * 1000));

  const noeuds = $derived(noeudsDuFlux(etat, maintenant));
  const liens = $derived(liensActifs(etat));
  const action = $derived(actionPrincipale(etat, parametres?.domaine ?? ''));

  /** La couleur du point d'un nœud : celle de son ton. */
  const couleur = (ton: Ton): string =>
    ton === 'actif' ? 'var(--cyan)' : ton === 'attention' ? 'var(--orange)' : ton === 'information' ? 'var(--bleu)' : '#3a4d70';

  /** Un geste du coffre : l'erreur va dans la ligne d'état, l'état est relu ensuite quoi qu'il arrive. */
  async function faire(geste: () => Promise<unknown>) {
    enCours = true;
    try {
      await geste();
    } catch (e) {
      signaler(messageErreur(e), true);
    } finally {
      enCours = false;
      await rafraichir();
    }
  }

  /** Le coffre dans le navigateur : l'appli choisit l'adresse (HTTPS si le relais sert, ce PC sinon). */
  async function ouvrir() {
    try {
      await ouvrirLeCoffre();
    } catch (e) {
      signaler(messageErreur(e), true);
    }
  }

  const demarrerOuArreter = () =>
    faire(async () => {
      if (action.action === 'arreter') await arreterLeCoffre();
      else await demarrerLeCoffre();
    });

  async function fermerLAncienne() {
    dialogue = null;
    await faire(async () => signaler(await fermerLAncienneVersion()));
  }

  async function reprendre() {
    dialogue = null;
    await faire(async () => {
      bilan = await reprendreLesDonnees();
      signaler(bilan === null ? 'La reprise avait déjà été faite.' : 'Données reprises. Rien n’a été modifié dans l’ancien dossier.');
    });
  }
</script>

<h1>Accueil</h1>
{#if identite}<p class="sous-titre">Le chemin d’une requête, de ton téléphone jusqu’à ton coffre.</p>{/if}

{#if erreurDeLecture}
  <ASavoir>Impossible de lire l’état du coffre : {erreurDeLecture}</ASavoir>
{/if}

{#if etat?.attente}
  <Panneau titre="À faire avant de démarrer">
    <p>{phraseDeLAttente(etat.attente)}</p>
    {#if etat.attente.quoi === 'ancienneVersion'}
      <p class="discret">
        Elle tient le port du coffre et sa base de données. La fermer arrête aussi son Vaultwarden. Rien n’est fermé sans
        ton accord.
      </p>
      <div class="actions">
        <Bouton desactive={enCours} onclick={() => (dialogue = 'fermer')}>Fermer l’ancienne version…</Bouton>
      </div>
    {:else}
      <p class="discret">
        Tes réglages et tes secrets passent à cette version ; ton coffre n’est pas modifié, et une copie de sécurité est
        faite d’abord. Rien n’est copié sans ton accord.
      </p>
      <div class="actions">
        <Bouton desactive={enCours} onclick={() => (dialogue = 'reprendre')}>Reprendre mes données…</Bouton>
      </div>
    {/if}
  </Panneau>
{/if}

<Panneau titre="Coffre" accentue>
  <div class="flux" role="group" aria-label="Le trajet d’une requête">
    {#each noeuds as noeud, i (noeud.id)}
      <div class="noeud">
        <span class="point" style:color={couleur(noeud.ton)} style:background={couleur(noeud.ton)}></span>
        <b>{noeud.titre}</b>
        <span>{noeud.sous}</span>
      </div>
      {#if i < liens.length}
        <div class="lien" class:actif={liens[i]} aria-hidden="true"></div>
      {/if}
    {/each}
  </div>
  <!-- Ce qui attend l'utilisateur est déjà dit dans le panneau du dessus : pas de répétition. -->
  {#if !etat?.attente}<p class="discret">{resumeDeLEtat(etat)}</p>{/if}
  {#if action.raison}<p class="discret">{action.raison}</p>{/if}
  {#if etat?.certificatMessage}<p class="discret">Certificat : {etat.certificatMessage}</p>{/if}
  <div class="actions">
    <Bouton desactive={etat?.moteur.etat !== 'actif'} onclick={ouvrir}>Ouvrir le coffre</Bouton>
    <Bouton genre="principal" desactive={action.desactive || enCours} onclick={demarrerOuArreter}>{action.libelle}</Bouton>
  </div>
</Panneau>

<div class="tuiles">
  <Panneau titre="Adresse IP">
    <p class="gros">{adresseDeCePc(ip)}</p>
    <!-- `discret` impose sa couleur plus fort que `attention` : l'une ou l'autre, jamais les deux. -->
    <p class={etatDeLIp.ton === 'attention' ? 'attention' : 'discret'}>{etatDeLIp.texte}</p>
  </Panneau>

  <Panneau titre="Sauvegarde">
    <p class="gros">{texteDeLaDerniereDesReglages(parametres, maintenant * 1000)}</p>
    {#if parametres && parametres.dossierSauvegarde !== ''}
      <p class="discret">Dans <span class="code">{parametres.dossierSauvegarde}</span>{parametres.sauvegardeAuto ? ', une fois par jour.' : ' ; la sauvegarde quotidienne est désactivée.'}</p>
    {:else if parametres}
      <p class="discret">Tant qu’aucun dossier n’est choisi, aucune sauvegarde n’est faite : choisis-le dans la page Sauvegardes.</p>
    {/if}
  </Panneau>
</div>

{#if bilan}
  <Panneau titre="Reprise des données">
    <p class="discret">Copie de sécurité : <span class="code">{bilan.copie}</span></p>
    {#if bilan.repris.length > 0}
      <p>Repris :</p>
      <ul>{#each bilan.repris as ligne (ligne)}<li>{ligne}</li>{/each}</ul>
    {/if}
    {#if bilan.nonRepris.length > 0}
      <p>À faire de ton côté :</p>
      <ul>{#each bilan.nonRepris as ligne (ligne)}<li>{ligne}</li>{/each}</ul>
    {/if}
  </Panneau>
{/if}

{#if dialogue === 'fermer'}
  <Dialogue titre="Fermer l’ancienne version" fermer={() => (dialogue = null)}>
    <ASavoir>
      Aria Vault va demander à l’ancienne version de se fermer proprement (jusqu’à 20 secondes). Si elle ne répond pas,
      elle est arrêtée.
    </ASavoir>
    <p>Son Vaultwarden s’arrête avec elle : tes appareils n’atteindront plus le coffre le temps du démarrage de celui-ci.</p>
    {#snippet pied()}
      <Bouton genre="discret" onclick={() => (dialogue = null)}>Annuler</Bouton>
      <Bouton genre="principal" onclick={fermerLAncienne}>Fermer l’ancienne version</Bouton>
    {/snippet}
  </Dialogue>
{:else if dialogue === 'reprendre'}
  <Dialogue titre="Reprendre mes données" fermer={() => (dialogue = null)}>
    <ASavoir>
      Une copie de ton coffre, de tes certificats et de ta configuration est faite dans le dossier de sauvegardes
      <em>avant</em> toute écriture. Ton coffre n’est jamais modifié.
    </ASavoir>
    <p>
      Tes réglages et tes secrets (jetons du fournisseur DNS, clés) sont repris et rechiffrés pour cette version. Ce qui ne
      peut pas l’être te sera dit ensuite.
    </p>
    <p class="discret">
      Pour revenir à l’ancienne version, il faudra remettre la copie de sécurité à la place du dossier des données : la
      base de Vaultwarden peut avoir été mise à niveau entre-temps.
    </p>
    {#snippet pied()}
      <Bouton genre="discret" onclick={() => (dialogue = null)}>Annuler</Bouton>
      <Bouton genre="principal" onclick={reprendre}>Reprendre mes données</Bouton>
    {/snippet}
  </Dialogue>
{/if}

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 16px;
  }

  ul {
    margin: 4px 0 10px;
    padding-left: 20px;
  }

  .tuiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 0 18px;
    /* Chaque panneau garde sa hauteur : étiré par la grille, il montre le fond de son liseré sous son contenu. */
    align-items: start;
  }

  .attention {
    color: var(--orange);
  }

  .gros {
    margin: 2px 0 6px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  /* Le schéma : quatre étapes reliées par trois liens, qui avancent quand une requête peut les traverser. */
  .flux {
    display: grid;
    grid-template-columns: 1fr 40px 1fr 40px 1fr 40px 1fr;
    align-items: center;
    margin: 6px 0 14px;
  }

  .noeud {
    position: relative;
    padding: 14px 12px;
    border: 1px solid var(--ligne);
    background: var(--fond);
    text-align: center;
  }

  .noeud b {
    display: block;
    font-size: 12px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--cyan);
  }

  .noeud span:not(.point) {
    display: block;
    font-size: 12px;
    color: var(--texte-2);
  }

  .noeud .point {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    box-shadow: 0 0 6px currentColor;
  }

  .lien {
    position: relative;
    height: 2px;
    overflow: hidden;
    background: var(--ligne);
  }

  .lien.actif {
    background: repeating-linear-gradient(90deg, var(--cyan) 0 8px, transparent 8px 16px);
    animation: avance 0.7s linear infinite;
  }

  @keyframes avance {
    to {
      background-position: 16px 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .lien.actif {
      animation: none;
    }
  }
</style>
