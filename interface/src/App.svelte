<!--
  La fenêtre d'Aria Vault : le socle (Fenetre) apporte le menu latéral, le décor, la barre de titre, le bandeau
  de mise à jour, le Journal et les Paramètres ; l'appli donne son logo, ses familles de pages, ses pastilles d'état
  et ses pages.

  L'état du coffre vient du Rust : poussé par l'événement `coffre-etat` à chaque changement, même pendant une
  opération longue, et lu au chargement, une fois l'abonnement posé.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { Fenetre, messageErreur, type Famille } from 'aria-interface';
  import logo from './logo.svg';
  import {
    ecouterLeCoffre,
    etatDuCoffre,
    listeDesFournisseurs,
    lireLesReglagesDuCoffre,
    type EtatCoffre,
    type Fournisseur,
    type ReglagesDuCoffre,
  } from './api';
  import { pastillesDuCoffre } from './lib/coffre';
  import { verrouillage } from './lib/motif';
  import { processusDuMoteur, reglagesAAppliquer } from './lib/services';
  import { suivre } from './lib/suivi';
  import Accueil from './pages/Accueil.svelte';
  import Https from './pages/Https.svelte';
  import Sauvegardes from './pages/Sauvegardes.svelte';
  import Services from './pages/Services.svelte';

  const familles: Famille[] = [
    {
      titre: 'Coffre',
      pages: [
        { id: 'accueil', titre: 'Accueil' },
        { id: 'https', titre: 'HTTPS' },
        { id: 'services', titre: 'Services' },
        { id: 'sauvegardes', titre: 'Sauvegardes' },
      ],
    },
  ];

  let etat = $state<EtatCoffre | null>(null);
  let reglages = $state<ReglagesDuCoffre | null>(null);
  let fournisseurs = $state<Fournisseur[]>([]);
  let erreurDeLecture = $state<string | null>(null);
  /** Les secondes depuis 1970, remises à jour chaque minute : les jours qui restent au certificat en dépendent. */
  let maintenant = $state(Math.floor(Date.now() / 1000));

  /**
   * Le numéro du processus Vaultwarden quand un réglage qu'il lit au démarrage a changé : tant qu'il tourne sous ce
   * numéro, des réglages attendent d'être appliqués. Il vit ici et non dans la page, pour survivre à un changement de page.
   */
  let processusAuChangement = $state<number | null>(null);

  const pastilles = $derived(pastillesDuCoffre(etat, maintenant));
  const aAppliquer = $derived(reglagesAAppliquer(etat, processusAuChangement));

  const suivi = suivre<EtatCoffre>((nouveau) => (etat = nouveau));

  /** Relit l'état et les réglages ; une page l'appelle après chaque geste qui les change. */
  async function rafraichir() {
    try {
      [, reglages] = await Promise.all([suivi.relire(etatDuCoffre), lireLesReglagesDuCoffre()]);
      erreurDeLecture = null;
    } catch (e) {
      erreurDeLecture = messageErreur(e);
    }
  }

  onMount(() => {
    listeDesFournisseurs().then(
      (liste) => (fournisseurs = liste),
      (e) => (erreurDeLecture = messageErreur(e)),
    );
    // L'abonnement d'abord : un coffre qui démarre pendant le chargement ne passe pas inaperçu.
    const arret = ecouterLeCoffre(suivi.recevoir);
    void arret.then(rafraichir, rafraichir);
    const minuterie = setInterval(() => (maintenant = Math.floor(Date.now() / 1000)), 60_000);
    return () => {
      clearInterval(minuterie);
      void arret.then((desabonner) => desabonner());
    };
  });
</script>

<Fenetre {logo} {familles} {pastilles} motif={verrouillage}>
  {#snippet contenu(page, outils)}
    {#if page === 'accueil'}
      <Accueil
        identite={outils.identite}
        {etat}
        parametres={reglages?.parametres ?? null}
        {maintenant}
        {erreurDeLecture}
        signaler={outils.signaler}
        {rafraichir}
      />
    {:else if page === 'https'}
      <Https {reglages} {fournisseurs} {etat} {maintenant} signaler={outils.signaler} {rafraichir} />
    {:else if page === 'sauvegardes'}
      <Sauvegardes
        {reglages}
        {etat}
        {maintenant}
        marquer={() => (processusAuChangement = processusDuMoteur(etat))}
        signaler={outils.signaler}
        {rafraichir}
      />
    {:else if page === 'services'}
      <Services
        {reglages}
        {etat}
        {aAppliquer}
        marquer={() => (processusAuChangement = processusDuMoteur(etat))}
        signaler={outils.signaler}
        {rafraichir}
      />
    {/if}
  {/snippet}
</Fenetre>
