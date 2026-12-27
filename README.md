<p align="center">
  <img src="docs/logo.png" width="160"
    alt="Logo d'Aria Vault : le A néon de la famille Aria dans sa cartouche, avec un coffre-fort orange">
</p>

<h1 align="center">Aria Vault</h1>

<p align="center">
  <strong>Ton coffre de mots de passe Vaultwarden, en HTTPS, dans un seul exe Windows.</strong>
</p>

<p align="center">
  <a href="https://github.com/ZedjeK/Aria-Vault/releases/latest">
    <img src="https://img.shields.io/github/v/release/ZedjeK/Aria-Vault?label=version&color=f28c28"
      alt="Dernière version">
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078d4" alt="Windows 10 ou 11, 64 bits">
  <img src="https://img.shields.io/badge/applis-Bitwarden-175ddc" alt="Compatible avec les applis Bitwarden">
  <img src="https://img.shields.io/badge/t%C3%A9l%C3%A9m%C3%A9trie-aucune-2ea44f" alt="Aucune télémétrie">
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/ZedjeK/Aria-Vault?label=licence&color=5b7cfa" alt="Licence MIT">
  </a>
</p>

<p align="center">
  <a href="https://github.com/ZedjeK/Aria-Vault/releases/latest"><strong>⬇️ Télécharger la dernière version</strong></a>
  · <a href="#installation">Installation</a>
  · <a href="#limites-à-connaître">Limites à connaître</a>
</p>

<p align="center">
  <img src="docs/capture.png" width="900"
    alt="Accueil d'Aria Vault : le chemin d'une requête, de l'appli Bitwarden au relais HTTPS, à Vaultwarden puis au
    coffre, avec l'adresse IP du PC et la dernière sauvegarde ; l'adresse, le domaine et le dossier sont floutés">
</p>

## Ce qu'il fait

Aria Vault fait tourner [Vaultwarden](https://github.com/dani-garcia/vaultwarden), un serveur de mots de passe
compatible Bitwarden, sur ton PC Windows, et le sert en HTTPS à tes applis Bitwarden (téléphone, navigateur, PC), sur
ton réseau local ou par ton VPN. Ton coffre reste chez toi : pas de cloud, pas d'abonnement, aucune télémétrie.

- **Un seul exe, rien à installer** : Vaultwarden et son interface web sont dedans, vérifiés par leur empreinte avant
  d'être lancés. Aucun droit administrateur.
- **Un vrai certificat, sans rien ouvrir** : Let's Encrypt, obtenu par une preuve posée chez ton fournisseur DNS
  (DuckDNS, Cloudflare, OVHcloud ou deSEC), puis renouvelé tout seul. Aucun port à ouvrir sur ta box : le coffre n'est
  jamais exposé sur Internet.
- **Ton domaine suit ton PC** : il pointe vers l'adresse locale de ce PC, qu'Aria tient à jour.
- **Des sauvegardes sérieuses** : le coffre est copié chaque jour, relu, puis chiffré par ta phrase de passe si tu veux.
  Une restauration ne supprime rien.
- **Tout ce que Vaultwarden sait faire** : la synchronisation instantanée des téléphones, les e-mails, les invitations.
- **Toujours à portée** : une icône dans la zone de notification montre l'état du coffre, et son menu l'ouvre.
- **Un PC à l'autre** : tes réglages s'exportent dans un fichier `.ariavault`, entièrement chiffré par une phrase de
  passe.

## Avant de commencer

Windows 11, ou Windows 10 22H2, en 64 bits. L'appli ne demande rien d'autre à installer : WebView2, le moteur
d'affichage de Windows, y est déjà présent (s'il manque, voir « Si ça ne marche pas »). Il te faut aussi :

- un nom de domaine chez DuckDNS (gratuit), Cloudflare, OVHcloud ou deSEC, et le jeton d'API de ce fournisseur (la page
  HTTPS explique où le créer) ;
- que ce PC reste allumé quand tu veux joindre le coffre, avec une adresse qui ne change pas (la page HTTPS explique
  comment la réserver sur ta box) ;
- le port 443 libre sur ce PC, et le port 8000 sur `127.0.0.1` pour Vaultwarden. Windows peut demander d'autoriser
  l'appli dans son pare-feu, pour les réseaux privés seulement.

Aucun droit administrateur n'est nécessaire.

