<!--
  HTTPS : le fournisseur DNS, le domaine et les identifiants, puis le certificat. Le bouton orange obtient (ou
  renouvelle) le certificat : un seul par page, sur le panneau accentué qu'il produit.

  Les identifiants du fournisseur sont un secret : le Rust ne les renvoie jamais, ces champs ne sont donc jamais
  préremplis, et ce qu'on y tape est effacé de la page dès que c'est rangé.
-->
<script lang="ts">
  import { ASavoir, Bouton, CarteChoix, Panneau, TacheEnCours, messageErreur, taches } from 'aria-interface';
  import {
    enregistrerLeDomaine,
    enregistrerLesIdentifiantsDns,
    obtenirLeCertificat,
    type EtatCoffre,
    type ErreursDeSaisie,
    type Fournisseur,
    type ReglagesDuCoffre,
  } from '../api';
  import { dateDuCertificat, erreursDeSaisie, etatDuCertificat } from '../lib/coffre';
  import { TUTORIELS } from '../lib/tutoriels';
  import AdresseIp from './AdresseIp.svelte';

  interface Props {
    reglages: ReglagesDuCoffre | null;
    fournisseurs: Fournisseur[];
    etat: EtatCoffre | null;
    maintenant: number;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { reglages, fournisseurs, etat, maintenant, signaler, rafraichir }: Props = $props();

  let fournisseurId = $state('duckdns');
  let domaine = $state('');
  let email = $state('');
  let certificatDeTest = $state(false);
  /** Les identifiants tapés, champ par champ ; jamais relus du Rust. */
  let valeurs = $state<Record<string, string>>({});
  let erreurs = $state<ErreursDeSaisie>({});
  let accord = $state(false);
  let enCours = $state(false);
  let rempli = false;

  // Les champs se remplissent une seule fois, avec ce qui est rangé : ensuite, c'est ce que l'utilisateur tape qui compte.
  $effect(() => {
    if (reglages && !rempli) {
      rempli = true;
      const p = reglages.parametres;
      fournisseurId = p.fournisseur;
      domaine = p.domaine;
      email = p.email;
      certificatDeTest = p.certificatDeTest;
    }
  });

  const fournisseur = $derived(fournisseurs.find((f) => f.id === fournisseurId));
  const champs = $derived(fournisseur?.champs ?? []);
  const tutoriel = $derived(TUTORIELS[fournisseurId]);
  const rangees = $derived(reglages?.parametres ?? null);
  const certificat = $derived(etatDuCertificat(etat, maintenant));
  const essais = $derived(Object.values(taches).filter((t) => t.libelle === 'Obtention du certificat'));

  /** Ce qui est tapé diffère de ce qui est rangé : le certificat se demande avec ce qui est rangé, pas ce qui est tapé. */
  const modifie = $derived(
    rangees !== null &&
      (domaine.trim().toLowerCase() !== rangees.domaine ||
        fournisseurId !== rangees.fournisseur ||
        email.trim() !== rangees.email ||
        certificatDeTest !== rangees.certificatDeTest),
  );

  /** Pourquoi le bouton du certificat est grisé, ou rien s'il ne l'est pas. */
  const raison = $derived.by(() => {
    if (rangees === null) return null;
    if (rangees.domaine === '') return 'Enregistre d’abord ton domaine.';
    if (modifie) return 'Enregistre d’abord tes réglages : le certificat se demande avec ce qui est enregistré.';
    if (!reglages?.identifiantsDnsValides) return 'Enregistre d’abord les identifiants de ton fournisseur DNS.';
    if (etat?.operation) return null;
    if (!accord) return 'Coche l’accord d’abonné de Let’s Encrypt.';
    return null;
  });
  const peutObtenir = $derived(rangees !== null && raison === null && !enCours && !etat?.operation);

  function changerDeFournisseur() {
    // Les identifiants tapés étaient ceux de l'ancien fournisseur ; les listes fermées reprennent leur valeur par défaut.
    valeurs = {};
    erreurs = {};
  }

  const valeurDuChamp = (cle: string, defaut: string | null): string => valeurs[cle] ?? defaut ?? '';

  /** Du texte tapé dans un champ non fermé : les identifiants que l'utilisateur veut ranger. */
  const aSaisiDesIdentifiants = $derived(champs.some((c) => c.choix.length === 0 && (valeurs[c.cle] ?? '').trim() !== ''));

  /** Range les erreurs d'une saisie refusée ; renvoie faux si ce n'en était pas une. */
  function afficherLesErreurs(e: unknown): boolean {
    const par = erreursDeSaisie(e);
    if (par === null) return false;
    erreurs = par;
    signaler('Corrige les champs signalés.', true);
    return true;
  }

  async function enregistrer() {
    enCours = true;
    erreurs = {};
    try {
      await enregistrerLeDomaine({ domaine, fournisseur: fournisseurId, email, certificatDeTest });
      if (aSaisiDesIdentifiants) {
        const saisis = Object.fromEntries(champs.map((c) => [c.cle, valeurDuChamp(c.cle, c.defaut)]));
        await enregistrerLesIdentifiantsDns(saisis);
        // Rangés chiffrés : plus rien de secret ne reste dans la page.
        valeurs = {};
      }
      signaler('Réglages enregistrés.');
    } catch (e) {
      if (!afficherLesErreurs(e)) signaler(messageErreur(e), true);
    } finally {
      enCours = false;
      await rafraichir();
    }
  }

  async function obtenir() {
    enCours = true;
    try {
      await obtenirLeCertificat(accord);
      signaler('Certificat obtenu.');
      // L'accord ne se garde pas d'une demande à l'autre.
      accord = false;
    } catch (e) {
      signaler(messageErreur(e), true);
    } finally {
      enCours = false;
      await rafraichir();
    }
  }
</script>

<h1>HTTPS</h1>
<p class="sous-titre">Un vrai certificat, accepté par les applis Bitwarden, sans exposer le coffre sur Internet.</p>

<ASavoir>
  Le coffre n’est joignable que depuis ton réseau local, ou par ton VPN : la preuve du certificat passe par ton fournisseur
  DNS, aucun port n’est ouvert sur ta box. Ton domaine doit pointer vers l’adresse privée de ce PC.
</ASavoir>

<Panneau titre="Fournisseur DNS">
  <div class="cartes">
    {#each fournisseurs as f (f.id)}
      <CarteChoix groupe="fournisseur" valeur={f.id} titre={f.nom} bind:choisie={fournisseurId} onchange={changerDeFournisseur}>
        {TUTORIELS[f.id]?.resume ?? ''}
      </CarteChoix>
    {/each}
  </div>
  {#if erreurs.fournisseur}<p class="erreur-champ">{erreurs.fournisseur}</p>{/if}
</Panneau>

<Panneau titre="Domaine et identifiants">
  <div class="champs">
    <div class="champ">
      <label for="domaine">Domaine</label>
      <input id="domaine" type="text" bind:value={domaine} placeholder={fournisseur?.exemple ?? ''} autocomplete="off" />
      <small class="discret">
        {fournisseur?.suffixe
          ? `Un sous-domaine ${fournisseur.suffixe}.`
          : `Le domaine que tu as choisi chez ${fournisseur?.nom ?? 'ton fournisseur'}.`}
      </small>
      {#if erreurs.domaine}<small class="erreur-champ">{erreurs.domaine}</small>{/if}
    </div>
    <div class="champ">
      <label for="email">E-mail (facultatif)</label>
      <input id="email" type="text" bind:value={email} placeholder="moi@exemple.org" autocomplete="off" />
      <small class="discret">Let’s Encrypt te prévient là si le renouvellement échoue.</small>
      {#if erreurs.email}<small class="erreur-champ">{erreurs.email}</small>{/if}
    </div>
    {#each champs as champ (champ.cle)}
      <div class="champ">
        <label for={`id-${champ.cle}`}>{champ.libelle}</label>
        {#if champ.choix.length > 0}
          <select id={`id-${champ.cle}`} value={valeurDuChamp(champ.cle, champ.defaut)} onchange={(e) => (valeurs[champ.cle] = e.currentTarget.value)}>
            {#each champ.choix as choix (choix)}<option value={choix}>{choix}</option>{/each}
          </select>
        {:else}
          <input
            id={`id-${champ.cle}`}
            type={champ.secret ? 'password' : 'text'}
            value={valeurs[champ.cle] ?? ''}
            oninput={(e) => (valeurs[champ.cle] = e.currentTarget.value)}
            autocomplete="off"
            spellcheck="false"
          />
        {/if}
        {#if erreurs[champ.cle]}<small class="erreur-champ">{erreurs[champ.cle]}</small>{/if}
      </div>
    {/each}
  </div>
  <label class="case">
    <input type="checkbox" bind:checked={certificatDeTest} />
    <span>
      Utiliser l’environnement de test de Let’s Encrypt
      <small class="discret">Pour essayer sans risquer de faire refuser ton domaine : le certificat obtenu n’est reconnu par personne.</small>
    </span>
  </label>
  {#if erreurs.general}<p class="erreur-champ">{erreurs.general}</p>{/if}
  <p class="discret etat-ids">
    {#if reglages?.identifiantsDnsValides}
      Identifiants enregistrés et valides pour {fournisseurs.find((f) => f.id === rangees?.fournisseur)?.nom ?? 'ce fournisseur'}.
      Pour les remplacer, saisis-les à nouveau.
    {:else}
      Aucun identifiant valide n’est enregistré pour ce fournisseur.
    {/if}
  </p>
  <div class="actions">
    <Bouton desactive={enCours || rangees === null} onclick={enregistrer}>Enregistrer</Bouton>
  </div>
</Panneau>

{#if tutoriel}
  <Panneau titre={`Tutoriel : ${fournisseur?.nom ?? ''}`}>
    <ol class="tuto">
      {#each tutoriel.etapes as etape (etape.texte)}
        <li>
          {etape.texte}
          {#if etape.lien}<span class="code discret lien-externe">{etape.lien}</span>{/if}
        </li>
      {/each}
    </ol>
    {#if tutoriel.note}<p class="discret">{tutoriel.note}</p>{/if}
  </Panneau>
{/if}

<AdresseIp {reglages} {maintenant} {signaler} {rafraichir} />

<Panneau titre="Certificat" accentue>
  {#if etat === null}
    <p class="gros">Lecture…</p>
  {:else if etat.certificat === null}
    <p class="gros orange">Aucun certificat</p>
    <p class="discret">Sans certificat, le coffre ne sert qu’en local et ne peut pas servir en HTTPS.</p>
  {:else}
    <p class="gros" class:cyan={certificat.ton === 'actif'} class:orange={certificat.ton !== 'actif'}>
      {certificat.ton === 'actif' ? 'Valide' : certificat.jours !== null && certificat.jours < 0 ? 'Expiré' : 'À renouveler'} · {certificat.texte}
    </p>
    <p class="discret">
      Pour <span class="code">{etat.certificat.domaine}</span>, jusqu’au {dateDuCertificat(etat.certificat.fin)}. Renouvelé tout seul 30 jours
      avant la fin, tant que le coffre tourne.
    </p>
  {/if}
  {#if etat?.certificatMessage}<p class="erreur-champ">{etat.certificatMessage}</p>{/if}
  <p class="discret">
    Let’s Encrypt, validation DNS-01 : une preuve temporaire est publiée chez {fournisseur?.nom ?? 'ton fournisseur'}, puis retirée
    dès que le certificat est reçu.
  </p>
  {#each essais as tache (tache.id)}
    <TacheEnCours {tache} {signaler} />
  {/each}
  <label class="case">
    <input type="checkbox" bind:checked={accord} />
    <span>
      J’accepte l’accord d’abonné de Let’s Encrypt
      <small class="discret">letsencrypt.org/repository · à redire à chaque demande ; sans lui, aucun compte n’est créé.</small>
    </span>
  </label>
  {#if raison}<p class="discret">{raison}</p>{/if}
  <div class="actions">
    <Bouton genre="principal" desactive={!peutObtenir} onclick={obtenir}>
      {etat?.certificat ? 'Renouveler maintenant' : 'Obtenir le certificat'}
    </Bouton>
  </div>
</Panneau>

<style>
  .actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 16px;
  }

  .cartes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 14px;
  }

  .champs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px 18px;
    margin-bottom: 10px;
  }

  .champ {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .champ label {
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--texte-2);
  }

  .champ input,
  .champ select {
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

  .etat-ids {
    margin: 10px 0 0;
  }

  .gros {
    margin: 2px 0 6px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .gros.cyan {
    color: var(--cyan);
  }

  .gros.orange {
    color: var(--orange);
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
