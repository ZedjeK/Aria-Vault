# 0013 : La fin de vie d'une appli passe par une version d'adieu

Date : 2026-11-28.

## Contexte

Une appli Aria peut cesser d'être maintenue. Si son dépôt est simplement archivé, l'appli installée ne le sait pas :
elle continue de chercher des mises à jour qui ne viendront plus, et l'utilisateur n'apprend ni qu'elle est arrêtée,
ni comment garder ses données.

## Décision

- La dernière version d'une appli est une **version d'adieu** : publiée comme les autres, elle affiche un bandeau
  « Cette appli n'est plus maintenue » avec la date et, s'il y en a une, l'appli qui la remplace.
- Elle coupe la recherche de mises à jour (plus aucune connexion pour ça) et rappelle « Exporter mes données »
  (décision 0012).
- L'appli continue de marcher telle quelle : rien n'est retiré à l'utilisateur.
- Ensuite, le dépôt est archivé (lecture seule) ; ses releases restent téléchargeables.
- Une appli qui en remplace une autre peut reprendre ses données (reprise du socle) : la version d'adieu le dit.

## Conséquences

- L'utilisateur sait où il en est et garde ses données.
- Le socle porte le bandeau et la coupure des mises à jour, déclenchés par une seule ligne dans l'identité de l'appli.
- Une faille trouvée après l'archive n'est plus corrigée : la version d'adieu le dit, et le README aussi.

## À revoir si

- une appli archivée doit être reprise : le dépôt se désarchive et une nouvelle version annule l'adieu.
