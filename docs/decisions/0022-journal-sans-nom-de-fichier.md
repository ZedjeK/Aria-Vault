# 0022 : le journal ne nomme pas les fichiers de l'utilisateur

Date : 2026-12-23.

## Contexte

« Exporter le diagnostic » recopie les 50 dernières lignes du journal, et ce texte se colle dans un signalement public.
Le contrat interdisait déjà à une appli d'écrire au journal un nom de fichier choisi par l'utilisateur. Le socle, lui,
le faisait : `fichiers::reecrire` et la restauration d'une sauvegarde y notaient le chemin complet du document. Le
README disait que ces noms pouvaient y figurer, le contrat que non (signalé par Aria-Atrium, issue #491).

## Décision

- D'un fichier créé, réécrit ou restauré, le socle note l'opération et la date de la copie, jamais son nom ni son
  dossier.
- `reglages.json` garde son nom quand il est restauré : l'utilisateur ne l'a pas choisi, et un retour à d'anciens
  réglages explique souvent ce qu'un signalement décrit.
- Le diagnostic masque le chemin dans les lignes qu'un socle plus ancien a écrites. Le journal, lui, n'est pas réécrit :
  il reste sur le PC.

## Conséquences

- La date mène à la copie dans les sauvegardes de la page « Journal », qui montre toujours le fichier d'origine.
- Un fichier créé n'a pas de copie, et une appli peut en retirer d'anciennes : le journal ne dit plus alors de quel
  fichier il s'agit.
- Le diagnostic se relit toujours avant d'être collé : un réglage de l'appli, ou un message d'erreur que l'interface
  laisse échapper, peut encore citer un chemin.

## À revoir si

- des signalements ne se comprennent pas sans le nom du fichier ;
- une appli doit pouvoir prouver quel fichier elle a écrit.
