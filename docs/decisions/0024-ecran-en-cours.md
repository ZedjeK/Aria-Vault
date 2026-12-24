# 0024 : une opération que l'utilisateur attend peut couvrir toute l'appli

Date : 2026-12-24.

## Contexte

Le contrat montre une tâche longue dans le panneau qui l'a lancée, et par une pastille en haut de la page. Pendant une
analyse ou une restauration, l'utilisateur ne fait pourtant qu'attendre : la barre se rate, et la page autour invite à
cliquer ailleurs. Aria-Cockpit a essayé un écran qui couvre toute l'appli pendant ce temps, demandé ensuite pour les
autres applis (issue #501).

Cet essai a montré ce qui manquait au socle. Une fenêtre qui s'ouvre ne savait rien d'une tâche déjà lancée. L'appli
devinait, au nom de l'opération, si elle s'annule ou ne fait que lire. Et l'écran bloquait les boutons de la fenêtre.

## Décision

- La règle reste la barre dans le panneau. L'appli peut montrer une opération en grand, à chaque lancement, quand
  l'utilisateur l'attend ; jamais un travail qui tourne pendant qu'il fait autre chose, comme un téléchargement ou une
  sauvegarde quotidienne.
- L'écran paraît au bout d'une seconde. « Continuer en arrière-plan », ou Échap, rend l'appli sans rien arrêter, et
  cette opération ne la couvre plus.
- Il dit si le PC est modifié, et ne propose « Annuler » que si l'opération sait s'arrêter.
- La barre de titre reste active : une attente n'enferme jamais l'utilisateur.
- Finie, la carte s'en va. En échec, elle reste avec sa raison jusqu'à « Fermer ».

## Conséquences

- L'appli déclare pour chaque opération longue si elle s'annule et si elle ne fait que lire, au lieu de le laisser
  deviner. Sans rien déclarer, une tâche se montre comme avant.
- Qui veut faire autre chose pendant l'opération a un geste de plus à faire.
- La page couverte ne reçoit ni clic ni clavier, raccourcis de l'appli compris. Un raccourci global de Windows (module
  `raccourcis`) agit toujours.
- Un échec se lit deux fois quand la page le dit aussi.
- Fermer la fenêtre pendant l'opération reste possible, comme avec la barre du panneau : l'écran conseille seulement
  de garder l'appli ouverte.

## À revoir si

- une opération est presque toujours laissée en arrière-plan : elle n'a pas à couvrir l'appli ;
- une opération perd des données quand l'appli se ferme en route : il faudra retenir la fermeture, pas seulement la
  déconseiller.
