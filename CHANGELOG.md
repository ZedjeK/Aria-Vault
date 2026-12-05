# Journal des versions

Un bloc par version, le plus récent en haut. Les notes complètes d'une version
sont dans `docs/releases/`.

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
