# 0014 : les versions d'essai, publiées en préversion

Date : 2026-12-04.

## Contexte

La décision 0004 dit qu'« une version se teste en prerelease avant d'être annoncée à tous » : `releases/latest` ignore
les préversions. Mais la chaîne livrée ne sait pas produire une version qui n'est pas encore « la » version :

- `tools\version.ps1` et `tools\verifier-release.ps1` n'acceptent que `X.Y.Z` ;
- `release.yml` crée la release en brouillon, sans la marquer préversion : il faut y penser à la main, à la publication ;
- une appli dont la version porte un suffixe ne sait pas lire sa propre version (`mises_a_jour::lire_version` refuse tout
  ce qui n'est pas `X.Y.Z`) : elle ne cherche jamais de mise à jour, sans le dire.

Une appli qui veut distribuer plusieurs essais d'une même version avant de la publier (Aria Studio le fait pour sa
version 3) a donc dû porter ces morceaux chez elle, et son socle commun a divergé de celui du modèle.

## Décision

- Une **version d'essai** a la forme `X.Y.Z-essai.N`, `N` entier à partir de 1, sans zéro en tête. Elle précède la
  version publiée `X.Y.Z` qu'elle prépare : `3.0.0-essai.2` vient avant `3.0.0`.
- Son tag est `vX.Y.Z-essai.N`. `tools\version.ps1` de la stack, `tools\verifier-release.ps1` et `release.yml`
  l'acceptent. Ses notes sont `docs/releases/vX.Y.Z-essai.N.md`, avec les mêmes contrôles qu'une version publiée.
- `release.yml` crée la release d'une version d'essai en brouillon **et en préversion** : elle n'est jamais « latest »,
  donc jamais proposée par `releases/latest`.
- Le socle lit la version de l'exe par `mises_a_jour::lire_actuelle` (`X.Y.Z` ou `X.Y.Z-essai.N`) et dit si c'en est
  une par `identite::est_essai()`. `mises_a_jour::analyser` propose à une version d'essai la version publiée qu'elle
  prépare, et ne propose jamais une release d'essai : ni à une version publiée, ni à une autre version d'essai (son
  tag n'est pas en `X.Y.Z`, et elle est marquée préversion).
- **Cette décision ne crée pas de canal d'essai** : une version d'essai se télécharge à la main depuis sa release. Que
  l'utilisateur puisse choisir de les recevoir en mise à jour est une autre question, laissée ouverte (voir plus bas).
- Une version d'essai n'a pas d'autres droits qu'une version publiée : le contrat s'applique à elle tel quel, y compris
  la décision 0008 (pas de lancement portable). Une appli qui garde pour ses versions d'essai un comportement que le
  contrat écarte (un lancement portable qui isole l'essai d'une version déjà installée, par exemple) l'écrit dans la
  section « Écarts connus au contrat » de sa fiche, et le réserve à ses versions d'essai par `identite::est_essai()`.

## Conséquences

- Plusieurs essais d'une même version se publient sans prévenir les utilisateurs de la version courante.
- Une version d'essai cherche sa mise à jour comme les autres : elle reçoit la version publiée qui la remplace, et une
  appli d'essai n'est plus muette sur ce point.
- Le zip d'une version d'essai s'appelle `Aria-Nom-X.Y.Z-essai.N.zip` et porte la même attestation de provenance. `X.Y.Z-essai.N` est
  aussi une version valide pour Cargo et Tauri.
- Vocabulaire : un « essai à blanc » est le contrôle que lance `gh workflow run Release --ref main`, sans tag et sans
  publication ; une « version d'essai » est un tag `vX.Y.Z-essai.N`, publié. Les deux n'ont rien à voir.
- Ce n'est pas la « prerelease » que prévoit la recette (`docs/RECETTE.md`) pour la version `X.Y.Z` elle-même : cette
  dernière reste un tag `vX.Y.Z`, publié d'abord en préversion pour être testé, puis rendu courant.

## À revoir si

- GitHub change la façon dont `releases/latest` traite les préversions ;
- une appli doit proposer ses versions d'essai à ceux qui le demandent (un canal d'essai, évoqué par le journal de la
  version 1.1.0 du modèle) : il faudra un réglage, et une analyse qui lise aussi les préversions ;
- un numéro d'essai ne suffit plus (plusieurs lignes d'essai en parallèle).
