# Décisions d'architecture

Une page par décision qui engage toutes les applis de la famille : ce qui a été décidé, pourquoi, ce que ça coûte, et
ce qui doit faire revenir dessus. Le contrat (`docs/CONTRAT.md`) dit les règles ; ces pages disent d'où elles viennent.

Chaque page suit le même plan :

- **Contexte** : la situation et la question posée ;
- **Décision** : ce qui a été choisi ;
- **Conséquences** : ce que ça permet, ce que ça coûte ;
- **À revoir si** : les signes qui doivent faire rouvrir la question.

Une décision propre à une seule appli ne vient pas ici : ce dossier fait partie du socle commun, et la montée du socle
remplace cette page. Elle va dans `docs/decisions-appli/` de l'appli, avec sa propre numérotation et son propre
`LISEZ-MOI.md`, à créer s'il manque.

Une décision ne se réécrit pas : une nouvelle page la remplace, et l'ancienne dit par quelle page elle est remplacée.

| N° | Décision |
| --- | --- |
| [0001](0001-stack-unique-rust-tauri.md) | Une seule stack, Rust et Tauri, pour Windows seulement |
| [0002](0002-exe-portable.md) | Un exe portable, sans installeur ni service (remplacée par 0008) |
| [0003](0003-secrets-dpapi.md) | Les secrets chiffrés par DPAPI |
| [0004](0004-mises-a-jour.md) | Les mises à jour : release GitHub, SHA-256, attestation, signature minisign |
| [0005](0005-aucune-telemetrie.md) | Aucune télémétrie |
| [0006](0006-signature-signpath.md) | La signature Authenticode par SignPath Foundation |
| [0007](0007-socle-partage.md) | Un socle partagé et versionné, publié depuis le dépôt modèle |
| [0008](0008-installation-pour-toutes.md) | Chaque appli s'installe, sans lancement portable |
| [0009](0009-modeles-et-moteurs-partages.md) | Les modèles et les moteurs locaux partagés entre les applis |
| [0010](0010-windows-x64-seul.md) | Windows x64 seulement |
| [0011](0011-modules-par-windows.md) | Les modules en option passent par Windows, sans greffon Tauri |
| [0012](0012-sauvegarde-hors-du-pc.md) | Sauvegarde hors du PC par un export chiffré, à la main |
| [0013](0013-fin-de-vie-d-une-appli.md) | La fin de vie d'une appli passe par une version d'adieu |
| [0014](0014-versions-d-essai.md) | Les versions d'essai (`X.Y.Z-essai.N`), publiées en préversion |
| [0015](0015-sobriete.md) | La sobriété : rien ne travaille pour l'affichage fenêtre cachée, mesurer avant de régler |
| [0016](0016-cartouche-de-famille.md) | La cartouche de famille autour du A, le même pour toutes les applis |
| [0017](0017-appli-elevee-dossier-reserve.md) | Une appli qui tourne élevée s'installe dans un dossier réservé aux administrateurs |
| [0018](0018-interface-sans-droits.md) | Dans une appli élevée, l'interface tourne sans droits et un processus élevé à part agit |
| [0019](0019-lectures-hors-du-journal.md) | Les lectures du processus élevé ne vont pas au journal |
| [0020](0020-bibliotheques-livrees.md) | Une appli élevée en permanence peut livrer des bibliothèques déclarées |
| [0021](0021-fichiers-du-socle-par-la-montee.md) | Les fichiers du socle commun arrivent par la PR de montée |
| [0022](0022-journal-sans-nom-de-fichier.md) | Le journal ne nomme pas les fichiers de l'utilisateur |
| [0023](0023-corbeille-vaut-copie.md) | La corbeille de Windows vaut copie, quand elle garde vraiment |
| [0024](0024-ecran-en-cours.md) | Une opération que l'utilisateur attend peut couvrir toute l'appli |
| [0025](0025-mises-a-jour-en-fond.md) | Une appli qui reste en fond cherche une mise à jour une fois par jour |
