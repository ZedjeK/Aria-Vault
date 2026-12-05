<!--
  L'adresse IP : celle de ce PC, celle que le domaine publie, et la publication automatique. Deux panneaux de la page
  HTTPS : l'état et le réglage, puis le tutoriel pour réserver l'adresse de ce PC sur la box (une adresse qui change,
  c'est un téléphone qui cherche le coffre au mauvais endroit).

  Seules les adresses de réseau local sont publiées (192.168.x.x, 10.x.x.x, 172.16 à 31.x.x) : jamais une adresse de VPN
  ou une adresse publique. Aria vérifie toutes les 10 minutes.
-->
<script lang="ts">
  import { ASavoir, Bouton, Panneau, SousOnglets, messageErreur } from 'aria-interface';
  import { lireLIp, reglerUnInterrupteurDuCoffre, verifierLIpMaintenant, type ReglagesDuCoffre, type VueDeLIp } from '../api';
  import { BOXES, NOTES_DES_BOXES, boxDeId } from '../lib/boxes';
  import { adresseDeCePc, conseilDeLIp, etatDeLaPublication, raisonDeLaVerification } from '../lib/ip';

  interface Props {
    reglages: ReglagesDuCoffre | null;
    /** Les secondes depuis 1970, mises à jour toutes les minutes par l'appli. */
    maintenant: number;
    signaler: (texte: string, erreur?: boolean) => void;
    /** Relit l'état et les réglages, après un geste qui les change. */
    rafraichir: () => Promise<void>;
  }

  let { reglages, maintenant, signaler, rafraichir }: Props = $props();

  let ip = $state<VueDeLIp | null>(null);
  let enCours = $state(false);
  let choixDeBox = $state('freebox');

  const etat = $derived(etatDeLaPublication(ip, maintenant * 1000));
  const conseil = $derived(conseilDeLIp(ip));
  const raison = $derived(raisonDeLaVerification(ip));
  const box = $derived(boxDeId(choixDeBox) ?? BOXES[0]);

  async function charger() {
    try {
      ip = await lireLIp();
    } catch (e) {
      signaler(messageErreur(e), true);
    }
  }

  // L'état se relit au chargement, quand les réglages changent, et chaque minute.
  $effect(() => {
    void reglages;
    void maintenant;
    void charger();
  });

  /** Vérifie maintenant ; le message d'une publication faite va dans la ligne d'état. */
  async function verifier() {
    enCours = true;
    try {
      const resultat = await verifierLIpMaintenant();
      ip = resultat.vue;
      signaler(resultat.message ?? 'Adresse vérifiée.');
    } catch (e) {
      signaler(messageErreur(e), true);
      await charger();
    } finally {
      enCours = false;
      await rafraichir();
    }
  }

  /** La case « Publier l'IP » : réglée tout de suite, puis une vérification pour que ça se voie ; si le Rust refuse, la case revient. */
  async function reglerLaPublication(case_: HTMLInputElement) {
    const actif = case_.checked;
    enCours = true;
    try {
      await reglerUnInterrupteurDuCoffre('ipAuto', actif);
    } catch (e) {
      case_.checked = !actif;
      signaler(messageErreur(e), true);
      enCours = false;
      return;
    }
    enCours = false;
    signaler(actif ? 'Publication de l’adresse activée.' : 'Publication de l’adresse désactivée.');
    await rafraichir();
    await verifier();
  }
</script>

<Panneau titre="Adresse IP">
  <p class="gros">{adresseDeCePc(ip)} <span class="discret petit">adresse de ce PC sur ton réseau</span></p>
  <p class="etat" class:attention={etat.ton === 'attention'} class:cyan={etat.ton === 'actif'}>{etat.texte}</p>
  <label class="case">
    <input
      type="checkbox"
      checked={ip?.actif ?? true}
      disabled={enCours || ip === null}
      onchange={(e) => reglerLaPublication(e.currentTarget)}
    />
    <span>
      Publier l’IP de ce PC
      <small class="discret">
        Aria met à jour l’enregistrement A tout seul, toutes les 10 minutes. Seules les adresses de réseau local sont publiées.
      </small>
    </span>
  </label>
  {#if ip?.avertissement}<p class="attention">{ip.avertissement}</p>{/if}
  {#if conseil}<p class="attention">{conseil}</p>{/if}
  {#if raison}<p class="discret">{raison}</p>{/if}
  <div class="actions">
    <Bouton desactive={enCours || raison !== null} onclick={verifier}>{enCours ? 'Vérification…' : 'Vérifier maintenant'}</Bouton>
  </div>
</Panneau>

<Panneau titre="Une adresse fixe pour ce PC">
  <ASavoir>
    Étape indispensable, à faire une fois. Ton domaine pointe vers l’adresse de ce PC ; par défaut, la box peut lui en donner
    une autre après un redémarrage, et ton téléphone chercherait alors le coffre au mauvais endroit. Réserve-lui son adresse
    actuelle sur ta box : c’est l’affaire de deux minutes.
  </ASavoir>
  <div class="cepc" aria-label="Ce PC">
    <span><span class="cle">adresse IP</span><strong class="code">{ip?.locale?.ip ?? '…'}</strong></span>
    <span><span class="cle">adresse MAC</span><strong class="code">{ip?.locale?.mac || '…'}</strong></span>
    {#if ip?.locale?.interface}<span><span class="cle">carte réseau</span><span class="code">{ip.locale.interface}</span></span>{/if}
  </div>
  <SousOnglets onglets={BOXES.map((b) => ({ id: b.id, titre: b.nom }))} bind:actif={choixDeBox} />
  {#if box}
    <ol class="tuto">
      {#each box.etapes as etape (etape)}<li>{etape}</li>{/each}
    </ol>
    {#if box.astuce}<p class="discret">{box.astuce}</p>{/if}
    {#if box.lien}<p class="discret">L’interface de la box : <span class="code">{box.lien}</span></p>{/if}
  {/if}
  {#each NOTES_DES_BOXES as note (note)}<p class="discret">{note}</p>{/each}
</Panneau>

<style>
  .gros {
    margin: 2px 0 6px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .petit {
    font-size: 12px;
    font-weight: 400;
    letter-spacing: 0;
  }

  .etat {
    margin: 0 0 8px;
    color: var(--texte-2);
  }

  .etat.cyan {
    color: var(--cyan);
  }

  .etat.attention,
  .attention {
    color: var(--orange);
  }

  .attention {
    margin: 8px 0 0;
    font-size: 13px;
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

  .actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 12px;
  }

  .cepc {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 26px;
    margin: 12px 0;
    padding: 10px 14px;
    border: 1px solid var(--ligne);
    background: var(--fond);
  }

  .cle {
    display: block;
    color: var(--texte-2);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .tuto {
    margin: 12px 0 8px;
    padding-left: 20px;
    color: var(--texte-2);
    font-size: 13px;
  }

  .tuto li {
    margin: 4px 0;
  }
</style>
