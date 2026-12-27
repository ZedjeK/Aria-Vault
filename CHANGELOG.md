# Journal des versions

Un bloc par version, le plus récent en haut. Les notes complètes d'une version
sont dans `docs/releases/`.

## Non publié

### Ajouté

- Pendant une opération que tu attends (certificat, sauvegarde demandée, restauration, import, reprise de la 0.8.x,
  premier démarrage d'un nouveau Vaultwarden), l'appli montre un écran « en cours ». « Continuer en arrière-plan »
  rend la main sans rien arrêter, et un échec y reste avec sa raison.
- Rangée dans son icône, l'appli cherche aussi une nouvelle version une fois par jour, et plus seulement à son
  lancement ; une recherche qui échoue se refait l'heure suivante. La même case des Paramètres coupe tout.

### Corrigé

- Les opérations du coffre ne proposent plus « Annuler » : aucune ne pouvait s'arrêter en route.
- Le journal ne note plus le dossier d'un ancien coffre que tu importes.
- Avec le Narrateur de Windows, le clavier répond de nouveau après un bouton actionné ou un dialogue fermé.

## 0.9.3

### Ajouté

- Avant de démarrer une autre version de Vaultwarden, l'appli copie ton coffre d'elle-même : dans ton dossier de
  sauvegardes, ou à côté du coffre s'il n'y en a pas ou s'il ne répond pas. Sans copie, le coffre ne démarre pas.

### Sécurité

- Vaultwarden 1.38.0 corrige deux failles de gravité moyenne.
- Les bibliothèques de Windows ne se chargent plus que depuis Windows : un fichier posé à côté de l'exe n'en prend pas
  la place.
- Le diagnostic à coller dans un bug public ne recopie plus les réglages de Vault, et le journal ne note plus ton
  domaine, tes adresses e-mail, ton serveur d'envoi ni ton dossier de sauvegardes.

### Modifié

- Vaultwarden passe de 1.37.5 à 1.38.0, et son interface web à la version 2026.11.5. La base du coffre est
  transformée au premier démarrage : pour revenir à la 0.9.2, il faut restaurer une sauvegarde faite avant.
- Les champs de saisie ne soulignent plus l'orthographe.

### Corrigé

- Aria Vault consommait du processeur sans rien faire, même fenêtre réduite ou rangée dans l'icône : les tirets du
  schéma de l'accueil ne bougent plus.
- La fenêtre pouvait afficher « Coffre : arrêté » alors qu'il venait de démarrer.

## 0.9.2

Les notes complètes sont dans `docs/releases/v0.9.2.md`.

### Ajouté

- « Ouvrir le coffre » : un bouton sur l'accueil et une ligne dans le menu de l'icône.
- L'icône de notification, son infobulle et son menu disent où en est le coffre.
- La cartouche de la famille Aria comme logo et icône, avec un coffre-fort pour symbole.
- Le fond animé « Verrouillage » : des blocs chiffrés qui se verrouillent en cadenas.

### Corrigé

- L'icône restait sur « rien d'actif » alors que le coffre servait.
- À la petite taille de la fenêtre, l'état en direct passait sous les boutons : deux pastilles au lieu de trois.
- Une bande turquoise sous la tuile la plus courte de l'accueil.

### Modifié

- Socle v2.6.0 : fenêtre déplaçable par toute la bande du haut, « Démarrer avec Windows » coché seulement si Windows
  lance cet exe, fond en pause fenêtre réduite, fenêtre vide signalée.
- Tauri 2.13.

### Sécurité

- `serde_json` 1.0.157 (RUSTSEC-2026-0649) ; la fonction concernée n'est pas utilisée.
- Les requêtes aux fournisseurs DNS partent en HTTPS seulement et s'annoncent « Aria-Vault/version ».

## 0.9.1

Correctif de la préversion 0.9.0, qui n'a jamais été proposée par les mises à jour : la 0.9.1 est la première version du
nouveau socle livrée à tous. Les notes complètes sont dans `docs/releases/v0.9.1.md`.

### Corrigé

- La demande de certificat (et toute requête HTTPS vers le fournisseur DNS, dont la publication de l'adresse IP) fermait
  l'appli sans message : le client HTTP des fournisseurs DNS n'avait pas de fournisseur TLS choisi. Il utilise
  maintenant le TLS de Windows.

### Modifié

- Mises à jour mineures des outils qui construisent l'interface (Svelte, Vite, Vitest).

## 0.9.0

Première version sur le socle des applis Aria (Rust, Tauri 2, Svelte 5). Les notes complètes sont dans
`docs/releases/v0.9.0.md`.

### Ajouté

- Une fenêtre « Flux » (accueil, HTTPS, Services, Sauvegardes, Journal, Paramètres), le fond animé, l'icône de
  notification, l'installation par l'exe et les mises à jour intégrées du socle.
- Vaultwarden 1.37.5 et son interface web dans l'exe, vérifiés au lancement.
- La reprise sur place des données de la 0.8.x (réglages, secrets rechiffrés), après une copie de sécurité et avec l'accord
  de l'utilisateur, et la fermeture d'une 0.8.x encore lancée.
- Le certificat Let's Encrypt par preuve DNS (DuckDNS, Cloudflare, OVHcloud, deSEC), son renouvellement, le relais HTTPS
  qui transmet l'adresse réelle du client à Vaultwarden.
- Les services : synchronisation instantanée, e-mails avec e-mail de test, inscriptions, invitations, veille du PC.
- Les sauvegardes (zip relu, rotation, chiffrement au format de la 0.8.x, restauration sans rien supprimer, import d'un
  ancien dossier `data`, sauvegarde quotidienne) et l'export et l'import des réglages `.ariavault`.
- La publication de l'adresse IP de ce PC chez le fournisseur DNS et le tutoriel de réservation sur la box.

### Modifié

- Le relais HTTPS ne parle plus que HTTP/1.1 (la 0.8.x offrait aussi HTTP/2).
- Le dossier des sauvegardes, l'ancien dossier à importer et le fichier de réglages se donnent par un chemin collé :
  il n'y a plus de sélecteur de dossier ni de fichier.

### Sécurité

- Les messages d'erreur des fournisseurs DNS ne contiennent ni jeton ni adresse de requête. Le journal `aria.log` de la
  0.8.x pouvait contenir le jeton DuckDNS : la reprise le signale, et il est à renouveler.
