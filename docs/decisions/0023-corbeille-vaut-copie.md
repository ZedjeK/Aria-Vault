# 0023 : la corbeille de Windows vaut copie, quand elle garde vraiment

Date : 2026-12-23.

## Contexte

Le contrat interdit de supprimer un fichier de l'utilisateur sans copie préalable, et ne disait rien de la corbeille.
Aria-Cockpit en a besoin pour faire de la place sur un disque : y garder une copie n'aurait pas de sens. Aria-Atrium y
met déjà des modèles, avec son propre code (issue #497).

Or la corbeille ne garde pas tout. Quand elle est coupée, sur un dossier réseau, ou pour un fichier plus gros qu'elle,
Windows efface pour de bon et ne dit rien à l'appli ; pleine, elle efface ses plus anciens éléments. Une appli qui s'y
fie sans vérifier perd des fichiers en croyant les garder.

## Décision

- Un élément envoyé à la corbeille a la copie que le contrat demande, à une condition : ce qu'elle ne garderait pas est
  refusé et reste à sa place.
- L'envoi passe par le module `corbeille` du socle, jamais par le code d'une appli. Il vérifie avant, et une garde
  arrête Windows s'il allait effacer quand même. Ce qu'il ne peut pas vérifier, il le refuse. Si un fichier s'avère trop
  gros malgré tout, Windows pose sa question au lieu de l'effacer.
- L'appli montre ce qui va partir et attend l'accord de l'utilisateur, puis dit ce qui est resté et pourquoi. Le journal
  ne note que des nombres (décision 0022).
- Vider la corbeille reste un geste de l'utilisateur, dans Windows.

## Conséquences

- Une clé USB, une carte mémoire ou un dossier réseau n'a pas de corbeille : l'appli n'y supprime rien. Pas plus un
  fichier que OneDrive ne garde qu'en ligne : supprimé, il n'arrive jamais dans la corbeille du PC.
- La place n'est rendue qu'une fois la corbeille vidée, et une corbeille pleine se vide avant d'y ajouter : l'appli le
  dit.
- La taille de la corbeille se lit dans un réglage interne de l'Explorateur, que Microsoft ne documente pas. S'il
  disparaît, tout est refusé et rien ne se perd.
- Les essais du module contre la vraie corbeille ne se jouent que dans Windows Sandbox (Windows 11 24H2, build 26100, à
  cette date) : la CI vérifie le reste.

## À revoir si

- une version de Windows change ce que ces essais ont montré ;
- une appli doit supprimer là où il n'y a pas de corbeille.