## Installation

1. Télécharge `Aria-Vault-<version>.zip` depuis la page des versions.
2. Décompresse d'abord le zip en entier : clic droit, « Extraire tout ». Lancé depuis l'aperçu du zip dans
   l'Explorateur, l'exe ne s'installe pas : il te demande de décompresser d'abord.
3. Lance `Aria-Vault.exe` depuis le dossier obtenu. L'appli s'installe avant de s'ouvrir :
   - **Installer** range l'exe et ses fichiers dans `%USERPROFILE%\.Aria-Vault\programme`, garde la version précédente,
     puis relance l'appli depuis là. La case « Créer un raccourci sur le Bureau », décochée d'office, ajoute un
     raccourci sur ton Bureau seulement ; un raccourci du même nom qui pointe vers un autre programme reste tel quel.
   - **Annuler** ferme l'appli sans rien installer.

   Le dossier décompressé ne sert plus ensuite : tu peux le supprimer.

Si Windows ou ton antivirus bloque l'exe, voir « Si ça ne marche pas ».

> **Tu viens de la 0.8.x ?** La 0.9 la remplace (la 0.8.x était écrite en Go) et reprend tes données sur place, avec
> ton accord : voir « Premiers pas ». Le code de la 0.8.x est gardé dans la branche
> [`legacy/go-0.8`](https://github.com/ZedjeK/Aria-Vault/tree/legacy/go-0.8).

## Si ça ne marche pas

- **« WebView2 n'est pas installé »** : WebView2 est le moteur d'affichage de Windows qui dessine la fenêtre de l'appli.
  Il ne manque que rarement, sur certains Windows 10. L'appli propose d'ouvrir la page de Microsoft : installe
  « Microsoft Edge WebView2 Runtime », puis relance l'appli. La page :
  https://developer.microsoft.com/microsoft-edge/webview2/consumer/
- **« Windows a protégé votre ordinateur »** (SmartScreen) : l'exe n'est pas signé, et Windows se méfie d'un exe qu'il
  voit peu. Clique sur « Informations complémentaires », puis sur « Exécuter quand même ».
- **Le contrôle intelligent des applications bloque l'exe** : sur un PC où il est actif, Windows refuse un exe non
  signé, sans exception possible pour une seule appli. Tant qu'elle n'est pas signée, l'appli ne peut pas s'y lancer.
- **L'antivirus met l'exe en quarantaine** : un exe récent et non signé est parfois pris pour suspect. Vérifie d'abord
  qu'il vient de la page des versions de ce dépôt : l'empreinte du zip (`Get-FileHash`) doit être celle du fichier
  `.sha256` publié avec la version, et `gh attestation verify` confirme sa provenance (voir les notes de version).
  Restaure-le ensuite depuis la quarantaine, et signale le faux positif à l'éditeur de ton antivirus.
- **« Aria Vault doit d'abord être décompressé »** : l'exe a été lancé depuis l'aperçu du zip, et l'Explorateur n'en a
  extrait que l'exe, sans les fichiers livrés à côté de lui. Ferme le message, décompresse le zip en entier (clic droit,
  « Extraire tout »), puis lance l'exe du dossier obtenu.

Pour signaler un problème : dans l'appli, page « Journal », bouton « Exporter le diagnostic ». Le texte copié (version,
Windows, réglages, dernières lignes du journal) ne contient aucun secret, les réglages de Vault y sont masqués, et le
chemin de ton profil Windows y devient `%USERPROFILE%`. Le journal ne note ni ton domaine, ni tes adresses e-mail, ni
ton serveur d'envoi, ni ton dossier de sauvegardes. Relis quand même le texte avant de le coller dans le formulaire de
bug du dépôt : à partir de la version qui suivra la 0.9.3, le journal ne nomme pas tes fichiers, mais un message
d'erreur peut en citer un, et les lignes écrites avant elle peuvent citer ces réglages ou des noms de fichiers choisis.
L'appli n'envoie rien elle-même.

## Premiers pas

Au premier lancement, un assistant présente l'appli et règle l'essentiel ; il se rouvre depuis les Paramètres. Ensuite :

1. **Page HTTPS** : choisis ton fournisseur DNS, saisis ton domaine, ton e-mail (facultatif) et les identifiants du
   fournisseur (le tutoriel de la page montre où les créer), puis « Enregistrer ».
