# 0012 : Sauvegarde hors du PC par un export chiffré, à la main

Date : 2026-11-28. Complète [0003](0003-secrets-dpapi.md) et [0005](0005-aucune-telemetrie.md).

## Contexte

Tout ce qu'une appli garde est dans `%USERPROFILE%\.Aria-<Nom>` : réglages, journal, sauvegardes, secrets. Les
sauvegardes du socle protègent d'une erreur, pas de la perte du PC. Les secrets sont chiffrés par DPAPI, liés au
compte Windows : copiés tels quels sur un autre PC, ils ne se déchiffrent plus. Aucune appli n'envoie rien sur le
réseau (décision 0005).

## Décision

- Le socle offre, dans les Paramètres, « Exporter mes données » : une archive de tout le dossier de données, chiffrée
  par un mot de passe que l'utilisateur choisit, qu'il range où il veut (clé USB, nuage personnel, NAS).
- « Importer » sur un autre PC (ou après une réinstallation) relit l'archive avec ce mot de passe, sauvegarde l'état
  actuel, puis remplace les données.
- Les secrets sont déchiffrés (DPAPI) au moment de l'export, rangés chiffrés dans l'archive, puis re-chiffrés par
  DPAPI sous le compte qui importe.
- Le geste reste manuel : aucune copie automatique, aucune connexion réseau, aucun mot de passe gardé par l'appli.

## Conséquences

- Un changement de PC ne perd plus rien, secrets compris, sans service en ligne.
- L'utilisateur doit se souvenir du mot de passe : perdu, l'archive est perdue ; l'interface le dit à l'export.
- Le chiffrement par mot de passe demande deux crates (dérivation de clé lente et chiffrement authentifié), choisies
  et justifiées dans la PR qui construit l'export, avec leurs licences.
- Une archive volée se protège par la force du mot de passe : l'interface en exige un long.

## À revoir si

- un utilisateur demande une copie automatique (vers un dossier synchronisé) : ce serait une nouvelle décision ;
- une appli garde des données trop grosses pour une archive (modèles, médias) : l'export devra les laisser de côté
  et le dire.
