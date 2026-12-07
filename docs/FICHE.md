# Fiche projet : Aria Vault

Ce que cette appli a de propre. À relire avant toute modification, et à tenir à
jour quand l'appli change. Fiche écrite après coup, le 18 novembre 2026, d'après
le README, `docs/ARCHITECTURE.md` et le code : ce qui n'a pas pu y être lu reste
« à renseigner ».

| | |
| --- | --- |
| Nom | Aria Vault (dépôt et exe : `Aria-Vault`) |
| Promesse | Ton coffre de mots de passe Vaultwarden, en HTTPS, dans un seul exe Windows. |
| Élément orange du logo | un coffre-fort, au pied de la cartouche (`docs/logo.svg`) et sur la bande orange de la mini-cartouche (`docs/icone.svg`, source de l’icône et du menu) ; le A de la famille n’est pas modifié |
| Fond animé | des blocs chiffrés cyan glissent d'un bord à l'autre de la zone principale et se verrouillent en cadenas orange à mi-parcours avant de s’éteindre ; hauteur, départ, moment du verrouillage et chiffres tirés au hasard à chaque passage ; 2 à 5 blocs par passage par défaut, réglable de 1 à 12 (bornes du socle) |
| Stack | Rust, Tauri 2, Svelte 5 (TypeScript) sur le socle Aria-Modele ; Vaultwarden et son interface web embarqués dans l'exe (la 0.8.x publiée est en Go et Wails v3) |
| Droits administrateur | non ; seule l'autorisation du pare-feu Windows (réseaux privés) peut demander une confirmation |
| Démarrage automatique | oui, proposé : lancement silencieux à l'ouverture de session, avec icône de notification |
| Installation par l'exe | oui, comme toute appli sur le socle : lancé hors de son dossier, l'exe propose « Installer » ou « Lancer sans installer » (la 0.8.x est un exe portable à décompresser dans un dossier stable) |
| Mises à jour intégrées | oui : vérification sur les releases du dépôt, installation en un clic, empreintes SHA-256 vérifiées, relève de l'ancienne version |
| Port local (interface web) | aucune interface web locale : fenêtre Tauri. Vaultwarden écoute sur `127.0.0.1:8000` |
| Appli serveur du réseau local | **oui, exception au contrat des applis** : relais HTTPS d'Aria sur le port 443, sur toutes les interfaces, pour les applis Bitwarden du téléphone, du navigateur et du PC. Certificat Let's Encrypt par validation DNS, domaine pointé vers une adresse privée, aucun port ouvert sur la box : jamais exposé sur Internet, joint par le VPN hors de chez toi |
| Données de l'utilisateur | `%USERPROFILE%\.Aria-Vault` (`data\` le coffre, `certificats\`, `reglages.json`, `journal.json`, `sauvegardes\`) ; secrètes : identifiants DNS, clé du push, mot de passe des e-mails, phrase des sauvegardes et certificat, chiffrés par DPAPI dans `secrets\`. Les sauvegardes du coffre vont dans le dossier choisi par l'utilisateur |
| Écritures hors du dossier de données | l'entrée de démarrage automatique ; l'enregistrement DNS chez le fournisseur choisi ; l'autorisation du pare-feu. Vaultwarden et l'interface web, réextraits et vérifiés à chaque démarrage, et le cache de la fenêtre vont dans `%USERPROFILE%\.Aria-Vault\cache` : la 0.8.x écrivait dans `%LOCALAPPDATA%\AriaVault`, un écart au contrat que la refonte supprime |
| Connexions sortantes | le fournisseur DNS choisi (DuckDNS, Cloudflare, OVHcloud ou deSEC), Let's Encrypt, des résolveurs DNS publics, GitHub (vérification et téléchargement des mises à jour) ; les sites de tes identifiants, dont Vaultwarden télécharge les icônes (son réglage par défaut, que la 0.8.x gardait déjà) ; si tu les actives : le relais push de Bitwarden et ta messagerie. Aucune télémétrie |
| Composants tiers embarqués | Vaultwarden (AGPL-3.0, sources exactes jointes à chaque release), l'interface web Bitwarden (bw_web_builds), les bibliothèques Rust compilées dans l'exe : voir `LICENCES-TIERS.txt` |
| Réussite de la première version sur le socle (0.9.0, plus récente que la 0.8.x pour que la mise à jour intégrée l'offre) | depuis une v0.8 réelle : (1) la mise à jour se fait par le bouton « Installer » ; (2) la configuration et les secrets sont repris sans ressaisie, sur place dans `%USERPROFILE%\.Aria-Vault`, le coffre (`data\`) restant où il est ; (3) l'appli Bitwarden d'un téléphone se synchronise sans être reconfigurée ; (4) une sauvegarde chiffrée de la v0.8 se restaure |

Les lignes « à renseigner » se complètent avant la première ligne de code.