2. **Page HTTPS, panneau « Certificat »** : coche l'accord d'abonné de Let's Encrypt et clique sur « Obtenir le
   certificat ». Il est ensuite renouvelé tout seul, 30 jours avant la fin, tant que le coffre tourne.
3. **Page HTTPS, panneau « Une adresse fixe pour ce PC »** : réserve l'adresse de ce PC sur ta box (Freebox, Livebox,
   Bbox, SFR ou autre).
4. **Accueil** : « Démarrer le coffre ». Dans l'appli Bitwarden, choisis « Serveur auto-hébergé » et saisis
   `https://ton-domaine`.
5. **Page Sauvegardes** : choisis le dossier des sauvegardes, de préférence sur un autre disque ou dans OneDrive.

**Tu viens de la 0.8.x ?** Au lancement, l'accueil affiche « À faire avant de démarrer » :

- « Fermer l'ancienne version… » ferme ta 0.8.x encore lancée, après ton accord (Vaultwarden s'arrête avec elle).
- « Reprendre mes données… » reprend tes réglages et tes secrets, sur place dans `%USERPROFILE%\.Aria-Vault`, après une
  copie de sécurité dans `sauvegardes\` ; ton coffre (`data\`) n'est pas modifié. Ce qui n'a pas pu être repris est dit.
- **Le certificat de la 0.8.x n'est pas repris** : demande-en un nouveau (page HTTPS, un clic) avant de démarrer.

## Au quotidien

- **Accueil** : l'état du coffre, de l'adresse IP et de la dernière sauvegarde. « Ouvrir le coffre » l'ouvre dans ton
  navigateur ; la même ligne est dans le menu de l'icône de notification.
- **Services** : la synchronisation instantanée des téléphones, les e-mails (avec un e-mail de test), les inscriptions,
  les invitations, et « Empêcher la mise en veille » tant que le coffre sert. Vaultwarden lit ces réglages à son
  démarrage : « Appliquer et redémarrer le coffre » les lui fait lire.
- **Sauvegardes** : le coffre est copié, relu, puis la copie est chiffrée si tu l'as demandé. Le coffre est mis en pause
  quelques secondes pendant la copie. Une restauration ne supprime rien : le coffre en place est mis de côté.
- **Avant un changement de Vaultwarden** : au premier démarrage d'une autre version, l'appli copie d'abord ton coffre,
  dans ton dossier de sauvegardes, ou à côté du coffre s'il n'y en a pas ou s'il ne répond pas. Sans copie, le coffre ne
  démarre pas.
- **Réglages d'Aria** (page Sauvegardes) : un fichier `.ariavault`, entièrement chiffré par une phrase de passe, pour
  passer ton domaine, tes identifiants DNS, le push et les e-mails d'un PC à l'autre.

## Où sont tes données

Tout est dans `%USERPROFILE%\.Aria-Vault` :

- `data\` : ton coffre (la base de Vaultwarden, ses clés, les pièces jointes) ;
- `data.avant-…\` : des copies du coffre faites avant une restauration, un import ou un changement de Vaultwarden ;
  elles restent tant que tu ne les supprimes pas ;
- `reglages.json` : tes réglages ;
- `journal.json` : les 500 dernières opérations ;
- `sauvegardes\` : la version précédente de l'appli, une copie datée avant chaque modification d'un fichier de l'appli,
  et la copie de sécurité de la reprise ;
- `secrets\` : ce que l'appli garde de secret, chiffré pour ton compte Windows (identifiants DNS, clé du push, mot de
  passe des e-mails, phrase des sauvegardes, certificat) ;
- `certificats\` et `fenetre.json` : s'ils existent, des restes de la 0.8.x (ses certificats, la taille de sa fenêtre),
  gardés tels quels et que la 0.9 n'utilise pas ;
- `cache\` : Vaultwarden et son interface web, extraits de l'exe et vérifiés, et les données de l'interface, recréés au
  besoin ;
- `programme\` : l'appli installée.

Les **sauvegardes du coffre** vont dans le dossier que tu as choisi.

Supprimer ce dossier efface tes réglages et ton coffre : l'appli repart à neuf. Pour retirer l'appli elle-même, passe
d'abord par « Désinstaller » (voir plus bas).

## Désinstaller

Dans les paramètres, le panneau « Installation » a un bouton « Désinstaller ». Il retire tout ce que l'appli a écrit
hors de son dossier de données :

- le démarrage avec Windows, si l'appli en a un (ses entrées dans le registre de ton compte) ;
- le raccourci du Bureau, seulement s'il pointe vers l'appli ;
- les fichiers de l'appli dans `programme\`, une fois l'appli fermée ; ce que tu y as ajouté toi-même reste. Pour cela,
  l'appli laisse une copie de son exe dans `cache\` : elle part avec le dossier de données.

Tes données restent dans `%USERPROFILE%\.Aria-Vault`, et l'appli te dit où elles sont : pour tout effacer, supprime ce
dossier une fois l'appli fermée.

La 0.8.x n'a pas ce bouton : décoche d'abord « Démarrer avec Windows » dans ses paramètres, quitte-la, puis supprime le
raccourci du Bureau s'il existe et le dossier `programme\`.

## Mises à jour

Au lancement, l'appli regarde s'il existe une nouvelle version : une seule requête, vers la page des versions de ce
dépôt sur GitHub, sans rien qui t'identifie. À partir de la version qui suivra la 0.9.3, si elle reste dans son icône
près de l'horloge, elle regarde ensuite une fois par jour. Une case des paramètres coupe cette recherche.

Quand une version plus récente existe, un bandeau « Mise à jour disponible » s'affiche en haut de la fenêtre ; « Voir »
ouvre le détail et les notes de version. Rien ne se télécharge ni ne s'installe sans ton clic sur « Installer la mise à
jour ». L'appli télécharge alors le zip de la version, vérifie sa taille et son empreinte, garde ta version actuelle
dans `sauvegardes\versions\`, met la nouvelle à sa place et se relance.

Pour revenir à la version précédente : quitte l'appli, puis copie les fichiers de `sauvegardes\versions\<version>\` à la
place de ceux de l'appli. Si la mise à jour avait changé de Vaultwarden, reprends aussi la copie du coffre faite avant :
« Restaurer » pour une sauvegarde, « Importer un ancien coffre » pour un dossier `data.avant-vaultwarden-…`.

## Sécurité

- **Droits** : l'appli se lance sans droits administrateur.
- **Connexions sortantes** : `api.github.com` pour chercher une mise à jour (si la case est cochée), puis `github.com`
  et son serveur de fichiers pour la télécharger, sur ton clic. Propres à Aria Vault : le fournisseur DNS que tu as
  choisi (preuve du certificat, adresse de ton domaine), Let's Encrypt (le certificat), des résolveurs DNS publics
  (`1.1.1.1`, `9.9.9.9` et `8.8.8.8`, pour lire l'adresse publiée par DuckDNS), et, si tu les actives, le relais de
  notifications de Bitwarden et ton serveur d'e-mails. **Vaultwarden télécharge aussi les icônes des sites de tes
  identifiants** (c'est son réglage par défaut, que la 0.8.x gardait déjà). Aucune télémétrie.
- **Secrets** : chiffrés avec la protection des données de Windows (DPAPI) pour ton compte, un fichier par secret dans
  `secrets\`. Une autre appli lancée sous ton compte Windows peut les déchiffrer : cette protection vise la copie du
  dossier sur un autre compte ou un autre PC. L'appli garde ainsi les identifiants de ton fournisseur DNS, la clé du
  push, le mot de passe de tes e-mails, la phrase de tes sauvegardes et le certificat. Les sauvegardes et le fichier de
  réglages `.ariavault` sont, eux, chiffrés par ta phrase de passe : sans elle, ils ne se lisent pas, et personne ne
  peut la retrouver.

Signature du code (code signing policy) : voir [docs/POLITIQUE-SIGNATURE.md](docs/POLITIQUE-SIGNATURE.md).

Pour signaler une faille : voir [SECURITY.md](SECURITY.md).

## Limites à connaître

- **Windows seulement**, et un seul coffre par PC.
- **Réseau local ou VPN seulement** : le coffre n'est pas fait pour être exposé sur Internet, et aucun port n'est ouvert
  sur ta box.
- **HTTP/1.1 seulement** : le relais HTTPS n'offre pas HTTP/2 (la 0.8.x le faisait). Les applis Bitwarden n'en ont pas
  besoin.
- **Pas de sélecteur de dossier ni de fichier** : le dossier des sauvegardes, l'ancien dossier à importer et le fichier
  de réglages se donnent par un chemin complet, que tu peux coller.
- **La sauvegarde quotidienne** se fait toutes les 24 heures tant que l'appli tourne, pas à une heure fixe.
- **Seules les adresses de réseau local sont publiées** chez ton fournisseur DNS (`192.168.x.x`, `10.x.x.x`, `172.16` à
  `172.31.x.x`).

Mises à jour : l'empreinte SHA-256 vérifie que le téléchargement est intact, pas d'où il vient. La provenance repose sur
le compte GitHub de l'auteur, sur les releases immuables (une version publiée ne change plus) et sur l'attestation de
provenance que GitHub enregistre pour chaque zip (`gh attestation verify`, voir les notes de version). Si le compte de
l'auteur était compromis, une version piégée pourrait quand même être proposée.

Projet personnel, sans audit de sécurité indépendant.

## Provenance des composants

Aria Vault embarque **Vaultwarden** (AGPL-3.0), compilé sans modification depuis son source officiel, et l'**interface
web** de Bitwarden (GPL-3.0) compilée par le projet [bw_web_builds](https://github.com/dani-garcia/bw_web_builds). Leurs
versions exactes sont dans les notes de chaque version, les sources exactes de Vaultwarden sont jointes à chaque
version, et chaque composant est vérifié par son empreinte SHA-256 avant d'être utilisé. Le détail des licences est dans
[LICENCES-TIERS.txt](LICENCES-TIERS.txt).

Aria Vault n'est ni affilié ni approuvé par le projet Vaultwarden, ni par Bitwarden, Inc.

## Compiler soi-même

Il faut Rust, installé par [rustup](https://rustup.rs), et Node.js 24 (la version exacte, celle de la CI, est dans
`.node-version`). Puis, dans le dossier du dépôt :

```powershell
rustup toolchain install
.\tools\tester.ps1
.\build.ps1
```

`rustup toolchain install` prend la version de Rust écrite dans `rust-toolchain.toml`.

Pour le contrôle des dépendances Rust que fait aussi la CI (licences, failles connues), installe cargo-deny : `cargo
install cargo-deny --version 0.20.2 --locked`. Sans lui, `tester.ps1` saute ce contrôle et le dit.

`tester.ps1` lance les contrôles et les tests de l'interface et du Rust ; `build.ps1` construit l'exe dans
`.work\sortie\`.

## Structure

```text
appli/        l'exe Tauri, posé sur le socle partagé
  src/coffre/       le service du coffre (démarrage, surveillance) et les commandes de l'interface
  src/moteur/       Vaultwarden : extraction vérifiée, environnement, processus enfant
  src/reprise/      la reprise des données de la 0.8.x
  src/releve/       la fermeture d'une 0.8.x encore lancée
  src/dns/          les quatre fournisseurs DNS (preuve du certificat, enregistrement A)
  src/certificat/   Let's Encrypt et le rangement du certificat
  src/relais/       le relais HTTPS devant Vaultwarden
  src/sauvegarde/   les sauvegardes et leur chiffrement
  src/courriel/     l'e-mail de test
  src/ipdyn/        la publication de l'adresse IP de ce PC
  capabilities/   ce que la fenêtre principale a le droit d'appeler, en plus de ce que le socle autorise
interface/    l'interface en Svelte et TypeScript (pages, dialogues, composants)
tools/        contrôles, version, zip de release
docs/         logo, fiche du projet, contrat, notes de version
build.ps1     construction de l'exe
```

Les règles communes à toutes les applis Aria (données, réseau, installation, mises à jour, interface) sont dans
[docs/CONTRAT.md](docs/CONTRAT.md), et le guide commun (installer, mettre à jour, revenir en arrière, désinstaller) dans
[docs/GUIDE.md](docs/GUIDE.md). Le socle partagé qui les tient (crate `aria-coeur` : dossier de données, réglages,
journal, secrets, installation, mises à jour, icône, désinstallation) vient du dépôt modèle, à la version épinglée dans
`appli/Cargo.toml`. Chaque semaine, le workflow « Monter le socle » ouvre une PR quand une version plus récente est
publiée.

## Licence

MIT : voir [LICENSE](LICENSE). Les composants embarqués gardent leur propre licence : voir
[LICENCES-TIERS.txt](LICENCES-TIERS.txt).
